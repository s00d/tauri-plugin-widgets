//! Stories: a desktop quick action (jump-list task, `.desktop` action) launches the app
//! with `--tauri-widgets-action=<id>`; `handle_args` delivers it as a widget action
//! (ADR 0010 D), cold start and warm start.
#![cfg(not(any(target_os = "android", target_os = "ios")))]

use crate::common::island::{Clock, ACTION_TICK};
use crate::common::*;
use tauri_plugin_widgets::surfaces::{handle_args, SHORTCUT_WIDGET_ID};

const POLLER: bool = cfg!(any(target_os = "macos", target_os = "windows"));

fn args(a: &[&str]) -> Vec<String> {
    std::iter::once("app")
        .chain(a.iter().copied())
        .map(String::from)
        .collect()
}

fn actions(app: &App) -> Vec<Value> {
    app.drain_events()
        .into_iter()
        .filter(|e| e.name == "widget-action")
        .map(|e| e.payload)
        .collect()
}

/// Given an app built with a static quick action `compose` (payload `{"to":"me"}`) whose
/// JavaScript does not listen yet,
/// When it starts cold with `--tauri-widgets-action=compose`,
/// Then `handle_args` takes it, no `widget-action` is emitted before the app listens, and
/// the app's first poll returns it once (`widgetId: "shortcut"`, payload as JSON text);
/// When argv names no action, or an id that is not a widget id,
/// Then `handle_args` is `false` and nothing is queued.
#[test]
fn a_cold_start_action_waits_for_the_first_poll() {
    let app = App::clean_with_plugin_config(json!({
        "controls": {"quickActions": [
            {"id": "compose", "title": "Compose", "payload": {"to": "me"}}
        ]}
    }));
    let clock = Clock::install(&app);
    if POLLER {
        clock.wait_park(0, ACTION_TICK);
    }
    app.drain_events();

    assert!(handle_args(
        app.app.handle(),
        &args(&["--tauri-widgets-action=compose"])
    ));
    app.widget().poll_once();
    assert_eq!(actions(&app), Vec::<Value>::new());

    let polled = app.ok("poll_pending_actions", json!({}));
    let got = polled.as_array().unwrap();
    assert_eq!(got.len(), 1, "{polled}");
    assert_eq!(
        (&got[0]["widgetId"], &got[0]["action"], &got[0]["group"]),
        (
            &json!(SHORTCUT_WIDGET_ID),
            &json!("compose"),
            &json!(DEFAULT_GROUP)
        )
    );
    let payload: Value = serde_json::from_str(got[0]["payload"].as_str().unwrap()).unwrap();
    assert_eq!(payload, json!({"to": "me"}));
    assert_eq!(app.ok("poll_pending_actions", json!({})), json!([]));

    assert!(!handle_args(app.app.handle(), &args(&["--other"])));
    assert!(!handle_args(
        app.app.handle(),
        &args(&["--tauri-widgets-action=a b"])
    ));
    assert_eq!(app.ok("poll_pending_actions", json!({})), json!([]));
}

/// Given a running app that listens to taps and set a dynamic quick action `timer`,
/// When a second launch passes `--tauri-widgets-action timer` (single-instance callback),
/// Then `widget-action` arrives at once and exactly once, and nothing is left to poll;
/// When an id no list knows arrives,
/// Then it is still delivered (the app decides), without a payload.
#[test]
fn a_warm_start_action_arrives_at_once() {
    let app = App::clean();
    let clock = Clock::install(&app);
    if POLLER {
        clock.wait_park(0, ACTION_TICK);
    }
    app.ok(
        "set_quick_actions",
        json!({"items": [{"id": "timer", "title": "Timer", "payload": 5}]}),
    );
    assert_eq!(
        app.ok("get_quick_actions", json!({})),
        json!([{"id": "timer", "title": "Timer", "payload": 5}])
    );
    app.widget().mark_listener_ready();
    app.drain_events();

    assert!(handle_args(
        app.app.handle(),
        &args(&["--tauri-widgets-action", "timer"])
    ));
    let got = actions(&app);
    assert_eq!(got.len(), 1, "{got:?}");
    assert_eq!(
        (&got[0]["widgetId"], &got[0]["action"], &got[0]["payload"]),
        (&json!(SHORTCUT_WIDGET_ID), &json!("timer"), &json!("5"))
    );
    app.widget().poll_once();
    assert_eq!(actions(&app), Vec::<Value>::new());
    assert_eq!(app.ok("poll_pending_actions", json!({})), json!([]));

    assert!(handle_args(
        app.app.handle(),
        &args(&["--tauri-widgets-action=gone"])
    ));
    let got = actions(&app);
    assert_eq!(got.len(), 1, "{got:?}");
    assert_eq!(
        (&got[0]["action"], &got[0]["payload"]),
        (&json!("gone"), &Value::Null)
    );
}

/// Given an app whose JavaScript never polls (it only `listen`s) and a cold-start action
/// queued by `handle_args`,
/// When the listener gate's clock (the test clock) reaches just under the 10 s fallback,
/// Then nothing is emitted;
/// When it reaches the fallback,
/// Then the action is emitted once as `widget-action`, and nothing is left to poll.
#[test]
fn the_gate_fallback_delivers_after_ten_seconds() {
    use std::time::Duration;
    let fallback =
        Duration::from_millis(tauri_plugin_widgets::store::ListenerGate::DEFAULT_FALLBACK_MS);
    let app = App::clean();
    let clock = Clock::install(&app);
    if POLLER {
        clock.wait_park(0, ACTION_TICK);
    }
    app.drain_events();
    assert!(handle_args(
        app.app.handle(),
        &args(&["--tauri-widgets-action=late"])
    ));

    // One move of the clock, then the host's sample: the poller's (macOS / Windows) once
    // it parked again, else one `poll_once`.
    let move_to = |d: Duration| {
        let mark = clock.mark();
        clock.advance(d);
        if POLLER {
            clock.wait_park(mark, ACTION_TICK);
        }
        app.widget().poll_once();
    };
    move_to(fallback - ACTION_TICK);
    assert_eq!(actions(&app), Vec::<Value>::new());

    move_to(ACTION_TICK);
    let got = actions(&app);
    assert_eq!(got.len(), 1, "{got:?}");
    assert_eq!(
        (&got[0]["widgetId"], &got[0]["action"]),
        (&json!(SHORTCUT_WIDGET_ID), &json!("late"))
    );
    app.widget().poll_once();
    assert_eq!(actions(&app), Vec::<Value>::new());
}
