//! Model of Live Activity requests (`src/models/activity.rs`): generated requests against a
//! reference model of the default layout, `filled`, the `small` slot, `validate` (invalid
//! requests included) and templates merged with the request's own fields, and the content
//! state (plain up to 1536 bytes, else compact `{"z", "n"}`, ADR 0008 §7) that the 4 KiB
//! check measures.

use base64::Engine as _;
use proptest::prelude::*;
use serde_json::{json, Map, Value};
use tauri_plugin_widgets::models::{
    decode_content_state, iso8601_utc, resolve_activity_with, ActivityAction, ActivityContent,
    SpacerElement, TextElement, WidgetElement, MAX_ACTIVITY_BYTES,
};

fn config() -> ProptestConfig {
    ProptestConfig {
        cases: std::env::var("PROPTEST_CASES")
            .ok()
            .and_then(|c| c.parse().ok())
            .unwrap_or(64),
        failure_persistence: None,
        ..ProptestConfig::default()
    }
}

fn text_el(content: &str) -> WidgetElement {
    WidgetElement::Text(TextElement {
        content: content.into(),
        ..Default::default()
    })
}

fn to_json<T: serde::Serialize>(v: &T) -> Value {
    serde_json::to_value(v).unwrap()
}

/// Strategy: a request built from plain fields, with values on both sides of each
/// `validate` rule (up to 4 actions, progress outside 0..=1, blank title, `set` in a slot).
fn content() -> impl Strategy<Value = ActivityContent> {
    let action = (
        "[a-z]{1,6}",
        "[A-Za-z]{1,6}",
        prop::option::of("app://[a-z]{1,4}"),
        prop::option::of("[a-z]{1,5}"),
    )
        .prop_map(|(id, label, url, system_name)| ActivityAction {
            id,
            label,
            url,
            system_name,
        });
    (
        (
            prop_oneof![
                Just(String::new()),
                Just(" ".to_string()),
                "[A-Za-z ]{1,10}"
            ],
            prop::option::of("[a-z]{1,5}"),
            prop::option::of("[A-Za-z ]{0,12}"),
            prop::option::of(prop_oneof![-0.5f64..0.0, 0.0f64..=1.0, 1.0f64..1.5]),
        ),
        (
            prop::option::of(0u64..5_000_000_000_000),
            prop::option::of(0u64..5_000_000_000_000),
            prop::option::of("#[0-9a-f]{6}"),
            prop::collection::vec(action, 0..=4),
            prop::option::of(("[a-z0-9 ]{0,8}", any::<bool>())),
        ),
    )
        .prop_map(
            |((title, icon, body, progress), (ends_at, started_at, tint, actions, small))| {
                // Sometimes a nested button with `set`: activities have no state (invalid).
                let small = small.map(|(s, set)| {
                    if !set {
                        return text_el(&s);
                    }
                    serde_json::from_value(json!({"type": "vstack", "children": [
                        {"type": "text", "content": s},
                        {"type": "button", "label": "+", "set": {"n": "$inc"}}
                    ]}))
                    .unwrap()
                });
                ActivityContent {
                    id: "order.42".into(),
                    title,
                    icon,
                    body,
                    progress,
                    ends_at,
                    started_at,
                    tint,
                    actions,
                    small,
                    ..Default::default()
                }
            },
        )
}

