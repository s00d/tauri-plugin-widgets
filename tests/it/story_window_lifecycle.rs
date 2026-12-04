//! Stories: a desktop widget window opened by the built-in renderer, reused, then closed.
#![cfg(not(any(target_os = "android", target_os = "ios")))]

use crate::common::*;
use tauri::Manager;

/// `(widgetId, instance)` of the open placements of widget `w`.
fn active(app: &App, w: &str) -> Vec<(String, Value)> {
    app.ok("get_active_widgets", json!({}))
        .as_array()
        .unwrap()
        .iter()
        .filter(|a| a["widgetId"] == w)
        .map(|a| (w.to_string(), a["instance"].clone()))
        .collect()
}

/// Given a widget with a config,
/// When the app opens its window twice under one label (the second time for another
/// placement), then closes it twice,
/// Then both opens succeed and the second reuses the window (one placement listed, the
/// newer one), the first close returns `true` and drops it from the active widgets at once;
/// a label never opened closes with `false`. The second close of the same label is still
/// `true`: closing is a request and the label stays known until the event loop reports the
/// window destroyed, which MockRuntime never does (a real app returns `false` after that).
/// Opening the label again lists the placement again.
#[test]
fn window_is_reused_then_closed() {
    let app = App::new();
    let w = "story-win";
    app.ok(
        "set_widget_config",
        json!({"widgetId": w, "skipReload": true,
               "config": {"version": 1, "small": {"type": "text", "content": "hi"}}}),
    );
    let open = |instance: Value| {
        app.call(
            "create_widget_window",
            json!({"config": {"label": "story-win-1", "width": 160, "height": 160,
                              "widgetId": w, "instance": instance}}),
        )
    };

    assert_eq!(open(Value::Null), Ok(json!(true)));
    // Without an instance the label is the placement id.
    assert_eq!(active(&app, w), [(w.into(), json!("story-win-1"))]);
    assert!(app.window.get_webview_window("story-win-1").is_some());

    assert_eq!(open(json!("p1")), Ok(json!(true)));
    assert_eq!(active(&app, w), [(w.into(), json!("p1"))]);

    // A bad placement id is rejected before any window work; the open one stays.
    assert!(open(json!("a b")).is_err());
    assert_eq!(active(&app, w), [(w.into(), json!("p1"))]);

    let close = || app.call("close_widget_window", json!({"label": "story-win-1"}));
    assert_eq!(close(), Ok(json!(true)));
    assert_eq!(active(&app, w), []);
    assert_eq!(close(), Ok(json!(true)));
    assert_eq!(active(&app, w), []);
    assert_eq!(
        app.call("close_widget_window", json!({"label": "story-win-never"})),
        Ok(json!(false))
    );

    assert_eq!(open(Value::Null), Ok(json!(true)));
    assert_eq!(active(&app, w), [(w.into(), json!("story-win-1"))]);
    assert_eq!(close(), Ok(json!(true)));
    assert_eq!(active(&app, w), []);
}
