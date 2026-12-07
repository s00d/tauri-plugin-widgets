//! Stories: an unreadable macOS store file is never overwritten (ADR 0012 core 4, ADR 0011
//! I4): a transport that exists but does not parse is not an empty map.
#![cfg(target_os = "macos")]

use crate::common::*;

/// Given an app on `transport: "appGroup"` whose App Group file holds a key and a widget
/// state,
/// When the file stops parsing (a damaged or half-written file),
/// Then `setWidgetState` fails with an IO error and the file's bytes are unchanged;
/// When the file is repaired,
/// Then the next `setWidgetState` succeeds and the file keeps every old key next to it.
#[test]
fn an_unreadable_app_group_file_is_never_overwritten() {
    let app = App::clean_with_plugin_config(json!({"transport": "appGroup"}));
    let file = store_paths().app_group_file.unwrap();
    app.ok("set_items", json!({"key": "kept", "value": "1"}));
    app.ok(
        "set_widget_state",
        json!({"widgetId": "w", "patch": {"n": 1}, "skipReload": true}),
    );
    app.widget().flush_store();
    let good = std::fs::read_to_string(&file).expect("the host wrote the App Group file");

    // 1. Unreadable: the write fails, nothing is written.
    let torn = &good[..good.len() / 2];
    std::fs::write(&file, torn).unwrap();
    let e = app
        .call(
            "set_widget_state",
            json!({"widgetId": "w", "patch": {"n": 2}, "skipReload": true}),
        )
        .expect_err("a write over an unreadable store file");
    // `Io` has no kind of its own (it is `Error`); its wire prefix tells it apart.
    assert_eq!(err_kind(&e), "Error");
    assert!(
        e.as_str().is_some_and(|s| s.starts_with("IO error: ")),
        "{e}"
    );
    app.widget().flush_store();
    assert_eq!(
        std::fs::read_to_string(&file).unwrap(),
        torn,
        "file changed"
    );

    // 2. Repaired: the next write lands next to every old key.
    std::fs::write(&file, &good).unwrap();
    assert_eq!(
        app.ok(
            "set_widget_state",
            json!({"widgetId": "w", "patch": {"m": 3}, "skipReload": true}),
        ),
        json!({"n": 1, "m": 3})
    );
    app.widget().flush_store();
    let map: serde_json::Map<String, Value> =
        serde_json::from_str(&std::fs::read_to_string(&file).unwrap()).unwrap();
    // Stored values are envelopes (ADR 0015).
    let kept = map.get("kept").and_then(Value::as_str);
    let kept = kept.map(|s| {
        tauri_plugin_widgets::codec::text(s, tauri_plugin_widgets::codec::MAX_STORED_VALUE_BYTES)
            .unwrap()
    });
    assert_eq!(kept.as_deref(), Some("1"), "{map:?}");
    assert!(map.contains_key("state:w"), "{map:?}");
}

/// Given a running activity on `transport: "appGroup"`,
/// When its App Group file stops parsing and the app ends it with final content,
/// Then `endActivity` fails with the write's IO error and the activity still runs (the final
/// content never showed, so it is not ended silently);
/// When the file is repaired,
/// Then the same end succeeds and the activity is gone.
#[test]
fn an_end_whose_final_content_fails_is_not_ended() {
    let app = App::clean_with_plugin_config(json!({"transport": "appGroup"}));
    let file = store_paths().app_group_file.unwrap();
    app.ok(
        "start_activity",
        json!({"content": {"id": "dl", "title": "Download"}}),
    );
    app.widget().flush_store();
    let good = std::fs::read_to_string(&file).unwrap();
    let end = json!({"id": "dl", "content": {"id": "dl", "title": "Done"}});

    std::fs::write(&file, &good[..good.len() / 2]).unwrap();
    let e = app
        .call("end_activity", end.clone())
        .expect_err("the final content could not be written");
    assert!(
        e.as_str().is_some_and(|s| s.starts_with("IO error: ")),
        "{e}"
    );
    assert_eq!(app.ok("list_activities", json!({})), json!(["dl"]));

    std::fs::write(&file, &good).unwrap();
    assert_eq!(app.ok("end_activity", end), json!(true));
    assert_eq!(app.ok("list_activities", json!({})), json!([]));
}
