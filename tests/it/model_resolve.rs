//! Property tests of the render-time contract (`src/resolve.rs`): invariants that must hold
//! for any config, not just the shared fixtures. Shrunk counterexamples belong in
//! `tests/fixtures/resolve/` so the Swift, Kotlin and TypeScript ports check them too.

use proptest::prelude::*;
use serde_json::{json, Value};
use tauri_plugin_widgets::models::WidgetConfig;
use tauri_plugin_widgets::resolve::{
    active_layouts, next_change_ms, resolve, source_url_allowed, upcoming_changes, ResolveContext,
    ENV_KEYS, FAMILIES, PLATFORMS,
};

fn text() -> impl Strategy<Value = String> {
    // Brace-heavy alphabet: exercises placeholder scanning, unclosed and nested braces.
    "[a-z{}. ]{0,14}"
}

fn element() -> impl Strategy<Value = Value> {
    let leaf = prop_oneof![
        text().prop_map(|s| json!({"type": "text", "content": s})),
        (0.0f64..1.0)
            .prop_map(|v| json!({"type": "progress", "value": v, "bind": {"value": "data.p"}})),
        text().prop_map(|s| json!({"type": "image", "url": s})),
    ];
    leaf.prop_recursive(4, 32, 4, |inner| {
        prop::collection::vec(inner, 0..4).prop_map(|c| json!({"type": "vstack", "children": c}))
    })
}

fn config() -> impl Strategy<Value = Value> {
    (
        prop::option::of(element()),
        prop::collection::vec((0u64..10_000, prop::option::of(element())), 0..5),
        prop::collection::btree_map("[a-z]{1,3}", text(), 0..3),
        prop::option::of(0.0f64..1.0),
    )
        .prop_map(|(small, entries, strings, p)| {
            let entries: Vec<Value> = entries
                .into_iter()
                .map(|(at, el)| match el {
                    Some(el) => json!({"at": at, "small": el}),
                    None => json!({"at": at}),
                })
                .collect();
            let mut cfg = json!({"entries": entries, "strings": {"en": strings}});
            if let Some(s) = small {
                cfg["small"] = s;
            }
            if let Some(p) = p {
                cfg["data"] = json!({"p": p, "inj": "{{data.p}}"});
            }
            cfg
        })
}

fn ctx(now: u64) -> ResolveContext<'static> {
    ResolveContext {
        now_ms: now,
        locale: "en",
        instance: Some("i"),
        ..Default::default()
    }
}

proptest! {
    #![proptest_config(ProptestConfig { cases: 256, failure_persistence: None, ..ProptestConfig::default() })]

    #[test]
    fn resolve_keeps_version_and_strips_meta(cfg in config(), now in 0u64..12_000) {
        let out = resolve(&cfg, &ctx(now));
        prop_assert!(out.get("version").is_some());
        for key in ["entries", "strings", "data", "source", "defaultLocale"] {
            prop_assert!(out.get(key).is_none(), "{key} leaked");
        }
        prop_assert!(!out.to_string().contains("\"bind\""));
    }

    #[test]
    fn next_change_is_strictly_future_and_nothing_changes_before_it(cfg in config(), now in 0u64..12_000) {
        if let Some(t) = next_change_ms(&cfg, now) {
            prop_assert!(t > now);
            prop_assert_eq!(active_layouts(&cfg, now), active_layouts(&cfg, t - 1));
        } else {
            prop_assert_eq!(active_layouts(&cfg, now), active_layouts(&cfg, u64::MAX));
        }
    }

    #[test]
    fn upcoming_is_sorted_unique_bounded(cfg in config(), now in 0u64..12_000, limit in 0usize..8) {
        let v = upcoming_changes(&cfg, now, limit);
        prop_assert!(v.len() <= limit);
        prop_assert!(v.windows(2).all(|w| w[0] < w[1]));
        prop_assert!(v.iter().all(|t| *t > now));
        prop_assert_eq!(v.first().copied(), if limit == 0 { None } else { next_change_ms(&cfg, now) });
    }

    #[test]
    fn data_values_are_not_interpolated_again(p in 0.0f64..1.0) {
        // A data value containing `{{…}}` is inserted literally (no template injection).
        let cfg = json!({"small": {"type": "text", "content": "{{data.inj}}"}, "data": {"inj": "{{data.p}}", "p": p}});
        let data = cfg["data"].clone();
        let out = resolve(&cfg, &ResolveContext { now_ms: 0, locale: "en", instance: None, data: Some(&data), state: None, env: None, is_preview: false });
        prop_assert_eq!(&out["small"]["content"], "{{data.p}}");
    }

    #[test]
    fn resolve_is_idempotent_on_its_output(cfg in config(), now in 0u64..12_000) {
        let once = resolve(&cfg, &ctx(now));
        // Placeholders are gone after one pass unless they came from data/strings.
        let twice = resolve(&once, &ctx(now));
        prop_assert_eq!(once.get("version"), twice.get("version"));
        prop_assert_eq!(once.get("small").is_some(), twice.get("small").is_some());
    }

    #[test]
    fn widget_config_roundtrip_is_stable(cfg in config()) {
        if let Ok(c) = serde_json::from_value::<WidgetConfig>(cfg) {
            let a = serde_json::to_value(&c).unwrap();
            let b = serde_json::to_value(serde_json::from_value::<WidgetConfig>(a.clone()).unwrap()).unwrap();
            prop_assert_eq!(a, b);
        }
    }

    #[test]
    fn plain_http_only_reaches_loopback(host in "[a-z0-9.@:-]{1,20}", path in "[a-z/?#]{0,8}") {
        let url = format!("http://{host}{path}");
        if source_url_allowed(&url) {
            let authority = host.split(['/', '?', '#']).next().unwrap();
            prop_assert!(!authority.contains('@'));
            let h = authority.split(':').next().unwrap();
            prop_assert!(h.eq_ignore_ascii_case("localhost") || h == "127.0.0.1", "{url}");
        }
    }
}

