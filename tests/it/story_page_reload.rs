//! Stories: a page reload closes that page's listener gate (ADR 0012 core 8).
#![cfg(not(any(target_os = "android", target_os = "ios")))]

use crate::common::island::Clock;
use crate::common::*;

fn queue(app: &App, action: &str) {
    let env = json!([{"action": action, "ts": 1, "widgetId": "tapper", "group": DEFAULT_GROUP}]);
    app.ok(
        "set_items",
        json!({"key": "pending_actions", "value": env.to_string()}),
    );
}

fn taps(app: &App) -> Vec<String> {
    app.drain_events()
        .into_iter()
        .filter(|e| e.name == "widget-action")
        .map(|e| e.payload["action"].as_str().unwrap_or_default().to_string())
        .collect()
}

/// The plugin's `on_page_load` hook for a `Started` load of the app's `main` page (a
/// MockRuntime webview loads no page, so the test calls what the hook calls).
fn reload(app: &App) {
    app.widget().page_load_started("main", "tauri://localhost/");
}

/// Given an app whose page listens to taps (its first poll opened the action stream),
/// When the page reloads and a widget queues a tap,
/// Then no `widget-action` goes out (the old page's listener is gone) until the new page
/// polls, which takes the tap;
/// When the page reloads again and never polls (it only `listen`s),
/// Then a queued tap goes out once, the fallback after the reload, not before.
#[test]
fn a_reload_holds_taps_until_the_new_page_listens() {
    let app = App::clean();
    let clock = Clock::install(&app);
    assert_eq!(app.ok("poll_pending_actions", json!({})), json!([]));
    app.drain_events();

    reload(&app);
    queue(&app, "first");
    app.widget().poll_once();
    assert_eq!(
        taps(&app),
        Vec::<String>::new(),
        "the reloaded page does not listen yet"
    );
    let polled = app.ok("poll_pending_actions", json!({}));
    assert_eq!(polled.as_array().map(Vec::len), Some(1), "{polled}");

    reload(&app);
    queue(&app, "second");
    clock.advance(Duration::from_millis(9_999));
    app.widget().poll_once();
    assert_eq!(taps(&app), Vec::<String>::new(), "before the fallback");
    clock.advance(Duration::from_millis(1));
    app.widget().poll_once();
    assert_eq!(taps(&app), vec!["second".to_string()]);
}
