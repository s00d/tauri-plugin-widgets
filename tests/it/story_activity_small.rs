//! Stories: the activity `small` slot (iOS 18 / watchOS Smart Stack). As the typed JSX kit
//! builds it (`tests/fixtures/resolve/jsx-env-small.json`, checked against the kit's
//! output in tests/unit/typed.test.tsx) it is a template `resolve_activity` accepts and
//! fills; over IPC it is its own key, never part of the stored layout, and shares the
//! request's 4 KiB budget.
#![cfg(not(any(target_os = "android", target_os = "ios")))]

use crate::common::App;
use serde_json::{json, Value};
use tauri_plugin_widgets::models::{resolve_activity, ActivityContent};

/// Given the JSX-built template registered as `ride`, when a request sends only data,
/// then `small` is filled from `data` and the `env` reads fall back to missing (falsey):
/// the plugin side has no surface, the device renderer fills `env` later.
#[test]
fn jsx_small_slot_template_resolves() {
    let fixture: Value =
        serde_json::from_str(include_str!("../fixtures/resolve/jsx-env-small.json")).unwrap();
    let tpl = fixture["config"].to_string();
    let req = ActivityContent {
        id: "r1".into(),
        template: Some("ride".into()),
        data: Some(json!({"eta": 4})),
        ..Default::default()
    };
    let r = resolve_activity(req, |k| {
        (k == "activity-template:ride").then(|| tpl.clone())
    })
    .unwrap();
    assert_eq!(
        serde_json::to_value(r.small.expect("small slot kept")).unwrap(),
        json!({"type": "vstack", "children": [
            {"type": "text", "content": "/ 4"},
            {"type": "text", "content": "not standby"},
            {"type": "toggle", "isOn": false},
            {"type": "progress", "value": 0.5, "total": 1.0, "label": "x"},
        ]})
    );
}

/// `start_activity` content: the push fixture (`tests/activity-push/content.json`, the
/// state the APNs / FCM fixtures carry) with a `small` text of `len` bytes.
fn pushed_with_small(id: &str, len: usize) -> Value {
    let mut c: Value =
        serde_json::from_str(include_str!("../activity-push/content.json")).unwrap();
    c["id"] = json!(id);
    c["small"] = json!({"type": "text", "content": "s".repeat(len)});
    c
}

/// Bytes the 4 KiB budget counts for `content`: the escaped content state ActivityKit
/// stores (`ActivityContent::content_state_bytes`). The `small` text is plain `s`, one
/// byte each escaped or not.
fn budget_bytes(content: &Value) -> usize {
    let c: ActivityContent = serde_json::from_value(content.clone()).unwrap();
    c.content_state_bytes().unwrap()
}

/// The layout stored for activity `id` (the `small` of its widget config).
fn stored_layout(app: &App, id: &str) -> Value {
    app.ok(
        "get_widget_config",
        json!({"widgetId": format!("activity.{id}")}),
    )["small"]
        .clone()
}

/// Given the push fixture's activity with a `small` slot,
/// When the app starts it, updates it with another `small`, then with a `small` one byte
/// past the shared 4 KiB budget, then with one that fills it exactly,
/// Then start and updates are accepted and the stored layout stays the fixture's own
/// (`small` is its own key, never folded into the layout); the oversize update is rejected
/// and changes nothing.
#[test]
fn small_slot_travels_alone_within_the_shared_budget() {
    let app = App::new();
    let id = "story-small-push";
    let fixture: Value =
        serde_json::from_str(include_str!("../activity-push/content.json")).unwrap();

    let started = app.ok(
        "start_activity",
        json!({"content": pushed_with_small(id, 2)}),
    );
    assert_eq!(started["id"], json!(id));
    assert_eq!(app.ok("list_activities", json!({})), json!([id]));
    let stored = stored_layout(&app, id);
    assert!(!stored.to_string().contains("\"ss\""), "{stored}");
    assert_eq!(
        stored["children"].as_array().map(Vec::len),
        fixture["layout"]["children"].as_array().map(Vec::len)
    );

    assert_eq!(
        app.ok(
            "update_activity",
            json!({"content": pushed_with_small(id, 5)})
        ),
        json!(true)
    );
    assert_eq!(stored_layout(&app, id), stored);

    // One budget for the whole request, `small` included.
    let fits = 4096 - budget_bytes(&pushed_with_small(id, 0));
    assert_eq!(budget_bytes(&pushed_with_small(id, fits)), 4096);
    assert!(app
        .call(
            "update_activity",
            json!({"content": pushed_with_small(id, fits + 1)})
        )
        .is_err());
    assert_eq!(stored_layout(&app, id), stored);
    assert_eq!(
        app.ok(
            "update_activity",
            json!({"content": pushed_with_small(id, fits)})
        ),
        json!(true)
    );
    assert_eq!(stored_layout(&app, id), stored);
    assert_eq!(app.ok("end_activity", json!({"id": id})), json!(true));
}

/// Given a registered template whose `small` reads `data`,
/// When an activity starts from it with only data,
/// Then the stored layout carries the template's title, not its `small` text.
#[test]
fn templated_small_stays_out_of_the_layout() {
    let app = App::new();
    app.ok(
        "register_activity_template",
        json!({"name": "story-small-tpl", "layout": {
            "title": "T {{data.n}}",
            "small": {"type": "text", "content": "{{data.n}} left"},
        }}),
    );
    let id = "story-small-tpl-1";
    app.ok(
        "start_activity",
        json!({"content": {"id": id, "template": "story-small-tpl", "data": {"n": 3}}}),
    );
    let cfg = stored_layout(&app, id).to_string();
    assert!(cfg.contains("\"content\":\"T 3\""), "{cfg}");
    assert!(!cfg.contains("left"), "{cfg}");
    assert_eq!(app.ok("end_activity", json!({"id": id})), json!(true));
}
