//! Corpus: the Wear OS complication slot (ADR 0014). `tests/fixtures/complication/*.json` —
//! a widget config with `complication` + a context → the resolved fields
//! (`resolve_complication`); the Kotlin port runs the same files and also checks the
//! per-type complication data (`types`, Wear only).

use serde_json::Value;
use std::path::PathBuf;
use tauri_plugin_widgets::models::WidgetConfig;
use tauri_plugin_widgets::resolve::{merge_data, resolve_complication, ResolveContext};

fn files() -> Vec<PathBuf> {
    let root = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/complication");
    let mut out: Vec<PathBuf> = std::fs::read_dir(&root)
        .unwrap()
        .map(|e| e.unwrap().path())
        .filter(|p| p.extension().and_then(|e| e.to_str()) == Some("json"))
        .collect();
    out.sort();
    assert!(!out.is_empty(), "no fixtures in {}", root.display());
    out
}

/// Given each complication fixture, when the slot resolves with the fixture's context (data
/// and state merged over the config's own, as the watch does), then text, title, value, the
/// range, icon and tap are the expected ones — for the raw config and for what the typed
/// store gate (`WidgetConfig`, ADR 0001) keeps of it: a bad field falls back alone.
#[test]
fn complication_fixtures_match() {
    for path in files() {
        let case: Value = serde_json::from_str(&std::fs::read_to_string(&path).unwrap())
            .unwrap_or_else(|e| panic!("{}: {e}", path.display()));
        let typed: WidgetConfig = serde_json::from_value(case["config"].clone())
            .unwrap_or_else(|e| panic!("{}: typed gate rejects it: {e}", path.display()));
        let stored = serde_json::to_value(&typed).unwrap();
        check(&path, &case, &case["config"], "raw");
        check(&path, &case, &stored, "typed gate");
    }
}

fn check(path: &std::path::Path, case: &Value, config: &Value, label: &str) {
    let c = &case["ctx"];
    let data = merge_data([config.get("data"), c.get("data")]);
    let state = merge_data([config.get("state"), c.get("state")]);
    let ctx = ResolveContext {
        now_ms: 0,
        locale: c["locale"].as_str().unwrap_or(""),
        instance: c.get("instance").and_then(Value::as_str),
        data: data.as_ref(),
        state: state.as_ref(),
        env: c.get("env"),
        is_preview: false,
    };
    let got = serde_json::to_value(resolve_complication(config, &ctx)).unwrap();
    assert_eq!(got, case["expected"], "{} ({label})", path.display());
}

/// Given a config without a `complication` slot, when it resolves, then there is nothing to show.
#[test]
fn no_slot_no_complication() {
    let config = serde_json::json!({ "small": { "type": "text", "content": "x" } });
    let ctx = ResolveContext::default();
    assert_eq!(
        serde_json::to_value(resolve_complication(&config, &ctx)).unwrap(),
        Value::Null
    );
}
