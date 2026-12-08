//! Windows Widgets Board with the app closed: the provider's helper process
//! (`--tauri-widgets-board`) runs `board::tap` / `board::card` over the store map, the
//! same core the host's own Board writes use.

use serde_json::{json, Value};
use tauri_plugin_widgets::board::{self, BoardTap, SET_VERB};
use tauri_plugin_widgets::store::{
    apply_delta, encode_pending_actions, parse_pending_actions, DataMap, WidgetActionEnvelope,
};

use crate::common::sv;

/// The text stored at `key` (every writer stores the envelope, ADR 0015).
fn get(map: &DataMap, key: &str) -> Option<String> {
    map.get(key).map(crate::common::text)
}

const NOW: u64 = 1_785_000_000_000;

fn store_with(config: Value) -> DataMap {
    let mut map = DataMap::new();
    map.insert("config:fit".into(), sv(&config.to_string()));
    map.insert("ac:group:fit".into(), sv("group.demo"));
    map
}

/// The card the Board shows for placement B1: its own once a tap drew it, else the
/// widget's (the provider's `CardKey`).
fn template(map: &DataMap) -> String {
    get(map, "ac:template:fit#B1")
        .or_else(|| get(map, "ac:template:fit"))
        .unwrap_or_default()
}

fn state(map: &DataMap) -> Value {
    serde_json::from_str(&get(map, "state:fit#B1").unwrap_or("{}".into())).unwrap()
}

/// The Board `Action.Execute` whose `data.tap` carries a `set`.
fn set_actions(card: &Value, out: &mut Vec<Value>) {
    match card {
        Value::Object(m) => {
            if m.get("type") == Some(&json!("Action.Execute"))
                && m.get("data").and_then(|d| d.get("tap")).is_some()
            {
                out.push(card.clone());
            }
            m.values().for_each(|v| set_actions(v, out));
        }
        Value::Array(a) => a.iter().for_each(|v| set_actions(v, out)),
        _ => {}
    }
}

fn tap(map: &mut DataMap, action: &Value) {
    let t = BoardTap {
        key: "fit".into(),
        instance: "B1".into(),
        verb: action["verb"].as_str().unwrap_or_default().into(),
        payload: action["data"].get("payload").cloned(),
        set: action["data"]["tap"]["set"]
            .as_object()
            .cloned()
            .unwrap_or_default(),
    };
    let delta = board::tap(map, &t, NOW, "en", None).expect("tap applies");
    apply_delta(map, &delta);
}

/// Given a Board widget whose link adds a glass of water (`set: {n: "$inc"}`) and whose
/// button copies the count (`set: {m: "{{state.n}}"}`, action `copied`), when the user taps
/// them on the Board with the app closed, then the provider writes the state as a widget
/// window tap does (operators against the current state, `{{state.…}}` filled at the tap),
/// redraws the card from it, and queues `$state` and the action for the app.
#[test]
fn a_board_set_tap_without_the_app_writes_state_and_redraws_the_card() {
    let mut map = store_with(json!({
        "state": {"n": 7},
        "medium": {"type": "vstack", "children": [
            {"type": "link", "set": {"n": "$inc"},
             "children": [{"type": "text", "content": "Water {{state.n}}"}]},
            {"type": "button", "label": "Copy", "set": {"m": "{{state.n}}"}, "action": "copied"}
        ]}
    }));
    let delta = board::card(&map, "fit", NOW, "en", None).expect("card");
    apply_delta(&mut map, &delta);
    assert!(template(&map).contains("Water 7"), "{}", template(&map));
    assert_eq!(get(&map, "ac:group:fit").unwrap(), "group.demo");

    // The link has no action and no url: it taps through the provider, raw `set` and all.
    let card: Value = serde_json::from_str(&template(&map)).unwrap();
    let mut actions = Vec::new();
    set_actions(&card, &mut actions);
    assert_eq!(actions.len(), 2, "{card}");
    let (link, button) = (&actions[0], &actions[1]);
    assert_eq!(link["verb"], SET_VERB);
    assert_eq!(link["data"]["tap"]["set"], json!({"n": "$inc"}));
    assert_eq!(button["verb"], "copied");
    assert_eq!(button["data"]["tap"]["set"], json!({"m": "{{state.n}}"}));

    // Two taps on the link before any redraw reached the Board: both count.
    tap(&mut map, link);
    tap(&mut map, link);
    assert_eq!(state(&map), json!({"n": 9}));
    assert!(template(&map).contains("Water 9"), "{}", template(&map));

    // The button's `{{state.n}}` is the state at the tap, not at the last draw.
    tap(&mut map, button);
    assert_eq!(state(&map), json!({"n": 9, "m": "9"}));

    let queued = parse_pending_actions(get(&map, "pending_actions").as_deref());
    let names: Vec<&str> = queued.iter().map(|e| e.action.as_str()).collect();
    assert_eq!(
        names,
        ["$state", "$state", "$state", "copied"],
        "{queued:?}"
    );
    let last_state: Value = serde_json::from_str(queued[2].payload.as_deref().unwrap()).unwrap();
    assert_eq!(last_state["state"], json!({"n": 9, "m": "9"}));
    assert!(queued
        .iter()
        .all(|e| e.group == "group.demo" && e.widget_id == "fit"));
    assert_eq!(queued[3].instance.as_deref(), Some("B1"));
}

