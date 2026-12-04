//! Stories: taps queued by a native widget reach the app, on the virtual clock of
//! `common::island` (the macOS tap poller only polls when the test moves time).
#![cfg(not(any(target_os = "android", target_os = "ios")))]

use crate::common::island::{Clock, ACTION_TICK};
use crate::common::*;

fn envelope(action: &str, payload: Option<&str>) -> Value {
    json!({"action": action, "payload": payload, "ts": 1, "widgetId": "tapper", "group": DEFAULT_GROUP})
}

fn queue(app: &App, taps: Value) {
    app.ok(
        "set_items",
        json!({"key": "pending_actions", "value": taps.to_string()}),
    );
}

fn events(app: &App, name: &str) -> Vec<Value> {
    app.drain_events()
        .into_iter()
        .filter(|e| e.name == name)
        .map(|e| e.payload)
        .collect()
}

/// Given a widget queued a tap and a `set` tap (`$state`) in the shared store,
/// When the app polls,
/// Then the poll returns the tap, the `set` tap arrives as `widget-state-changed` only,
/// and a second poll is empty.
/// macOS, then: Given the app listens (the first poll opened the gate),
/// When the widget queues another tap and the host's tap poller takes one sample,
/// Then it arrives once as `widget-action`, a further sample and the app's poll find
/// nothing.
#[test]
fn queued_taps_reach_the_app_once() {
    let app = App::new();
    let clock = Clock::install(&app);
    if cfg!(target_os = "macos") {
        // The tap poller started with the app on real time; from its next wait on it runs
        // on the clock (and the gate is shut until the app polls, so it took nothing).
        clock.wait_park(0, ACTION_TICK);
    }
    queue(
        &app,
        json!([
            envelope("open", Some("p1")),
            envelope(
                "$state",
                Some(r#"{"widgetId":"tapper","instance":"i1","state":{"on":true}}"#)
            ),
        ]),
    );
    app.drain_events();

    let polled = app.ok("poll_pending_actions", json!({}));
    let taps = polled.as_array().unwrap();
    assert_eq!(taps.len(), 1, "{polled}");
    assert_eq!(
        (&taps[0]["action"], &taps[0]["payload"]),
        (&json!("open"), &json!("p1"))
    );
    let all = app.drain_events();
    let state: Vec<&Value> = all
        .iter()
        .filter(|e| e.name == "widget-state-changed")
        .map(|e| &e.payload)
        .collect();
    assert_eq!(state.len(), 1, "{all:?}");
    assert_eq!(
        (&state[0]["widgetId"], &state[0]["instance"], &state[0]["state"]),
        (&json!("tapper"), &json!("i1"), &json!({"on": true}))
    );
    assert!(!all.iter().any(|e| e.name == "widget-action"), "{all:?}");
    assert_eq!(app.ok("poll_pending_actions", json!({})), json!([]));

    if !cfg!(target_os = "macos") {
        return;
    }
    queue(&app, json!([envelope("close", Some("p2"))]));
    app.drain_events();
    clock.step(ACTION_TICK);
    let taps = events(&app, "widget-action");
    assert_eq!(taps.len(), 1, "{taps:?}");
    assert_eq!(
        (&taps[0]["action"], &taps[0]["payload"]),
        (&json!("close"), &json!("p2"))
    );
    clock.step(ACTION_TICK);
    assert_eq!(events(&app, "widget-action"), Vec::<Value>::new());
    assert_eq!(app.ok("poll_pending_actions", json!({})), json!([]));
}