// Root `env` (contract v4): what the renderer knows about the surface.

/// Env keys a config may read: every key of the contract plus one no renderer fills.
fn env_key_names() -> Vec<&'static str> {
    ENV_KEYS
        .iter()
        .map(|(k, _, _)| *k)
        .chain(["missing"])
        .collect()
}

/// A renderer's `env`: each contract key present or missing, values from the contract.
fn env_value() -> impl Strategy<Value = Value> {
    (
        prop::option::of(any::<bool>()),
        prop::option::of(any::<bool>()),
        prop::option::of(prop::sample::select(FAMILIES.to_vec())),
        prop::option::of(prop::sample::select(PLATFORMS.to_vec())),
        prop::option::of(any::<bool>()),
        prop::option::of(prop::sample::select(vec![
            "fullColor",
            "accented",
            "vibrant",
        ])),
        prop::option::of(prop::sample::select(vec![
            "circular",
            "rectangular",
            "inline",
        ])),
    )
        .prop_map(|(stale, full, family, platform, shows, mode, kind)| {
            let mut m = serde_json::Map::new();
            for (k, v) in [
                ("isStale", stale.map(Value::from)),
                ("isFullscreen", full.map(Value::from)),
                ("family", family.map(Value::from)),
                ("platform", platform.map(Value::from)),
                ("showsBackground", shows.map(Value::from)),
                ("renderingMode", mode.map(Value::from)),
                ("accessoryKind", kind.map(Value::from)),
            ] {
                if let Some(v) = v {
                    m.insert(k.into(), v);
                }
            }
            Value::Object(m)
        })
}

/// Children reading `{root}.{key}` every way a config can: text, `when` (truthy, `eq`,
/// `exists`), `bind`, and a toggle whose `set` names a state key.
fn env_children(root: &'static str) -> impl Strategy<Value = Vec<Value>> {
    let probe = (
        prop::sample::select(env_key_names()),
        0u8..6,
        prop::sample::select(vec![
            json!(true),
            json!(false),
            json!("small"),
            json!("ios"),
        ]),
    )
        .prop_map(move |(k, kind, eq)| {
            let p = format!("{root}.{k}");
            match kind {
                0 => json!({"type": "text", "content": format!("{k}={{{{{p}}}}}")}),
                1 => json!({"type": "text", "content": k, "when": {"path": p}}),
                2 => json!({"type": "text", "content": k, "when": {"path": p, "eq": eq}}),
                3 => json!({"type": "text", "content": k, "when": {"path": p, "exists": false}}),
                4 => json!({"type": "text", "content": "lit", "bind": {"content": p}}),
                _ => json!({"type": "toggle", "isOn": false, "bind": {"isOn": p},
                    "set": {k: "$toggle"}}),
            }
        });
    prop::collection::vec(probe, 0..8)
}