/// Reference model of the default layout: title row (icon, title, then a countdown to
/// `endsAt` or a stopwatch from `startedAt`), body, progress, buttons.
fn model_layout(c: &ActivityContent) -> Value {
    let mut head = Vec::new();
    if let Some(icon) = &c.icon {
        let mut img = json!({"type": "image", "systemName": icon, "size": 18.0});
        if let Some(t) = &c.tint {
            img["color"] = json!(t);
        }
        head.push(img);
    }
    head.push(json!({"type": "text", "content": c.title, "fontSize": 15.0,
        "fontWeight": "semibold", "lineLimit": 1}));
    let timer = match (c.ends_at, c.started_at) {
        (Some(end), _) => Some((end, "down")),
        (None, Some(start)) => Some((start, "up")),
        _ => None,
    };
    if let Some((at, counting)) = timer {
        head.push(json!({"type": "spacer"}));
        head.push(
            json!({"type": "timer", "targetDate": iso8601_utc(at), "counting": counting,
            "fontSize": 15.0}),
        );
    }
    let mut rows = vec![json!({"type": "hstack", "children": head, "spacing": 8.0})];
    if let Some(b) = &c.body {
        rows.push(json!({"type": "text", "content": b, "fontSize": 13.0, "lineLimit": 2}));
    }
    if let Some(p) = c.progress {
        let mut bar = json!({"type": "progress", "value": p, "total": 1.0});
        if let Some(t) = &c.tint {
            bar["tint"] = json!(t);
        }
        rows.push(bar);
    }
    if !c.actions.is_empty() {
        let buttons: Vec<Value> = c
            .actions
            .iter()
            .map(|a| {
                let mut b = Map::new();
                b.insert("type".into(), json!("button"));
                b.insert("label".into(), json!(a.label));
                match &a.url {
                    Some(u) => b.insert("url".into(), json!(u)),
                    None => b.insert("action".into(), json!(a.id)),
                };
                if let Some(s) = &a.system_name {
                    b.insert("systemName".into(), json!(s));
                }
                Value::Object(b)
            })
            .collect();
        rows.push(json!({"type": "hstack", "children": buttons, "spacing": 8.0}));
    }
    json!({"type": "vstack", "children": rows, "spacing": 6.0, "alignment": "leading",
        "padding": 12.0})
}

/// Reference model of the content state (0008 §7): the request's JSON up to 1536 bytes,
/// else `{"z":"<base64 of raw deflate>","n":<length>}` (miniz level 9 as the reference
/// compressor; `z` is compared after inflating, `n` exactly).
fn model_state(raw: &str) -> String {
    if raw.len() <= 1536 {
        return raw.to_owned();
    }
    let z = base64::engine::general_purpose::STANDARD
        .encode(miniz_oxide::deflate::compress_to_vec(raw.as_bytes(), 9));
    json!({ "z": z, "n": raw.len() }).to_string()
}

/// Reference model of the bytes ActivityKit stores: the state travels as a JSON string in
/// `ContentState { json }`, so it is `{"json":"…"}` (11 bytes) around the state with every
/// `"` and `\` escaped once more (serde already wrote control characters as `\n` /
/// `\u00XX`, so those are the only characters left to escape).
fn model_escaped_len(c: &ActivityContent) -> usize {
    let state = model_state(&serde_json::to_string(c).unwrap());
    11 + state.len() + state.chars().filter(|ch| matches!(ch, '"' | '\\')).count()
}

/// Reference model of `validate` for the generated requests (no template).
fn model_valid(c: &ActivityContent) -> bool {
    /// An element (or one below it) with `set`.
    fn sets(v: &Value) -> bool {
        v.get("set").is_some_and(|s| !s.is_null())
            || v.get("children")
                .and_then(Value::as_array)
                .is_some_and(|c| c.iter().any(sets))
            || v.get("template").is_some_and(sets)
    }
    let slots = [
        "layout",
        "lockScreen",
        "small",
        "islandLeading",
        "islandTrailing",
        "islandCenter",
        "compactLeading",
        "compactTrailing",
        "minimal",
    ];
    let json = to_json(c);
    !c.title.trim().is_empty()
        && !slots.iter().any(|k| json.get(*k).is_some_and(sets))
        && c.actions.len() <= 3
        && c.progress.is_none_or(|p| (0.0..=1.0).contains(&p))
        && serde_json::to_string(c).unwrap().len() <= 65536
        && model_escaped_len(c) <= MAX_ACTIVITY_BYTES
}

