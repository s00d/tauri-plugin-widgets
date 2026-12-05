//! Stories: taps queued by a native widget reach the app, on the virtual clock of
//! `common::island` (the macOS / Windows tap poller only polls when the test moves time).
#![cfg(not(any(target_os = "android", target_os = "ios")))]

use crate::common::island::{Clock, ACTION_TICK};
use crate::common::*;

/// The host runs a tap poller (macOS: WidgetKit taps; Windows: Widgets Board taps).
const POLLER: bool = cfg!(any(target_os = "macos", target_os = "windows"));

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
/// When the app polls (it listens to taps, not yet to state),
/// Then the poll returns the tap and the `set` tap stays queued: no
/// `widget-state-changed` before the app listens to it;
/// When the app opens the state stream and the host polls once,
/// Then the `set` tap arrives once as `widget-state-changed`, and nothing is left.
/// With a poller (macOS, Windows), then: When the widget queues another tap and the
/// host's tap poller takes one sample,
/// Then it arrives once as `widget-action`, a further sample and the app's poll find
/// nothing.
#[test]
fn queued_taps_reach_the_app_once() {
    let app = App::new();
    let clock = Clock::install(&app);
    if POLLER {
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
    assert!(
        !all.iter()
            .any(|e| e.name == "widget-state-changed" || e.name == "widget-action"),
        "{all:?}"
    );

    app.widget()
        .mark_stream_ready(tauri_plugin_widgets::store::Stream::State);
    app.widget().poll_once();
    let all = app.drain_events();
    let state: Vec<&Value> = all
        .iter()
        .filter(|e| e.name == "widget-state-changed")
        .map(|e| &e.payload)
        .collect();
    assert_eq!(state.len(), 1, "{all:?}");
    assert_eq!(
        (
            &state[0]["widgetId"],
            &state[0]["instance"],
            &state[0]["state"]
        ),
        (&json!("tapper"), &json!("i1"), &json!({"on": true}))
    );
    assert!(!all.iter().any(|e| e.name == "widget-action"), "{all:?}");
    assert_eq!(app.ok("poll_pending_actions", json!({})), json!([]));

    if !POLLER {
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

/// Given a running app (macOS, Windows) whose JavaScript listens to taps, and a tap the
/// WidgetKit extension / Widgets Board provider queued in the store files itself,
/// When the host's tap poller takes one sample,
/// Then the tap arrives once as `widget-action` and a second sample finds nothing;
/// When the app exits,
/// Then the poller has stopped.
#[cfg(any(target_os = "macos", target_os = "windows"))]
#[test]
fn a_native_tap_reaches_the_running_app_and_the_poller_stops_at_exit() {
    let app = App::clean();
    let ext = crate::model_store::Ext::new();
    ext.reset();
    let clock = Clock::install(&app);
    clock.wait_park(0, ACTION_TICK);
    let widget = app.widget();
    assert!(widget.poller_running());
    widget.mark_listener_ready();
    app.drain_events();

    ext.tap("board");
    widget.poll_once();
    let taps = events(&app, "widget-action");
    assert_eq!(taps.len(), 1, "{taps:?}");
    assert_eq!(
        (&taps[0]["action"], &taps[0]["payload"]),
        (&json!("tap"), &json!("board"))
    );
    widget.poll_once();
    assert_eq!(events(&app, "widget-action"), Vec::<Value>::new());

    widget.on_exit();
    assert!(!widget.poller_running());
}

/// Given a running app,
/// When JavaScript reports a tap with a group that is not a valid group id,
/// Then `widget_action` fails with `Invalid` and no `widget-action` goes out; with no group
/// it is the app's group.
#[test]
fn a_tap_with_a_bad_group_is_rejected() {
    let app = App::clean();
    app.drain_events();
    let e = app
        .call(
            "widget_action",
            json!({"action": "open", "widgetId": "w", "group": "bad group!"}),
        )
        .unwrap_err();
    assert_eq!(err_kind(&e), "Invalid", "{e}");
    assert_eq!(events(&app, "widget-action"), Vec::<Value>::new());

    app.ok("widget_action", json!({"action": "open", "widgetId": "w"}));
    let taps = events(&app, "widget-action");
    assert_eq!(taps.len(), 1, "{taps:?}");
    assert_eq!(taps[0]["group"], DEFAULT_GROUP);
}

/// Given a manifest toggle `lights` with `state: {on: false, level: 3}` (its state widget is
/// `control.lights`) and a button sharing widget `garage`'s state,
/// When the app reads and patches `control.lights` before any tap,
/// Then the control's `state` defaults are part of the merged state, as a control draws it,
/// and `$inc` starts from the default; a widget's own config `state` still wins for `stateOf`
/// (ADR 0010 C1: the control's defaults, then the stored state).
#[test]
fn a_controls_state_starts_from_its_defaults() {
    let app = App::clean_with_plugin_config(json!({"controls": {"controls": [
        {"id": "lights", "kind": "toggle", "displayName": "Lights", "title": "L", "systemName": "s",
         "bind": {"isOn": "state.on"}, "state": {"on": false, "level": 3}},
        {"id": "door", "kind": "button", "displayName": "Door", "title": "D", "systemName": "s",
         "stateOf": "garage", "state": {"open": false}},
    ]}}));
    assert_eq!(
        app.ok("get_widget_state", json!({"widgetId": "control.lights"})),
        json!({"on": false, "level": 3})
    );
    assert_eq!(
        app.ok(
            "set_widget_state",
            json!({"widgetId": "control.lights", "patch": {"level": "$inc"}})
        ),
        json!({"on": false, "level": 4})
    );
    assert_eq!(
        app.ok("get_widget_state", json!({"widgetId": "garage"})),
        json!({"open": false})
    );
    app.ok(
        "set_widget_config",
        json!({"widgetId": "garage", "config": {"version": 1, "state": {"open": true},
            "small": {"type": "text", "content": "g"}}}),
    );
    assert_eq!(
        app.ok("get_widget_state", json!({"widgetId": "garage"})),
        json!({"open": true})
    );
    assert_eq!(
        app.ok("get_widget_state", json!({"widgetId": "other"})),
        json!({})
    );
}
