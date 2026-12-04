//! Stories: the activity `small` slot as the typed JSX kit builds it
//! (`tests/fixtures/resolve/jsx-env-small.json`, checked against the kit's output in
//! tests/unit/typed.test.tsx) is a template `resolve_activity` accepts and fills.
#![cfg(not(any(target_os = "android", target_os = "ios")))]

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