/// Given a Board widget with a timeline entry later on, when the provider draws it with the
/// app closed, then the card shows the entry of now and names when the next one starts
/// (`ac:next:`), and a draw at that time shows the next entry.
#[test]
fn a_board_card_picks_the_entry_by_time_and_names_the_next_change() {
    let mut map = store_with(json!({
        "medium": {"type": "text", "content": "Green"},
        "entries": [{"at": NOW + 30_000, "medium": {"type": "text", "content": "Red"}}]
    }));
    let d = board::card(&map, "fit", NOW, "en", None).unwrap();
    apply_delta(&mut map, &d);
    assert!(template(&map).contains("Green"));
    assert_eq!(
        get(&map, "ac:next:fit").unwrap(),
        (NOW + 30_000).to_string()
    );

    let d = board::card(&map, "fit", NOW + 30_000, "en", None).unwrap();
    apply_delta(&mut map, &d);
    assert!(template(&map).contains("Red"), "{}", template(&map));
    assert!(!map.contains_key("ac:next:fit"));
}

/// Given a Board widget whose entries carry only `values` (contract v5, ADR 0015), when the
/// provider draws it with the app closed, then the card shows the top-level values before
/// the first entry and each entry's values from its `at`, naming every entry as the next
/// change: the base layout stays, only `{{entry.…}}` moves.
#[test]
fn a_board_card_steps_through_values_only_entries() {
    let mut map = store_with(json!({
        "requires": {"resolve": 5},
        "values": {"color": "Green"},
        "medium": {"type": "text", "content": "Light {{entry.color}}"},
        "entries": [
            {"at": NOW + 30_000, "values": {"color": "Yellow"}},
            {"at": NOW + 35_000, "values": {"color": "Red"}}
        ]
    }));
    for (at, color, next) in [
        (NOW, "Green", Some(NOW + 30_000)),
        (NOW + 30_000, "Yellow", Some(NOW + 35_000)),
        (NOW + 35_000, "Red", None),
    ] {
        let d = board::card(&map, "fit", at, "en", None).unwrap();
        apply_delta(&mut map, &d);
        assert!(
            template(&map).contains(&format!("Light {color}")),
            "{}",
            template(&map)
        );
        assert_eq!(
            get(&map, "ac:next:fit"),
            next.map(|n| n.to_string()),
            "{color}"
        );
    }
}

/// Given a Board widget with a running countdown, when the provider draws it, then it names
/// the next redraw one Board tick later.
#[test]
fn a_running_timer_names_the_next_board_tick() {
    let mut map = store_with(json!({
        "medium": {"type": "timer", "targetDate": "2030-01-01T00:00:00Z"}
    }));
    let d = board::card(&map, "fit", NOW, "en", None).unwrap();
    apply_delta(&mut map, &d);
    assert_eq!(
        get(&map, "ac:next:fit").unwrap(),
        (NOW + tauri_plugin_widgets::adaptive_card::BOARD_TICK_MS).to_string()
    );
}

