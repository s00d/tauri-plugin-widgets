//! Stories: taps queued by a native widget reach the app, on the app's virtual clock (the
//! macOS / Windows tap poll is a `TapPoll` job: it runs only when the test moves time).
#![cfg(not(any(target_os = "android", target_os = "ios")))]

use crate::common::island::{Clock, ACTION_TICK};
use crate::common::*;

/// The host runs a tap poll (macOS: WidgetKit taps; Windows: Widgets Board taps).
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
    clock.advance(ACTION_TICK);
    let taps = events(&app, "widget-action");
    assert_eq!(taps.len(), 1, "{taps:?}");
    assert_eq!(
        (&taps[0]["action"], &taps[0]["payload"]),
        (&json!("close"), &json!("p2"))
    );
    clock.advance(ACTION_TICK);
    assert_eq!(events(&app, "widget-action"), Vec::<Value>::new());
    assert_eq!(app.ok("poll_pending_actions", json!({})), json!([]));
}

/// Given a running app (macOS, Windows) whose JavaScript listens to taps, and a tap the
/// WidgetKit extension / Widgets Board provider queued in the store files itself,
/// When the host's tap poll takes one sample (one `ACTION_TICK`),
/// Then the tap arrives once as `widget-action` and a second sample finds nothing; one
/// `TapPoll` job is pending at a time;
/// When the app exits,
/// Then no job is pending.
#[cfg(any(target_os = "macos", target_os = "windows"))]
#[test]
fn a_native_tap_reaches_the_running_app_and_the_poller_stops_at_exit() {
    let app = App::clean();
    let ext = crate::model_store::Ext::new();
    ext.reset();
    use tauri_plugin_widgets::test_support::{pending, JobKey};
    let tap_polls = |app: &App| {
        pending(app.app.handle())
            .into_iter()
            .filter(|(k, _)| *k == JobKey::TapPoll)
            .count()
    };
    let clock = Clock::install(&app);
    let widget = app.widget();
    assert_eq!(tap_polls(&app), 1);
    widget.mark_listener_ready();
    app.drain_events();

    ext.tap("board");
    clock.advance(ACTION_TICK);
    let taps = events(&app, "widget-action");
    assert_eq!(taps.len(), 1, "{taps:?}");
    assert_eq!(
        (&taps[0]["action"], &taps[0]["payload"]),
        (&json!("tap"), &json!("board"))
    );
    clock.advance(ACTION_TICK);
    assert_eq!(events(&app, "widget-action"), Vec::<Value>::new());
    assert_eq!(tap_polls(&app), 1);

    widget.on_exit();
    assert_eq!(pending(app.app.handle()), vec![]);
}

