//! Stories: a template activity resolves at render time with `env` (ADR 0012, contract 2).
//! The desktop keeps the request and its template unresolved: the window renderer resolves
//! the stored config with the stored `data:` and its `env`, the island page resolves the
//! request with the template it gets in the view (`widget-src/activity.ts`), so a template
//! reading `env.isStale` changes when `staleAt` passes, with no `updateActivity`.
#![cfg(not(any(target_os = "android", target_os = "ios")))]
// Linux pins the island window through `WebviewWindow::gtk_window`, which MockRuntime does
// not implement (`unimplemented!()`).
#![cfg(not(target_os = "linux"))]

use std::time::Duration;

use crate::common::island::Clock;
use crate::common::*;
use tauri_plugin_widgets::clock::Clock as _;
use tauri_plugin_widgets::models::{resolve_activity_with, ActivityContent};
use tauri_plugin_widgets::resolve::{resolve, ResolveContext};

fn template() -> Value {
    json!({
        "strings": { "en": { "late": "Late" } },
        "title": "{{data.eta}} min",
        "layout": {
            "type": "vstack",
            "children": [
                { "type": "text", "content": "{{data.eta}} min" },
                { "type": "text", "content": "{{t.late}}", "when": { "path": "env.isStale", "eq": true } }
            ]
        }
    })
}

/// Texts of a resolved `medium` layout.
fn texts(resolved: &Value) -> Vec<String> {
    resolved["medium"]["children"]
        .as_array()
        .unwrap()
        .iter()
        .map(|c| c["content"].as_str().unwrap().to_string())
        .collect()
}

/// Given a registered template reading `data` and `env.isStale`, and an activity started
/// from it with `staleAt` 1 s ahead,
/// When the window renderer draws the stored config before and after `staleAt` (the clock
/// advanced, no `updateActivity`),
/// Then the stored config is the template layout unresolved (with its `strings`), the
/// request's `data` is stored for it, and the drawn texts change from `4 min` to
/// `4 min`, `Late`; the island view carries the request as sent and the stored template.
#[test]
fn template_activity_resolves_with_env_at_render_time() {
    let app = App::clean();
    let clock = Clock::install(&app);
    app.ok(
        "register_activity_template",
        json!({ "name": "trip", "layout": template() }),
    );
    let stale_at = app.clock.now_ms() + 1000;
    let request =
        json!({ "id": "tpl-env", "template": "trip", "data": { "eta": 4 }, "staleAt": stale_at });
    app.ok("start_activity", json!({ "content": request }));

    let cfg = app.ok(
        "get_widget_config",
        json!({ "widgetId": "activity.tpl-env" }),
    );
    assert!(
        cfg.to_string().contains("{{t.late}}"),
        "stored unresolved: {cfg}"
    );
    let data: Value = serde_json::from_str(
        app.ok("get_items", json!({ "key": "data:activity.tpl-env" }))
            .as_str()
            .unwrap(),
    )
    .unwrap();
    assert_eq!(data, json!({ "eta": 4 }));
    let stale: u64 = app
        .ok("get_items", json!({ "key": "stale:activity.tpl-env" }))
        .as_str()
        .unwrap()
        .parse()
        .unwrap();

    // The window renderer: `env.isStale` from `stale:`, data from `data:`.
    let draw = || {
        let now = app.clock.now_ms();
        let env = json!({ "isStale": now >= stale });
        let ctx = ResolveContext {
            now_ms: now,
            locale: "en",
            data: Some(&data),
            env: Some(&env),
            ..Default::default()
        };
        texts(&resolve(&cfg, &ctx))
    };
    assert_eq!(draw(), ["4 min"]);
    clock.advance(Duration::from_millis(1000));
    assert_eq!(draw(), ["4 min", "Late"]);

    // The island page gets what it needs to resolve the same way.
    let view = app.ok("activity_island", json!({}));
    let shown = &view["activities"][0];
    assert_eq!(shown["request"]["template"], json!("trip"));
    assert_eq!(shown["request"]["data"], json!({ "eta": 4 }));
    assert_eq!(shown["template"], template());

    app.ok("end_activity", json!({ "id": "tpl-env" }));
}

/// Given the shared activity-template fixtures (`tests/fixtures/activity-template/`, also
/// run by `tests/unit/corpus_activity_template.test.ts` against the island page's port),
/// when each request resolves with its template and context (`env`, time, locale),
/// then the content and its default layout are the expected ones in Rust too.
#[test]
fn activity_template_fixtures_match() {
    let dir =
        std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/activity-template");
    let mut ran = 0;
    for entry in std::fs::read_dir(&dir).unwrap() {
        let path = entry.unwrap().path();
        let case: Value = serde_json::from_str(&std::fs::read_to_string(&path).unwrap()).unwrap();
        let request: ActivityContent = serde_json::from_value(case["request"].clone()).unwrap();
        let template = case["template"].to_string();
        let env = case["ctx"]["env"].clone();
        let ctx = ResolveContext {
            now_ms: case["ctx"]["nowMs"].as_u64().unwrap(),
            locale: case["ctx"]["locale"].as_str().unwrap(),
            env: Some(&env),
            ..Default::default()
        };
        let got = resolve_activity_with(request, |_| Some(template.clone()), &ctx).unwrap();
        let name = path.display();
        assert_eq!(json!(got), case["expected"]["content"], "{name}");
        assert_eq!(
            json!(got.effective_layout()),
            case["expected"]["layout"],
            "{name}"
        );
        ran += 1;
    }
    assert!(ran >= 4, "fixtures ran: {ran}");
}

/// Given a running activity,
/// When `endActivity` sends final content that names a template nobody registered,
/// Then the call fails and nothing ends: the activity still runs, as `start` / `update`
/// with that content fail before any state change.
#[test]
fn an_end_whose_final_content_names_a_missing_template_fails() {
    let app = App::clean();
    app.ok(
        "start_activity",
        json!({ "content": { "id": "ride", "title": "Ride" } }),
    );
    let fin = json!({ "id": "ride", "template": "nope" });
    assert!(app
        .call("end_activity", json!({ "id": "ride", "content": fin }))
        .is_err());
    assert_eq!(app.ok("list_activities", json!({})), json!(["ride"]));
}