/// Given a Board countdown (the Board redraws only when the provider does), when it is drawn
/// with 2 min 30 s and then 5 s left, then it shows whole minutes that stay true until the
/// next redraw ("3 min", then "<1 min", never a stale "0:24") and names that redraw: when
/// the minute count drops, and at the end.
#[test]
fn a_board_countdown_shows_minutes_that_stay_true_until_the_next_redraw() {
    let target = NOW + 150_000;
    let mut map = store_with(json!({
        "medium": {"type": "timer", "targetDate": "2026-07-25T17:22:30Z", "counting": "down"}
    }));
    let d = board::card(&map, "fit", NOW, "en", None).unwrap();
    apply_delta(&mut map, &d);
    assert!(template(&map).contains("\"3 min\""), "{}", template(&map));
    assert_eq!(
        get(&map, "ac:next:fit").unwrap(),
        (target - 120_000).to_string()
    );

    let d = board::card(&map, "fit", target - 5_000, "en", None).unwrap();
    apply_delta(&mut map, &d);
    assert!(template(&map).contains("\"<1 min\""), "{}", template(&map));
    assert_eq!(get(&map, "ac:next:fit").unwrap(), target.to_string());
}

/// Columns that stack more than one `size: "Stretch"` image, with the path to each.
fn stacked_stretch(v: &Value, path: &str, out: &mut Vec<String>) {
    fn stretch_images(v: &Value) -> usize {
        match v {
            Value::Object(m) if m.get("type") == Some(&json!("Column")) => 0,
            Value::Object(m) => {
                let own = (m.get("type") == Some(&json!("Image"))
                    && m.get("size") == Some(&json!("Stretch"))) as usize;
                own + m.values().map(stretch_images).sum::<usize>()
            }
            Value::Array(a) => a.iter().map(stretch_images).sum(),
            _ => 0,
        }
    }
    match v {
        Value::Object(m) => {
            if m.get("type") == Some(&json!("Column")) {
                let n = m.get("items").map_or(0, stretch_images);
                if n > 1 {
                    out.push(format!("{path}: {n}"));
                }
            }
            m.iter()
                .for_each(|(k, x)| stacked_stretch(x, &format!("{path}.{k}"), out));
        }
        Value::Array(a) => a
            .iter()
            .enumerate()
            .for_each(|(i, x)| stacked_stretch(x, &format!("{path}[{i}]"), out)),
        _ => {}
    }
}

/// Given every example preset, when its Widgets Board card is built (normalized for Windows,
/// as the host does), then no column stacks two `Stretch` images: the Board draws such a
/// card blank, all of it (Traffic Light: three lights in a column; VM repro
/// `target/device/windows/r5/var-s3col.png`, one `Stretch` image per column renders).
#[cfg(feature = "rasterize")]
#[test]
fn no_board_card_stacks_stretch_images_in_a_column() {
    use tauri_plugin_widgets::{
        adaptive_card::board_card, capabilities::WidgetPlatform, models::WidgetConfig, normalize,
    };
    let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/resolve");
    let mut bad = Vec::new();
    for entry in std::fs::read_dir(dir).unwrap() {
        let path = entry.unwrap().path();
        let name = path.file_name().unwrap().to_string_lossy().to_string();
        if !name.starts_with("example-") {
            continue;
        }
        let case: Value = serde_json::from_str(&std::fs::read_to_string(&path).unwrap()).unwrap();
        let cfg: WidgetConfig = serde_json::from_value(case["config"].clone()).unwrap();
        let cfg = normalize::normalize(&cfg, WidgetPlatform::Windows).config;
        let now = case["ctx"]["nowMs"].as_u64().unwrap_or(0);
        if let Some((r, _)) = board_card(&cfg, None, now, "en", None) {
            let mut out = Vec::new();
            stacked_stretch(&r.card, "", &mut out);
            bad.extend(out.into_iter().map(|p| format!("{name}{p}")));
        }
    }
    assert!(bad.is_empty(), "{bad:#?}");
}

