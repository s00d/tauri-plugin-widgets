//! Stories: the stored-value format (ADR 0015) through the host's store, on the file
//! transports the native renderers share (macOS App Group file, Windows `widget_data.json`).
#![cfg(any(target_os = "macos", target_os = "windows"))]

use tauri_plugin_widgets::codec;
use tauri_plugin_widgets::store::{parse_store_map, DataMap};

use crate::common::*;

fn fixture(name: &str) -> String {
    std::fs::read_to_string(
        std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("tests/fixtures/codec")
            .join(name),
    )
    .unwrap()
}

/// The test app on its file store, and that file.
fn app_and_file() -> (App, std::path::PathBuf) {
    #[cfg(target_os = "macos")]
    return (
        App::clean_with_plugin_config(json!({"transport": "appGroup"})),
        store_paths().app_group_file.unwrap(),
    );
    #[cfg(target_os = "windows")]
    return (App::clean(), sandbox().join("win/widget_data.json"));
}

fn on_disk(file: &std::path::Path) -> DataMap {
    parse_store_map(&std::fs::read_to_string(file).unwrap()).unwrap()
}

fn flush(app: &App) {
    #[cfg(target_os = "macos")] // Windows writes before the call returns.
    app.widget().flush_store();
    #[cfg(not(target_os = "macos"))]
    let _ = app;
}

/// Given a store file exactly as 0.8.0 wrote it (pretty, every value plain),
/// When the new host reads every key, then sets one config,
/// Then every value reads back as written (no migration), only that config's stored bytes
/// become an envelope, every other key keeps its bytes, and the getters never hand JS an
/// envelope.
#[test]
fn a_0_8_0_store_reads_and_only_the_written_value_becomes_an_envelope() {
    let (app, file) = app_and_file();
    app.ok("set_items", json!({"key": "seed", "value": "1"}));
    flush(&app);
    std::fs::write(&file, fixture("legacy-0.8.0/widget_data.json")).unwrap();
    let before = on_disk(&file);
    let legacy: serde_json::Map<String, Value> =
        serde_json::from_str(&fixture("legacy-0.8.0/widget_data.json")).unwrap();

    for (k, v) in &legacy {
        assert_eq!(app.ok("get_items", json!({"key": k})), *v, "{k}");
    }
    let cfg = app.ok("get_widget_config", json!({"widgetId": "weather"}));
    assert_eq!(cfg["small"]["type"], "vstack", "{cfg}");

    let new = json!({"version": 1, "small": {"type": "text", "content": "new"}});
    app.ok(
        "set_widget_config",
        json!({"widgetId": "counter", "config": new}),
    );
    flush(&app);
    let after = on_disk(&file);
    let written = after["config:counter"].stored();
    assert!(written.starts_with("{\"n\":"), "{written}");
    assert_eq!(
        serde_json::from_str::<Value>(
            &codec::text(written, codec::MAX_STORED_VALUE_BYTES).unwrap()
        )
        .unwrap()["small"]["content"],
        "new"
    );
    for (k, v) in &before {
        if !k.starts_with("__meta_") {
            assert_eq!(after.get(k), Some(v), "{k} kept its stored bytes");
        }
    }
    // The write moved the nonce on (17 → 18); every other key reads as before.
    for (k, v) in legacy.iter().filter(|(k, _)| !k.starts_with("__meta_")) {
        assert_eq!(
            app.ok("get_items", json!({"key": k})),
            *v,
            "{k} after the write"
        );
    }
    let nonce = app.ok("get_items", json!({"key": "__meta_nonce__"}));
    assert!(
        nonce.as_str().and_then(|n| n.parse::<u64>().ok())
            > legacy["__meta_nonce__"]
                .as_str()
                .and_then(|n| n.parse().ok()),
        "{nonce}"
    );
    let got = app.ok("get_items", json!({"key": "config:counter"}));
    assert!(!got.as_str().unwrap().starts_with("{\"n\":"), "{got}");
}

/// Given a rollout store (plain and envelope values side by side) with one broken envelope,
/// When the app reads every key,
/// Then each reads as `mixed/expected.json` lists, and the broken one is an error, never its
/// raw text.
#[test]
fn a_mixed_store_reads_and_a_broken_envelope_is_an_error() {
    let (app, file) = app_and_file();
    app.ok("set_items", json!({"key": "seed", "value": "1"}));
    flush(&app);
    std::fs::write(&file, fixture("mixed/widget_data.json")).unwrap();
    let expected: serde_json::Map<String, Value> =
        serde_json::from_str(&fixture("mixed/expected.json")).unwrap();
    for (k, want) in &expected {
        let got = app.call("get_items", json!({"key": k}));
        match want.get("text") {
            Some(t) => assert_eq!(got.unwrap(), *t, "{k}"),
            None => assert!(got.is_err(), "{k}: {got:?}"),
        }
    }
}

/// Given a value one byte over `MAX_STORED_VALUE_BYTES`,
/// When the app stores it,
/// Then the write is refused (an error, never a truncation) and nothing is stored; a value at
/// the limit is stored and reads back.
#[test]
fn a_value_over_the_limit_is_refused() {
    let (app, file) = app_and_file();
    let max = codec::MAX_STORED_VALUE_BYTES;
    assert!(app
        .call(
            "set_items",
            json!({"key": "big", "value": "a".repeat(max + 1)})
        )
        .is_err());
    app.ok(
        "set_items",
        json!({"key": "edge", "value": "a".repeat(max)}),
    );
    flush(&app);
    let map = on_disk(&file);
    assert!(!map.contains_key("big"));
    assert!(map["edge"].stored().len() < 64 * 1024, "stored deflated");
    assert_eq!(
        app.ok("get_items", json!({"key": "edge"}))
            .as_str()
            .map(str::len),
        Some(max)
    );
}
