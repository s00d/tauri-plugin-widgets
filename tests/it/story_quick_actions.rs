//! Stories: a desktop quick action (jump-list task, `.desktop` action) launches the app
//! with `--tauri-widgets-action=<id>`; `handle_args` delivers it as a widget action
//! (ADR 0010 D), cold start and warm start. The surface that shows the list (jump list,
//! Dock menu) is a fake shell; the tray-menu helper routes clicks the same way.
#![cfg(not(any(target_os = "android", target_os = "ios")))]

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};

use crate::common::island::{Clock, ACTION_TICK};
use crate::common::*;
use tauri_plugin_widgets::quick_actions;
use tauri_plugin_widgets::surfaces::{
    handle_args, install_quick_action_shell, QuickActionShell, ShownQuickAction,
    SHORTCUT_WIDGET_ID,
};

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

/// A shell that records what it was asked to show, or fails when told to.
#[derive(Clone, Default)]
struct FakeShell {
    shown: Arc<Mutex<Vec<Vec<ShownQuickAction>>>>,
    fail: Arc<AtomicBool>,
}

impl QuickActionShell for FakeShell {
    fn show(&mut self, items: &[ShownQuickAction]) -> tauri_plugin_widgets::Result<()> {
        if self.fail.load(Ordering::SeqCst) {
            return Err(tauri_plugin_widgets::Error::new("shell refused"));
        }
        self.shown.lock().unwrap().push(items.to_vec());
        Ok(())
    }
}

type Shown = Vec<(String, String, String)>;

impl FakeShell {
    /// `(id, title, arguments)` of every `show` since the last call.
    fn take(&self) -> Vec<Shown> {
        std::mem::take(&mut *self.shown.lock().unwrap())
            .into_iter()
            .map(|l| l.into_iter().map(|s| (s.id, s.title, s.arguments)).collect())
            .collect()
    }
}

fn shown(items: &[(&str, &str)]) -> Shown {
    items
        .iter()
        .map(|(id, title)| {
            (
                id.to_string(),
                title.to_string(),
                format!("--tauri-widgets-action={id}"),
            )
        })
        .collect()
}

/// Given an app built with static quick actions `compose` and `scan`,
/// When the desktop surface (jump list / Dock menu) is installed, as `setup` does,
/// Then it shows both at once, each launching the app with `--tauri-widgets-action=<id>`;
/// When the app sets dynamic items `timer` and `scan` (a new title),
/// Then the surface shows `compose`, then `timer` and the new `scan`, and
/// `getQuickActions` returns the dynamic list;
/// When the surface fails,
/// Then `setQuickActions` fails and the stored list is unchanged;
/// When the list is invalid,
/// Then it is `Invalid` and never reaches the surface.
#[test]
fn the_shell_shows_static_then_dynamic_items() {
    let app = App::clean_with_plugin_config(json!({
        "controls": {"quickActions": [
            {"id": "compose", "title": "Compose"},
            {"id": "scan", "title": "Scan"}
        ]}
    }));
    let shell = FakeShell::default();
    install_quick_action_shell(app.app.handle(), Box::new(shell.clone())).unwrap();
    assert_eq!(
        shell.take(),
        vec![shown(&[("compose", "Compose"), ("scan", "Scan")])]
    );

    let dynamic = json!([{"id": "timer", "title": "Timer"}, {"id": "scan", "title": "Scan QR"}]);
    app.ok("set_quick_actions", json!({ "items": dynamic }));
    assert_eq!(
        shell.take(),
        vec![shown(&[
            ("compose", "Compose"),
            ("timer", "Timer"),
            ("scan", "Scan QR")
        ])]
    );
    assert_eq!(app.ok("get_quick_actions", json!({})), dynamic);

    shell.fail.store(true, Ordering::SeqCst);
    let e = app
        .call(
            "set_quick_actions",
            json!({"items": [{"id": "x", "title": "X"}]}),
        )
        .unwrap_err();
    assert_eq!(err_kind(&e), "Error", "{e}");
    assert_eq!(app.ok("get_quick_actions", json!({})), dynamic);
    shell.fail.store(false, Ordering::SeqCst);

    let e = app
        .call(
            "set_quick_actions",
            json!({"items": [{"id": "x", "title": ""}]}),
        )
        .unwrap_err();
    assert_eq!(err_kind(&e), "Invalid", "{e}");
    assert_eq!(shell.take(), Vec::<Shown>::new());
    assert_eq!(app.ok("get_quick_actions", json!({})), dynamic);
}

/// Given an app with a static `compose` and a dynamic `timer` that listens to taps,
/// When it builds the tray menu with the plugin's helper,
/// Then the entries are `compose`, `timer` under the plugin's menu-id prefix;
/// When the tray reports a click on `timer`,
/// Then `handle_menu_event` is `true` and one `widget-action` (`shortcut`, `timer`) arrives;
/// When the tray reports one of the app's own menu ids, or a bare quick-action id,
/// Then it is `false` and nothing arrives.
#[test]
fn the_tray_menu_routes_clicks() {
    let app = App::clean_with_plugin_config(json!({
        "controls": {"quickActions": [{"id": "compose", "title": "Compose"}]}
    }));
    let clock = Clock::install(&app);
    if POLLER {
        clock.wait_park(0, ACTION_TICK);
    }
    app.ok(
        "set_quick_actions",
        json!({"items": [{"id": "timer", "title": "Timer"}]}),
    );
    app.widget().mark_listener_ready();
    app.drain_events();

    let entries = quick_actions::menu_entries(app.app.handle());
    let prefix = quick_actions::MENU_ID_PREFIX;
    assert_eq!(
        entries,
        vec![
            (format!("{prefix}compose"), "Compose".to_string()),
            (format!("{prefix}timer"), "Timer".to_string()),
        ]
    );

    assert!(quick_actions::handle_menu_event(
        app.app.handle(),
        &entries[1].0
    ));
    let got = actions(&app);
    assert_eq!(got.len(), 1, "{got:?}");
    assert_eq!(
        (&got[0]["widgetId"], &got[0]["action"]),
        (&json!(SHORTCUT_WIDGET_ID), &json!("timer"))
    );

    assert!(!quick_actions::handle_menu_event(app.app.handle(), "quit"));
    assert!(!quick_actions::handle_menu_event(app.app.handle(), "timer"));
    app.widget().poll_once();
    assert_eq!(actions(&app), Vec::<Value>::new());
}