/// Given a Board widget whose queue holds an action the app has not taken
/// (`tests/fixtures/tap-queue/queue-behind-action.json`), when taps that read `{{state.…}}`
/// come in on the Board, then they are not applied but queued as `$tap` envelopes behind it
/// (raw `set` / `action` / `payload` and `instance`), and the state stays; a tap without
/// state reads, or one of another widget, applies at once.
#[test]
fn a_board_tap_reading_state_queues_behind_an_untaken_action() {
    let fx: Value = serde_json::from_str(include_str!(
        "../fixtures/tap-queue/queue-behind-action.json"
    ))
    .unwrap();
    let id = fx["widgetId"].as_str().unwrap();
    let config = json!({"small": {"type": "text", "content": "x"}}).to_string();
    let mut map = DataMap::new();
    for w in [id, "other"] {
        map.insert(format!("config:{w}"), sv(&config));
    }
    // The taps' placement (B1) holds the state: the Board writes there.
    map.insert(format!("state:{id}#B1"), sv(&fx["state"].to_string()));
    let queue: Vec<_> = fx["queue"]
        .as_array()
        .unwrap()
        .iter()
        .map(|e| {
            let a = e["action"].as_str().unwrap();
            WidgetActionEnvelope::new(a, None, e["widgetId"].as_str().unwrap(), "default")
        })
        .collect();
    map.insert(
        "pending_actions".into(),
        sv(&encode_pending_actions(&queue).unwrap()),
    );
    for t in fx["taps"].as_array().unwrap() {
        let tap = &t["tap"];
        let bt = BoardTap {
            key: t["widgetId"].as_str().unwrap().into(),
            instance: "B1".into(),
            verb: tap["action"].as_str().unwrap_or(SET_VERB).into(),
            payload: tap.get("payload").cloned(),
            set: tap["set"].as_object().cloned().unwrap_or_default(),
        };
        let delta = board::tap(&map, &bt, NOW, "en", None).expect("tap applies");
        apply_delta(&mut map, &delta);
    }
    let state: Value =
        serde_json::from_str(&get(&map, &format!("state:{id}#B1")).unwrap()).unwrap();
    assert_eq!(state, fx["stateAfterTaps"]);
    let queued: Vec<Value> = parse_pending_actions(get(&map, "pending_actions").as_deref())
        .into_iter()
        .filter(|e| e.widget_id == id && e.action != "$state")
        .map(|e| {
            let mut v = json!({"action": e.action, "widgetId": e.widget_id});
            if let Some(p) = e.payload {
                v["payload"] = serde_json::from_str(&p).unwrap();
            }
            v
        })
        .collect();
    // A Board `$tap` names its placement (the fixture's taps have none).
    let mut expected = fx["queueAfterTaps"].clone();
    for e in expected.as_array_mut().unwrap() {
        if e["action"] == "$tap" {
            e["payload"]["instance"] = json!("B1");
        }
    }
    assert_eq!(Value::Array(queued), expected);
}

