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
    handle_args, QuickActionShell, ShownQuickAction, SHORTCUT_WIDGET_ID,
};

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

/// Given a running app that listens to taps,
/// When a macOS `open` control opens `demo://control/app.open` and the app hands the deep
/// link to `handle_args` (deep-link `on_open_url`, or argv on Windows / Linux),
/// Then JavaScript gets the same `widget-action` as on iOS, `{ action: "$open", widgetId:
/// "control.app.open" }`, exactly once;
/// When another deep link of the app (`demo://other/x`) or a malformed control link arrives,
/// Then nothing is delivered (the app's own deep-link handler owns those).
#[test]
fn an_open_control_deep_link_becomes_the_ios_open_action() {
    let app = App::clean();
    app.widget().mark_listener_ready();
    app.drain_events();

    assert!(handle_args(
        app.app.handle(),
        &args(&["/Applications/Demo.app", "demo://control/app.open"])
    ));
    let got = actions(&app);
    assert_eq!(got.len(), 1, "{got:?}");
    assert_eq!(
        (&got[0]["widgetId"], &got[0]["action"], &got[0]["payload"]),
        (&json!("control.app.open"), &json!("$open"), &Value::Null)
    );
    app.widget().poll_once();
    assert_eq!(actions(&app), Vec::<Value>::new());

    for other in [
        "demo://other/x",
        "demo://control/",
        "demo://control/a/b",
        "demo://control/%2E%2E",
    ] {
        assert!(!handle_args(app.app.handle(), &args(&[other])), "{other}");
    }
    assert_eq!(actions(&app), Vec::<Value>::new());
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
    app.drain_events();
    assert!(handle_args(
        app.app.handle(),
        &args(&["--tauri-widgets-action=late"])
    ));

    // One move of the clock (the tap poll job runs on macOS / Windows), then one
    // `poll_once` (Linux has no job).
    let move_to = |d: Duration| {
        clock.advance(d);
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
            .map(|l| {
                l.into_iter()
                    .map(|s| (s.id, s.title, s.arguments))
                    .collect()
            })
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
/// When it starts with its surface (a fake in place of the jump list / Dock menu),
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
    let shell = FakeShell::default();
    let app = App::clean_with_shell(
        json!({
            "controls": {"quickActions": [
                {"id": "compose", "title": "Compose"},
                {"id": "scan", "title": "Scan"}
            ]}
        }),
        Box::new(shell.clone()),
    );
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

/// Given an app with a static `compose` whose tray follows the quick-action list
/// (`quick_actions::on_change`, the core of `attach_tray`),
/// When it attaches,
/// Then the tray gets the current list at once;
/// When the app sets a dynamic `timer`,
/// Then the tray gets `compose`, `timer` (after the platform surface showed it);
/// When the platform surface fails, or the list is invalid,
/// Then the tray is not rebuilt.
#[test]
fn the_tray_follows_every_set() {
    let shell = FakeShell::default();
    let app = App::clean_with_shell(
        json!({"controls": {"quickActions": [{"id": "compose", "title": "Compose"}]}}),
        Box::new(shell.clone()),
    );
    let seen: Arc<Mutex<Vec<Vec<String>>>> = Arc::default();
    let rec = seen.clone();
    quick_actions::on_change(app.app.handle(), move |_, items| {
        rec.lock()
            .unwrap()
            .push(items.iter().map(|q| q.id.clone()).collect());
    })
    .unwrap();
    let take = || std::mem::take(&mut *seen.lock().unwrap());
    assert_eq!(take(), vec![vec!["compose".to_string()]]);

    app.ok(
        "set_quick_actions",
        json!({"items": [{"id": "timer", "title": "Timer"}]}),
    );
    assert_eq!(
        take(),
        vec![vec!["compose".to_string(), "timer".to_string()]]
    );
    assert_eq!(shell.take().last().map(Vec::len), Some(2));

    shell.fail.store(true, Ordering::SeqCst);
    let e = app
        .call("set_quick_actions", json!({"items": []}))
        .unwrap_err();
    assert_eq!(err_kind(&e), "Error", "{e}");
    shell.fail.store(false, Ordering::SeqCst);
    let e = app
        .call(
            "set_quick_actions",
            json!({"items": [{"id": "", "title": "X"}]}),
        )
        .unwrap_err();
    assert_eq!(err_kind(&e), "Invalid", "{e}");
    assert_eq!(take(), Vec::<Vec<String>>::new());
}

/// Given an app with a static `compose` and a dynamic `timer`,
/// When it builds the tray menu, then one on top of its own `quit` item,
/// Then the menu has exactly those two items, ids under the plugin prefix, titles as set;
/// the app's item stays first, a separator, then the two.
/// (Windows only: muda builds macOS / GTK menus on the process's main thread, which a
/// test never runs on.)
#[cfg(target_os = "windows")]
#[test]
fn the_tray_menu_has_the_shown_items() {
    let app = App::clean_with_plugin_config(json!({
        "controls": {"quickActions": [{"id": "compose", "title": "Compose"}]}
    }));
    app.ok(
        "set_quick_actions",
        json!({"items": [{"id": "timer", "title": "Timer"}]}),
    );
    let menu = quick_actions::menu(app.app.handle()).unwrap();
    let items: Vec<(String, String)> = menu
        .items()
        .unwrap()
        .into_iter()
        .map(|i| {
            let item = i.as_menuitem().expect("a plain item").clone();
            (item.id().0.clone(), item.text().unwrap())
        })
        .collect();
    assert_eq!(items, quick_actions::menu_entries(app.app.handle()));
    assert_eq!(items.len(), 2);

    let h = app.app.handle();
    let own = tauri::menu::MenuItem::with_id(h, "quit", "Quit", true, None::<&str>).unwrap();
    let base = tauri::menu::Menu::with_items(h, &[&own]).unwrap();
    let shown: Vec<_> = ["compose", "timer"]
        .map(|id| tauri_plugin_widgets::surfaces::ShownQuickAction {
            id: id.into(),
            title: id.into(),
            subtitle: None,
            arguments: String::new(),
        })
        .into();
    let menu = quick_actions::menu_with(h, base, &shown).unwrap();
    let ids: Vec<String> = menu
        .items()
        .unwrap()
        .iter()
        .map(|i| match i.as_menuitem() {
            Some(m) => m.id().0.clone(),
            None => "-".into(),
        })
        .collect();
    let mut want = vec!["quit".to_string(), "-".into()];
    want.extend(items.into_iter().map(|(id, _)| id));
    assert_eq!(ids, want);
}

/// Given an app built with a `lights` toggle control, whose stored `controls` key does not
/// parse (a damaged write),
/// When the app sets its controls,
/// Then `setControls` fails and the stored key is untouched (not replaced by an empty
/// list plus the new entry);
/// When the key is valid again and the app sets its controls 200 times while the widget
/// extension writes 200 keys of its own under the store lock,
/// Then every extension key and the last controls are in the store.
#[cfg(target_os = "macos")]
#[test]
fn set_controls_changes_the_stored_controls_in_one_locked_write() {
    use crate::model_store::Ext;
    use tauri_plugin_widgets::surfaces::CONTROLS_KEY;
    let app = App::clean_with_plugin_config(json!({"controls": {"controls": [
        {"id": "lights", "kind": "toggle", "displayName": "Lights", "title": "Lights",
         "systemName": "lightbulb", "bind": {"isOn": "state.on"}},
    ]}}));
    let ext = Ext::new();
    ext.reset();
    let lights = |title: &str| {
        json!({"controls": [{"id": "lights", "kind": "toggle", "title": title,
            "systemName": "lightbulb", "bind": {"isOn": "state.on"}}]})
    };

    // 1. Unparsable stored controls: an error, the key as it was.
    ext.set(CONTROLS_KEY, "{not json");
    assert!(app.call("set_controls", lights("A")).is_err());
    app.widget().flush_store();
    assert_eq!(
        ext.read()
            .get(CONTROLS_KEY)
            .map(crate::common::text)
            .as_deref(),
        Some("{not json")
    );

    // 2. Host and extension at once: nothing lost.
    ext.set(CONTROLS_KEY, "{}");
    let window = app.window.clone();
    std::thread::scope(|s| {
        s.spawn(|| {
            for i in 0..200 {
                App::call_in(&window, "set_controls", lights(&format!("t{i}"))).unwrap();
            }
        });
        s.spawn(|| {
            for i in 0..200 {
                ext.set(&format!("e{i}"), "1");
            }
        });
    });
    app.widget().flush_store();
    let disk = ext.read();
    let missing: Vec<_> = (0..200)
        .map(|i| format!("e{i}"))
        .filter(|k| !disk.contains_key(k))
        .collect();
    assert!(missing.is_empty(), "lost {missing:?}");
    let stored: Value = serde_json::from_str(&crate::common::text(&disk[CONTROLS_KEY])).unwrap();
    assert_eq!(stored["lights"]["title"], json!("t199"), "{stored}");
}