/// Given an app on the production time (system clock, scheduler thread, not the virtual
/// clock every other story runs on) whose page loaded and called `onWidgetAction` (its
/// first `poll_pending_actions` with no arguments),
/// When the WidgetKit extension / Widgets Board provider queues a tap in the store files,
/// Then the `TapPoll` job on the scheduler thread delivers it as `widget-action`; a second
/// tap too (the job reschedules itself).
#[cfg(any(target_os = "macos", target_os = "windows"))]
#[test]
fn a_native_tap_reaches_a_production_app() {
    let app = App::clean_production();
    let ext = crate::model_store::Ext::new();
    ext.reset();
    // The runtime's `on_page_load(Started)` (MockRuntime fires none), then `onWidgetAction`:
    // listen, then `pollPendingWidgetActions()` → `{group: null, streams: null}`.
    app.widget().page_load_started("main", "tauri://localhost/");
    assert_eq!(
        app.ok(
            "poll_pending_actions",
            json!({"group": null, "streams": null})
        ),
        json!([])
    );
    for payload in ["first", "second"] {
        ext.tap(payload);
        let got = app.wait_event("widget-action", Duration::from_secs(5), |p| {
            p["payload"] == payload
        });
        assert!(got.is_some(), "tap {payload} never reached the app");
    }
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

/// Given a desktop widget window drawn once with a calculator key (`set` builds on
/// `{{state.d}}`, its action reads it too),
/// When the key is tapped twice before any redraw (the window sends the drawn, unfilled
/// fields each time),
/// Then the host fills each tap from the state the previous one left: `d` is "11", and the
/// actions carry the state before each tap ("" then "1").
#[test]
fn taps_before_a_redraw_chain() {
    let app = App::clean();
    // The app listens to taps (`onWidgetAction`'s first poll).
    app.ok("poll_pending_actions", json!({}));
    let tap = json!({
        "widgetId": "calc", "patch": {"d": "{{state.d}}1"},
        "tap": {"action": "key|{{state.d}}", "payload": null},
    });
    app.ok("set_widget_state", tap.clone());
    let state = app.ok("set_widget_state", tap);
    assert_eq!(state["d"], "11");
    let actions: Vec<Value> = events(&app, "widget-action")
        .into_iter()
        .map(|e| e["action"].clone())
        .collect();
    assert_eq!(actions, vec![json!("key|"), json!("key|1")]);
}

/// Given a desktop widget window showing a calculator (`a` = 5, `d` = 2 typed) and no page
/// listening to taps (the main window's page is gone or never subscribed: Linux device pass,
/// Calculator with the main window closed),
/// When "=" (an action reading the state) is tapped,
/// Then no `widget-action` goes out to nobody: the filled action waits in the queue;
/// When a key reading the state ("7", `set` on `{{state.d}}`) is tapped behind it,
/// Then its `set` is not written (the "=" handler has not run): it waits as `$tap`;
/// When the app's page listens again (`onWidgetAction`'s poll),
/// Then it takes "=" filled at the tap, then the `$tap`, in that order.
#[test]
fn window_taps_wait_for_a_listener() {
    let app = App::clean();
    let _clock = Clock::install(&app);
    app.ok(
        "set_widget_state",
        json!({"widgetId": "calc", "patch": {"a": "5", "d": "2"}}),
    );
    app.widget().page_load_started("main", "tauri://localhost/");
    app.drain_events();

    app.ok(
        "set_widget_state",
        json!({"widgetId": "calc", "patch": {},
            "tap": {"action": "calc:=|{{state.a}}|{{state.d}}", "payload": null}}),
    );
    assert_eq!(events(&app, "widget-action"), Vec::<Value>::new());

    let state = app.ok(
        "set_widget_state",
        json!({"widgetId": "calc", "patch": {"d": "{{state.d}}7"},
            "tap": {"action": null, "payload": null}}),
    );
    assert_eq!(state["d"], "2", "{state}");

    let polled = app.ok("poll_pending_actions", json!({}));
    let taken: Vec<&Value> = polled
        .as_array()
        .unwrap()
        .iter()
        .map(|e| &e["action"])
        .collect();
    assert_eq!(taken, vec!["calc:=|5|2", "$tap"], "{polled}");
    let tap: Value = serde_json::from_str(polled[1]["payload"].as_str().unwrap()).unwrap();
    assert_eq!(tap["set"], json!({"d": "{{state.d}}7"}));
    assert_eq!(app.ok("poll_pending_actions", json!({})), json!([]));
}

/// Given a widget whose taps queued behind an action the app had not taken
/// (`tests/fixtures/tap-queue/queue-behind-action.json`: two `$tap` envelopes), and the
/// state the action's handler left,
/// When the app applies each `$tap` in order (`apply_widget_tap`, as `onWidgetAction` does),
/// Then each is filled from the state then, its `set` is written, and its filled action is
/// returned, not sent as `widget-action`.
#[test]
fn queued_taps_apply_from_the_state_then() {
    let path = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("tests/fixtures/tap-queue/queue-behind-action.json");
    let fx: Value = serde_json::from_str(&std::fs::read_to_string(path).unwrap()).unwrap();
    let app = App::clean();
    let wid = fx["widgetId"].as_str().unwrap();
    let mut start = fx["stateAfterTaps"].clone();
    for (k, v) in fx["handled"].as_object().unwrap() {
        start[k] = v.clone();
    }
    app.ok("set_widget_state", json!({"widgetId": wid, "patch": start}));
    app.drain_events();
    let queued = fx["queueAfterTaps"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|e| e["action"] == "$tap");
    let applied: Vec<Value> = queued
        .map(|e| {
            let r = app.ok(
                "apply_widget_tap",
                json!({"widgetId": wid, "tap": e["payload"]}),
            );
            json!({"state": r["state"], "action": r["action"]})
        })
        .collect();
    assert_eq!(Value::Array(applied), fx["applied"]);
    assert_eq!(events(&app, "widget-action"), Vec::<Value>::new());
}