/// Given a calculator on the Board (one card for every placement) with the app closed,
/// when the user types 5 - 2 - 1 = there, then every tap reads and writes the one layer
/// the app answers into: the tap's placement (`state:calc#B1`, the instance its action
/// carries, as on Android). The Board's taps went to `state:calc` while the app wrote the
/// operator's result into the placement, so the queued taps read the stale entry and the
/// card showed "21" and "-16" instead of 2.
#[test]
fn a_board_tap_writes_its_placement_the_layer_the_app_answers_into() {
    let config = json!({"state": {"d": ""}, "small": {"type": "text", "content": "{{state.d}}"}});
    let mut map = DataMap::new();
    map.insert("config:calc".into(), sv(&config.to_string()));
    let tap = |map: &mut DataMap, verb: &str, set: Value| {
        let t = BoardTap {
            key: "calc".into(),
            instance: "B1".into(),
            verb: verb.into(),
            payload: None,
            set: set.as_object().cloned().unwrap_or_default(),
        };
        let delta = board::tap(map, &t, NOW, "en", None).expect("tap applies");
        apply_delta(map, &delta);
    };
    // 5, then the operator (none pending: a local `set`), then 2.
    tap(&mut map, SET_VERB, json!({"d": "{{state.d}}5"}));
    tap(
        &mut map,
        SET_VERB,
        json!({"a": "{{state.d}}", "op": "-", "d": null}),
    );
    tap(&mut map, SET_VERB, json!({"d": "{{state.d}}2"}));
    // The second operator computes: an action for the app, which is closed.
    tap(&mut map, "op|{{state.a}}|{{state.d}}", json!({}));
    // Behind it, 1 and = wait as `$tap`.
    tap(&mut map, SET_VERB, json!({"d": "{{state.d}}1"}));
    tap(&mut map, "eq|{{state.a}}|{{state.d}}", json!({}));

    let own: Value =
        serde_json::from_str(&get(&map, "state:calc#B1").unwrap_or("{}".into())).unwrap();
    assert_eq!(
        own,
        json!({"a": "5", "op": "-", "d": "2"}),
        "the taps write the placement"
    );
    assert!(
        !map.contains_key("state:calc"),
        "nothing widget-wide: {map:?}"
    );
    assert!(
        map.contains_key("ac:template:calc#B1"),
        "the placement's card is drawn"
    );
    let queued = parse_pending_actions(get(&map, "pending_actions").as_deref());
    let names: Vec<&str> = queued.iter().map(|e| e.action.as_str()).collect();
    assert_eq!(
        names,
        ["$state", "$state", "$state", "$state", "op|5|2", "$tap", "$tap"],
        "{queued:?}"
    );
    // The placement has its own card now, so the provider names it (`CardKey`): a tap and a
    // redraw under `calc#B1` draw from the widget's config.
    let t = BoardTap {
        key: "calc#B1".into(),
        instance: "B1".into(),
        verb: SET_VERB.into(),
        payload: None,
        set: json!({"x": "$inc"}).as_object().cloned().unwrap(),
    };
    let delta = board::tap(&map, &t, NOW, "en", None).expect("a tap under the placement key");
    apply_delta(&mut map, &delta);
    assert!(board::card(&map, "calc#B1", NOW, "en", None).is_some());
    let queued = parse_pending_actions(get(&map, "pending_actions").as_deref());
    for e in &queued {
        assert_eq!(e.instance.as_deref(), Some("B1"), "{e:?}");
        if e.action == "$tap" {
            let p: Value = serde_json::from_str(e.payload.as_deref().unwrap()).unwrap();
            assert_eq!(p["instance"], "B1", "{p}");
        }
    }
}

/// Given a group holding every example preset's config and data, each an envelope
/// (ADR 0015),
/// When the Board draws one placement,
/// Then exactly that placement's stored values are decoded (its config and its data), never
/// the other presets': a whole map in memory stays in its stored form.
#[test]
fn drawing_one_placement_decodes_only_its_own_values() {
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/resolve");
    let mut map = DataMap::new();
    let mut ids = Vec::new();
    for e in std::fs::read_dir(&root).unwrap() {
        let name = e.unwrap().file_name().into_string().unwrap();
        let Some(id) = name
            .strip_prefix("example-")
            .and_then(|n| n.strip_suffix(".json"))
        else {
            continue;
        };
        let fx: Value =
            serde_json::from_str(&std::fs::read_to_string(root.join(&name)).unwrap()).unwrap();
        map.insert(format!("config:{id}"), sv(&fx["config"].to_string()));
        map.insert(format!("data:{id}"), sv(&json!({"v": 1}).to_string()));
        ids.push(id.to_owned());
    }
    assert!(ids.len() >= 19, "{ids:?}");
    let before = tauri_plugin_widgets::codec::inflations();
    board::card(&map, "crypto", NOW, "en", None).expect("card");
    assert_eq!(tauri_plugin_widgets::codec::inflations() - before, 2);
}
