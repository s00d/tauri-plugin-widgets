//! Stories: a desktop widget window opened by the built-in renderer, reused, then closed.
#![cfg(not(any(target_os = "android", target_os = "ios")))]

use crate::common::island::Clock;
use crate::common::source::SourceServer;
use crate::common::*;
use tauri::Manager;
use tauri_plugin_widgets::test_support::{pending, run_due, JobKey};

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

const OTHER_GROUP: &str = "group.com.example.other";

/// Placements of `group` from `getActiveWidgets`.
fn placements(app: &App, group: &str) -> Vec<Value> {
    let list = app.ok("get_active_widgets", json!({"group": group}));
    list.as_array()
        .unwrap()
        .iter()
        .map(|a| a["placement"].clone())
        .collect()
}

/// `(group, kind, placement)` of the lifecycle events so far.
fn lifecycle(app: &App) -> Vec<(String, String, String)> {
    app.drain_events()
        .into_iter()
        .filter(|e| e.name == "widget-lifecycle")
        .map(|e| {
            let p = &e.payload;
            let text = |k: &str| p[k].as_str().unwrap().to_string();
            (text("group"), text("kind"), text("placement"))
        })
        .collect()
}

/// Given a lifecycle listener on the default group A,
/// When the app opens window `ga` in group A and (Rust API: an Apple app's commands accept
/// one group) `gb` in group B,
/// Then `getActiveWidgets(A)` lists only `ga` and B's list only `gb`, and A's listener hears
/// only of `ga`.
#[test]
fn windows_are_listed_in_their_own_group() {
    let app = App::clean();
    app.ok("sync_widget_lifecycle", json!({"listener": "add"}));
    app.ok(
        "create_widget_window",
        json!({"config": {"label": "ga", "width": 160, "height": 160, "widgetId": "clock"}}),
    );
    let gb = serde_json::from_value(json!({"label": "gb", "width": 160, "height": 160,
                                           "widgetId": "clock", "group": OTHER_GROUP}))
    .unwrap();
    assert!(app.widget().create_widget_window(gb).unwrap());

    assert_eq!(placements(&app, DEFAULT_GROUP), [json!("ga")]);
    let in_b: Vec<_> = app
        .widget()
        .get_active_widgets(OTHER_GROUP)
        .unwrap()
        .into_iter()
        .map(|a| a.placement)
        .collect();
    assert_eq!(in_b, [Some("gb".to_string())]);
    assert_eq!(
        lifecycle(&app),
        [(DEFAULT_GROUP.into(), "added".into(), "ga".into())]
    );
}

/// Given a widget with a `source` whose header names a secret that is not set,
/// When the app opens its window under a label the runtime refuses,
/// Then the call fails, nothing is listed and no source work starts: no `sourceError`
/// push, and after the refresh interval the API got no request and no `Fetch` job is pending.
#[test]
fn a_window_that_fails_to_build_never_fetches() {
    let app = App::clean_with_plugin_config(json!({"secretHosts": ["127.0.0.1"]}));
    let clock = Clock::install(&app);
    let api = SourceServer::start();
    app.ok(
        "set_widget_config",
        json!({"widgetId": "fails", "config": {
            "source": {"url": api.url("/fails"), "refreshMinutes": 15,
                       "headers": {"Authorization": "Bearer {{secret.api_token}}"}},
            "small": {"type": "text", "content": "{{data.temp}}"}
        }}),
    );
    app.drain_events();

    let e = app
        .call(
            "create_widget_window",
            json!({"config": {"label": "bad label!", "width": 160, "height": 160,
                              "widgetId": "fails", "instance": "w1"}}),
        )
        .unwrap_err();
    assert!(e.to_string().contains("bad label!"), "{e}");
    assert_eq!(placements(&app, DEFAULT_GROUP), Vec::<Value>::new());
    let pushes: Vec<_> = app
        .drain_events()
        .into_iter()
        .filter(|e| e.name == "widget-data-push")
        .collect();
    assert!(
        pushes.is_empty(),
        "source work for a window that does not exist: {pushes:?}"
    );

    clock.advance(Duration::from_secs(15 * 60));
    assert!(api.pending().is_empty(), "{:?}", api.pending());
    let jobs = tauri_plugin_widgets::test_support::pending(app.app.handle());
    assert!(
        !jobs.iter().any(|(k, _)| matches!(k, JobKey::Fetch(..))),
        "{jobs:?}"
    );
}

thread_local! {
    /// Panics on this thread since the hook was installed.
    static PANICS: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
}

/// Count every panic on the thread it happens on (then report it as before).
fn count_panics() {
    static HOOK: std::sync::Once = std::sync::Once::new();
    HOOK.call_once(|| {
        let report = std::panic::take_hook();
        std::panic::set_hook(Box::new(move |info| {
            PANICS.with(|n| n.set(n.get() + 1));
            report(info);
        }));
    });
}

/// Given the test runtime, whose monitor queries are unimplemented,
/// When the app opens a widget window with a placement (from this thread),
/// Then the window opens and nothing panicked on the way (no caught panic either).
#[test]
fn opening_a_window_on_the_test_runtime_does_not_panic() {
    count_panics();
    let app = App::clean();
    let before = PANICS.with(|n| n.get());
    let opened = app.widget().create_widget_window(
        serde_json::from_value(json!({
            "label": "quiet", "width": 160, "height": 160, "widgetId": "clock",
            "placement": {"anchor": "top-right", "offsetX": 10, "offsetY": 10}
        }))
        .unwrap(),
    );
    assert!(opened.unwrap());
    assert_eq!(
        PANICS.with(|n| n.get()) - before,
        0,
        "panics while opening a window"
    );
}

/// Given an app with `restoreWindowsOnStart: true` and a widget window open,
/// When the app quits with the window open and starts again,
/// Then the restore is a scheduler job (not run inside plugin setup, where building a
/// window deadlocks on tauri's plugin lock), and once it runs the window is open again
/// under its label. (It used to be queued with `run_on_main_thread` from `desktop::init`,
/// which on the main thread runs at once, before the state was managed: nothing reopened.)
#[test]
fn windows_open_at_quit_reopen_on_start() {
    let app = App::clean_with_plugin_config(json!({"restoreWindowsOnStart": true}));
    let opened = app.widget().create_widget_window(
        serde_json::from_value(json!({
            "label": "kept", "width": 160, "height": 160, "widgetId": "clock",
            "group": DEFAULT_GROUP
        }))
        .unwrap(),
    );
    assert!(opened.unwrap());

    let app = app.restart();
    assert!(
        app.app.get_webview_window("kept").is_none(),
        "opened inside setup"
    );
    assert!(pending(app.app.handle())
        .iter()
        .any(|(k, _)| *k == JobKey::RestoreWindows));
    run_due(app.app.handle());
    assert!(
        app.app.get_webview_window("kept").is_some(),
        "window not reopened on start"
    );
}