/// Strategy: a body of `len` bytes, compressible (`x`, `"`) or not (letters and digits).
fn filler(len: usize) -> impl Strategy<Value = String> {
    prop_oneof![
        Just("x".repeat(len)),
        Just("\"".repeat(len / 2)),
        prop::collection::vec(
            prop::sample::select(
                &b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789"[..]
            ),
            len
        )
        .prop_map(|b| String::from_utf8(b).unwrap()),
    ]
}

proptest! {
    #![proptest_config(config())]

    /// The built layout follows the model; `filled` stores it once (filling again changes
    /// nothing); `small` travels under its own key and never shapes `layout`; a custom
    /// `layout` wins; `validate` accepts exactly what the model accepts.
    #[test]
    fn default_layout_follows_the_model(c in content(), custom in any::<bool>()) {
        prop_assert_eq!(c.validate().is_ok(), model_valid(&c), "{}", to_json(&c));
        prop_assert_eq!(to_json(&c.effective_layout()), model_layout(&c));

        let filled = c.clone().filled();
        prop_assert_eq!(to_json(filled.layout.as_ref().unwrap()), model_layout(&c));
        prop_assert_eq!(to_json(&filled.clone().filled()), to_json(&filled));
        prop_assert_eq!(to_json(&filled.small), to_json(&c.small));
        let without_small = ActivityContent { small: None, ..c.clone() };
        prop_assert_eq!(to_json(&without_small.effective_layout()), model_layout(&c));
        let sent = to_json(&c);
        prop_assert!(sent.get("layout").is_none());
        prop_assert_eq!(sent.get("small").cloned(), c.small.as_ref().map(to_json));

        if custom {
            let own = ActivityContent { layout: Some(WidgetElement::Spacer(SpacerElement::default())), ..c };
            prop_assert_eq!(to_json(&own.effective_layout()), json!({"type": "spacer"}));
            prop_assert_eq!(to_json(own.filled().layout.as_ref().unwrap()), json!({"type": "spacer"}));
        }
    }

    /// Own fields win over the template; an empty / blank own title takes the template's;
    /// fields the request leaves out come from the template (with `{{data.…}}` filled and
    /// `when` applied); `template` / `data` are consumed; a missing template is an error and
    /// a request without one is returned unchanged.
    #[test]
    fn own_fields_override_template(
        own_title in prop_oneof!["[ ]{0,2}", "[A-Za-z]{1,8}"],
        own_body in prop::option::of("[a-z ]{0,8}"),
        own_small in prop::option::of("[a-z]{1,4}"),
        name in "[a-z]{1,6}",
        eta in 0u32..120,
        late in any::<bool>(),
    ) {
        let tpl = json!({
            "title": "T {{data.name}}", "body": "tpl body", "icon": "bolt",
            "small": {"type": "text", "content": "{{data.eta}}m"},
            "lockScreen": {"type": "text", "content": "{{data.eta}} min"},
            "minimal": {"type": "text", "content": "!", "when": {"path": "data.late"}}
        }).to_string();
        let lookup = |k: &str| (k == "activity-template:t").then(|| tpl.clone());
        let c = ActivityContent {
            id: "a".into(),
            title: own_title.clone(),
            body: own_body.clone(),
            small: own_small.as_deref().map(text_el),
            template: Some("t".into()),
            data: Some(json!({"name": name, "eta": eta, "late": late})),
            ..Default::default()
        };
        prop_assert!(c.validate().is_ok(), "a templated request may leave the title blank");
        let r = resolve_activity_with(c.clone(), lookup, &Default::default()).unwrap();
        let want_title = if own_title.trim().is_empty() { format!("T {name}") } else { own_title };
        prop_assert_eq!(r.title, want_title);
        prop_assert_eq!(r.body, Some(own_body.unwrap_or_else(|| "tpl body".into())));
        prop_assert_eq!(r.icon.as_deref(), Some("bolt"));
        let want_small = own_small.unwrap_or_else(|| format!("{eta}m"));
        prop_assert_eq!(to_json(r.small.as_ref().unwrap())["content"].clone(), json!(want_small));
        prop_assert_eq!(to_json(r.lock_screen.as_ref().unwrap())["content"].clone(), json!(format!("{eta} min")));
        prop_assert_eq!(r.minimal.is_some(), late);
        prop_assert!(r.template.is_none() && r.data.is_none());

        let missing = ActivityContent { template: Some("nope".into()), ..c.clone() };
        prop_assert!(resolve_activity_with(missing, lookup, &Default::default()).is_err());
        let plain = ActivityContent { template: None, data: None, ..c };
        prop_assert_eq!(to_json(&resolve_activity_with(plain.clone(), lookup, &Default::default()).unwrap()), to_json(&plain));
    }

    /// `validate` accepts exactly the requests whose final content state fits the budget:
    /// the state (plain up to 1536 bytes, else compact) escaped as the `json` string of
    /// `ContentState`, and a request of at most 64 KiB. The body / `small` filler runs from
    /// empty past the cap, compressible or not, so plain, compact-and-fits, compact-over-4-KiB
    /// (incompressible around 4000 bytes) and over-the-cap all occur.
    #[test]
    fn size_check_counts_final_content_state(
        (len, filler) in prop_oneof![
            0usize..1600, 3600usize..4300, 60_000usize..70_000
        ].prop_flat_map(|len| (Just(len), filler(len))),
        in_small in any::<bool>(),
        icon in prop::option::of("[a-z]{1,8}"),
    ) {
        let mut c = ActivityContent {
            id: "a".into(), title: "T".into(), icon, ..Default::default()
        };
        if in_small { c.small = Some(text_el(&filler)) } else { c.body = Some(filler) }
        prop_assert_eq!(c.validate().is_ok(), model_valid(&c), "filler {} bytes", len);
        let raw = serde_json::to_string(&c).unwrap();
        if raw.len() > 65536 {
            prop_assert!(c.content_state_json().is_err());
            return Ok(());
        }
        prop_assert_eq!(c.content_state_bytes().unwrap(), model_escaped_len(&c));
    }

    /// Generated content → state → decode gives back the request's JSON; the state is the
    /// JSON itself iff it is at most 1536 bytes, else exactly `{"z", "n"}` with `n` its
    /// length; a state whose `n` is off by one, or whose `z` is cut, is rejected.
    #[test]
    fn content_state_round_trips(c in content(), len in 0usize..6000, bump in 1u64..3) {
        let c = ActivityContent { body: Some("x".repeat(len / 3) + &"y\"".repeat(len / 3)), ..c };
        let raw = serde_json::to_string(&c).unwrap();
        let state = c.content_state_json().unwrap();
        prop_assert_eq!(decode_content_state(&state).unwrap(), raw.clone());
        if raw.len() <= 1536 {
            prop_assert_eq!(state, raw);
            return Ok(());
        }
        let v: Value = serde_json::from_str(&state).unwrap();
        prop_assert_eq!(v.as_object().unwrap().len(), 2);
        prop_assert_eq!(v["n"].as_u64(), Some(raw.len() as u64));
        let z = v["z"].as_str().unwrap();
        let compact = |z: &str, n: usize| json!({ "z": z, "n": n }).to_string();
        prop_assert!(decode_content_state(&compact(z, raw.len() + bump as usize)).is_err());
        prop_assert!(decode_content_state(&compact(z, raw.len() - bump as usize)).is_err());
        prop_assert!(decode_content_state(&compact(&z[..z.len() / 8 * 4], raw.len())).is_err());
    }
}

/// The timer's ISO-8601 UTC spelling at the epoch, a leap day and a century boundary.
#[test]
fn timer_dates_are_iso8601_utc() {
    for (ms, iso) in [
        (0, "1970-01-01T00:00:00Z"),
        (951_782_400_000, "2000-02-29T00:00:00Z"),
        (1_763_051_445_999, "2025-11-13T16:30:45Z"),
        (4_107_542_400_000, "2100-03-01T00:00:00Z"),
    ] {
        assert_eq!(iso8601_utc(ms), iso);
    }
}