fn stack(children: Vec<Value>) -> Value {
    json!({"small": {"type": "vstack", "children": children}})
}

fn env_ctx<'a>(
    data: Option<&'a Value>,
    state: Option<&'a Value>,
    env: Option<&'a Value>,
) -> ResolveContext<'a> {
    ResolveContext {
        now_ms: 0,
        locale: "en",
        instance: None,
        data,
        state,
        env,
        is_preview: false,
    }
}

proptest! {
    #![proptest_config(ProptestConfig { cases: 256, failure_persistence: None, ..ProptestConfig::default() })]

    /// `env` reads like `data`: the same children over `env.*` with `ctx.env = E` resolve to
    /// what they resolve to over `data.*` with `ctx.data = E` (text, `when`, `bind`).
    #[test]
    fn env_behaves_as_data(env in env_value(), children in env_children("env")) {
        let on_env = resolve(&stack(children.clone()), &env_ctx(None, None, Some(&env)));
        let as_data: Value = serde_json::from_str(
            &serde_json::to_string(&stack(children)).unwrap().replace("\"env.", "\"data.").replace("{{env.", "{{data."),
        ).unwrap();
        let on_data = resolve(&as_data, &env_ctx(Some(&env), None, None));
        prop_assert_eq!(on_env, on_data);
    }

    /// A key the renderer does not fill (or no `env` at all) is falsey: `when` on it drops
    /// the child, `exists: false` keeps it, its placeholder prints nothing and `bind` keeps
    /// the literal.
    #[test]
    fn missing_env_key_is_falsey(env in prop::option::of(env_value()), key in prop::sample::select(env_key_names())) {
        let present = env.as_ref().is_some_and(|e| e.get(key).is_some());
        let p = format!("env.{key}");
        let cfg = stack(vec![
            json!({"type": "text", "content": "truthy", "when": {"path": p}}),
            json!({"type": "text", "content": "absent", "when": {"path": p, "exists": false}}),
            json!({"type": "text", "content": format!("[{{{{{p}}}}}]")}),
            json!({"type": "text", "content": "lit", "bind": {"content": p}}),
        ]);
        let out = resolve(&cfg, &env_ctx(None, None, env.as_ref()));
        let texts: Vec<Value> = out["small"]["children"].as_array().unwrap().iter().map(|c| c["content"].clone()).collect();
        if !present {
            prop_assert_eq!(texts, vec![json!("absent"), json!("[]"), json!("lit")]);
        } else {
            prop_assert!(!texts.contains(&json!("absent")));
            prop_assert!(!texts.contains(&json!("[]")));
        }
    }

    /// `set` never writes `env`: it passes through to the renderer unchanged, and state —
    /// even a state key named `env` — never shadows the `env` root.
    #[test]
    fn set_never_writes_env(env in env_value(), shadow in env_value(), children in env_children("env")) {
        let cfg = stack(children.clone());
        let state = json!({"env": shadow, "isStale": true, "family": "large"});
        let with_state = resolve(&cfg, &env_ctx(None, Some(&state), Some(&env)));
        prop_assert_eq!(&with_state, &resolve(&cfg, &env_ctx(None, None, Some(&env))));
        // Toggles carry no `when`, so every one survives with its `set` as written.
        let sets_in: Vec<&Value> = children.iter().filter_map(|c| c.get("set")).collect();
        let sets_out: Vec<&Value> = with_state["small"]["children"].as_array().unwrap()
            .iter().filter_map(|c| c.get("set")).collect();
        prop_assert_eq!(sets_out, sets_in);
        // `state.env.*` reads the state key, not the root.
        let out = resolve(&stack(vec![json!({"type": "text", "content": "{{state.env.family}}|{{env.family}}"})]),
            &env_ctx(None, Some(&state), Some(&env)));
        let want = format!(
            "{}|{}",
            shadow.get("family").and_then(Value::as_str).unwrap_or(""),
            env.get("family").and_then(Value::as_str).unwrap_or("")
        );
        prop_assert_eq!(&out["small"]["children"][0]["content"], &json!(want));
    }
}
