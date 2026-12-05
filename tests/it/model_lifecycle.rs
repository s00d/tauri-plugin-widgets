//! Model tests of placement lifecycle events (ADR 0008 §2).
//!
//! - `diff_follows_the_reference_model`: random acked / current snapshots through
//!   `lifecycle::diff`, against a per-key reference of the rules; replaying the events on the
//!   acked snapshot gives the current one.
//! - `lifecycle_follows_the_model_over_ipc` (desktop): random sequences of widget windows
//!   opened (widget, size) and closed, listeners added / removed, wakes, restarts (memory
//!   lost, ack file kept) and invalid calls, against a model of the live windows, the
//!   listener counts and the acked snapshot per group. Every step's response kind, every
//!   `widget-lifecycle` event (in order) and the ack file are compared after each step.

use std::collections::BTreeMap;

use proptest::prelude::*;
use proptest::test_runner::{Config, TestError, TestRunner};
use tauri_plugin_widgets::lifecycle::{diff, LifecycleEvent, LifecycleKind, Placement};

fn cases(default: u32) -> u32 {
    std::env::var("PROPTEST_CASES")
        .ok()
        .and_then(|c| c.parse().ok())
        .unwrap_or(default)
}

fn runner(cases: u32) -> TestRunner {
    TestRunner::new(Config {
        cases,
        failure_persistence: None,
        ..Config::default()
    })
}

const SIZES: [&str; 3] = ["small", "medium", "large"];

/// A snapshot: placement key (0..5) → (widget 0..2, instance none / 0..2, size none / 0..3).
fn snapshot_strategy() -> impl Strategy<Value = BTreeMap<u8, (u8, Option<u8>, Option<u8>)>> {
    prop::collection::btree_map(
        0u8..5,
        (0u8..2, prop::option::of(0u8..2), prop::option::of(0u8..3)),
        0..5,
    )
}

fn entries(m: &BTreeMap<u8, (u8, Option<u8>, Option<u8>)>) -> Vec<Placement> {
    m.iter()
        .map(|(k, (w, i, s))| Placement {
            widget_id: format!("w{w}"),
            instance: i.map(|i| format!("i{i}")),
            placement: format!("p{k}"),
            size: s.map(|s| SIZES[s as usize].to_string()),
        })
        .collect()
}

/// Given an acked and a current snapshot,
/// When they are diffed,
/// Then for each placement key in order: `added` when only current has it, `removed` (the
/// acked entry) when only acked has it, `reconfigured` when widget or instance changed and
/// then `resized` when the size changed (both carrying the acked entry as `previous`),
/// nothing when equal; and the events replayed on acked give current.
#[test]
fn diff_follows_the_reference_model() {
    let result = runner(cases(256)).run(
        &(snapshot_strategy(), snapshot_strategy()),
        |(acked, current)| {
            let (a, c) = (entries(&acked), entries(&current));
            let got = diff(&a, &c);
            let mut want = Vec::new();
            for k in 0u8..5 {
                let key = format!("p{k}");
                let o = a.iter().find(|p| p.placement == key);
                let n = c.iter().find(|p| p.placement == key);
                let ev = |kind, e: &Placement, p: Option<&Placement>| LifecycleEvent {
                    kind,
                    entry: e.clone(),
                    previous: p.cloned(),
                };
                match (o, n) {
                    (None, Some(n)) => want.push(ev(LifecycleKind::Added, n, None)),
                    (Some(o), None) => want.push(ev(LifecycleKind::Removed, o, None)),
                    (Some(o), Some(n)) => {
                        if o.widget_id != n.widget_id || o.instance != n.instance {
                            want.push(ev(LifecycleKind::Reconfigured, n, Some(o)));
                        }
                        if o.size != n.size {
                            want.push(ev(LifecycleKind::Resized, n, Some(o)));
                        }
                    }
                    (None, None) => {}
                }
            }
            prop_assert_eq!(&got, &want);
            // Replay: the events alone turn acked into current.
            let mut replay: BTreeMap<String, Placement> =
                a.iter().map(|p| (p.placement.clone(), p.clone())).collect();
            for e in &got {
                match e.kind {
                    LifecycleKind::Removed => {
                        replay.remove(&e.entry.placement);
                    }
                    _ => {
                        replay.insert(e.entry.placement.clone(), e.entry.clone());
                    }
                }
            }
            prop_assert_eq!(replay.into_values().collect::<Vec<_>>(), c);
            Ok(())
        },
    );
    if let Err(e) = result {
        panic!("{e}");
    }
}

// ---- over IPC (desktop) -------------------------------------------------------------

#[cfg(not(any(target_os = "android", target_os = "ios")))]
mod ipc {
    use super::*;
    use crate::common::*;
    use tauri::Manager;

    #[derive(Clone, Copy, Debug)]
    enum Grp {
        Default,
        Other,
        Bad,
    }

    #[derive(Clone, Debug)]
    enum Action {
        /// `create_widget_window` (built-in renderer) under label `label`.
        Open { label: u8, widget: u8, size: u8 },
        /// `close_widget_window`.
        Close { label: u8 },
        /// `onWidgetLifecycle` subscribed in the page of webview `.1`: `listener: "add"`.
        Subscribe(Grp, Wv),
        /// Its unlisten: `listener: "remove"`.
        Unsubscribe(Grp, Wv),
        /// The page of a webview reloads without unlistening (the plugin's page-load hook).
        Reload(Wv),
        /// A wake (Android receiver, resume): no listener change.
        Wake(Grp),
        /// `listener` that is neither `add` nor `remove`.
        BadListener,
        /// The app quits and starts again over the same data dir.
        Restart,
    }

    /// The webview a call comes from: the app's `main` or a second page `aux`.
    #[derive(Clone, Copy, Debug)]
    enum Wv {
        Main,
        Aux,
    }

    impl Wv {
        fn label(self) -> &'static str {
            match self {
                Wv::Main => "main",
                Wv::Aux => "aux",
            }
        }
    }

    fn wv() -> impl Strategy<Value = Wv> {
        prop_oneof![Just(Wv::Main), Just(Wv::Aux)]
    }

    fn grp() -> impl Strategy<Value = Grp> {
        prop_oneof![4 => Just(Grp::Default), 1 => Just(Grp::Other), 1 => Just(Grp::Bad)]
    }

    fn action() -> impl Strategy<Value = Action> {
        prop_oneof![
            4 => (0u8..3, 0u8..2, 0u8..3).prop_map(|(label, widget, size)| Action::Open { label, widget, size }),
            2 => (0u8..3).prop_map(|label| Action::Close { label }),
            2 => (grp(), wv()).prop_map(|(g, w)| Action::Subscribe(g, w)),
            1 => (grp(), wv()).prop_map(|(g, w)| Action::Unsubscribe(g, w)),
            1 => wv().prop_map(Action::Reload),
            1 => grp().prop_map(Action::Wake),
            1 => Just(Action::BadListener),
            1 => Just(Action::Restart),
        ]
    }

    const OTHER: &str = "group.other.lifecycle";

    /// The group a call names, or `None` when it is rejected (Apple: one App Group).
    fn group(g: Grp) -> Option<&'static str> {
        match g {
            Grp::Default => Some(DEFAULT_GROUP),
            Grp::Other if APPLE => None,
            Grp::Other => Some(OTHER),
            Grp::Bad => None,
        }
    }

    fn group_arg(g: Grp) -> Value {
        match g {
            Grp::Default => Value::Null,
            Grp::Other => json!(OTHER),
            Grp::Bad => json!("bad/group"),
        }
    }

    fn label(l: u8) -> String {
        format!("lc-win{l}")
    }

    #[derive(Default)]
    struct Model {
        /// label → (widget, size) of the open windows.
        live: BTreeMap<String, (u8, u8)>,
        /// Labels this app instance opened (MockRuntime keeps a closed window registered,
        /// so `close_widget_window` answers `true` for them).
        opened: std::collections::BTreeSet<String>,
        /// (group, webview) → listeners counted in.
        listeners: BTreeMap<(&'static str, &'static str), usize>,
        acked: BTreeMap<String, Vec<Placement>>,
    }

    impl Model {
        /// The placements of group `g` now. Windows open in the app's group (`Open` names
        /// none): another group lists none of them (`getActiveWidgets(group)`, ADR 0008).
        fn current(&self, g: &str) -> Vec<Placement> {
            if g != DEFAULT_GROUP {
                return Vec::new();
            }
            self.live
                .iter()
                .map(|(l, (w, s))| Placement {
                    widget_id: format!("lc{w}"),
                    instance: Some(l.clone()),
                    placement: l.clone(),
                    size: Some(SIZES[*s as usize].into()),
                })
                .collect()
        }

        /// A sync of `g`: nothing without a listener; else the diff, then the ack.
        fn sync(&mut self, g: &'static str, out: &mut Vec<Value>) {
            if !self.listeners.keys().any(|(lg, _)| *lg == g) {
                return;
            }
            let now = self.current(g);
            let events = diff(self.acked.get(g).map_or(&[][..], Vec::as_slice), &now);
            if events.is_empty() {
                return;
            }
            out.extend(
                events
                    .iter()
                    .map(|e| tauri_plugin_widgets::lifecycle::payload(g, e)),
            );
            self.acked.insert(g.into(), now);
        }

        fn sync_all(&mut self, out: &mut Vec<Value>) {
            let mut groups: Vec<&'static str> = self.listeners.keys().map(|(g, _)| *g).collect();
            groups.dedup();
            for g in groups {
                self.sync(g, out);
            }
        }

        /// Response kind (`Err(())` for an error) and the events, in order.
        fn step(&mut self, a: &Action) -> (Result<Value, ()>, Vec<Value>) {
            let mut ev = Vec::new();
            let res = match a {
                Action::Open {
                    label: l,
                    widget,
                    size,
                } => {
                    self.live.insert(label(*l), (*widget, *size));
                    self.opened.insert(label(*l));
                    self.sync_all(&mut ev);
                    Ok(json!(true))
                }
                Action::Close { label: l } => {
                    self.live.remove(&label(*l));
                    self.sync_all(&mut ev);
                    Ok(json!(self.opened.contains(&label(*l))))
                }
                Action::Subscribe(g, w) => match group(*g) {
                    None => Err(()),
                    Some(g) => {
                        *self.listeners.entry((g, w.label())).or_default() += 1;
                        self.sync(g, &mut ev);
                        Ok(json!(ev.len()))
                    }
                },
                Action::Unsubscribe(g, w) => match group(*g) {
                    None => Err(()),
                    Some(g) => {
                        if let Some(n) = self.listeners.get_mut(&(g, w.label())) {
                            *n -= 1;
                            if *n == 0 {
                                self.listeners.remove(&(g, w.label()));
                            }
                        }
                        Ok(json!(0))
                    }
                },
                Action::Reload(w) => {
                    self.listeners.retain(|(_, lw), _| *lw != w.label());
                    Ok(Value::Null)
                }
                Action::Wake(g) => match group(*g) {
                    None => Err(()),
                    Some(g) => {
                        self.sync(g, &mut ev);
                        Ok(json!(ev.len()))
                    }
                },
                Action::BadListener => Err(()),
                Action::Restart => {
                    // Windows close with the app and are not restored; listeners are gone.
                    self.live.clear();
                    self.opened.clear();
                    self.listeners.clear();
                    Ok(Value::Null)
                }
            };
            (res, ev)
        }
    }

    fn request(a: &Action) -> (&'static str, Value) {
        match a {
            Action::Open {
                label: l,
                widget,
                size,
            } => (
                "create_widget_window",
                json!({"config": {"label": label(*l), "width": 160, "height": 160,
                    "widgetId": format!("lc{widget}"), "size": SIZES[*size as usize]}}),
            ),
            Action::Close { label: l } => ("close_widget_window", json!({"label": label(*l)})),
            Action::Subscribe(g, _) => (
                "sync_widget_lifecycle",
                json!({"group": group_arg(*g), "listener": "add"}),
            ),
            Action::Unsubscribe(g, _) => (
                "sync_widget_lifecycle",
                json!({"group": group_arg(*g), "listener": "remove"}),
            ),
            Action::Wake(g) => ("sync_widget_lifecycle", json!({"group": group_arg(*g)})),
            Action::BadListener => ("sync_widget_lifecycle", json!({"listener": "maybe"})),
            Action::Restart | Action::Reload(_) => unreachable!(),
        }
    }

    fn ack_file(app: &App) -> BTreeMap<String, Vec<Placement>> {
        let path = app
            .app
            .path()
            .app_data_dir()
            .unwrap()
            .join(tauri_plugin_widgets::lifecycle::ACK_FILE);
        std::fs::read_to_string(path)
            .map(|s| serde_json::from_str(&s).unwrap())
            .unwrap_or_default()
    }

    fn lifecycle_events(app: &App) -> Vec<Value> {
        app.drain_events()
            .into_iter()
            .filter(|e| e.name == "widget-lifecycle")
            .map(|e| e.payload)
            .collect()
    }

    fn run_case(steps: &[Action]) -> Result<(), String> {
        let aux = |app: &App| {
            tauri::WebviewWindowBuilder::new(&app.app, "aux", Default::default())
                .build()
                .unwrap()
        };
        let mut app = App::clean();
        let mut aux_win = aux(&app);
        let mut m = Model::default();
        for (i, a) in steps.iter().enumerate() {
            let (want, want_ev) = m.step(a);
            let got = match a {
                Action::Restart => {
                    drop(aux_win);
                    app = app.restart();
                    aux_win = aux(&app);
                    Ok(Value::Null)
                }
                Action::Reload(w) => {
                    app.widget().forget_lifecycle_listeners(w.label());
                    Ok(Value::Null)
                }
                Action::Subscribe(_, Wv::Aux) | Action::Unsubscribe(_, Wv::Aux) => {
                    let (cmd, args) = request(a);
                    App::call_in(&aux_win, cmd, args).map_err(|_| ())
                }
                _ => {
                    let (cmd, args) = request(a);
                    app.call(cmd, args).map_err(|_| ())
                }
            };
            let got_ev = lifecycle_events(&app);
            if got != want {
                return Err(format!("step {i} {a:?}: got {got:?}, model {want:?}"));
            }
            if got_ev != want_ev {
                return Err(format!(
                    "step {i} {a:?}: events {got_ev:#?}, model {want_ev:#?}"
                ));
            }
            if ack_file(&app) != m.acked {
                return Err(format!(
                    "step {i} {a:?}: ack {:?}, model {:?}",
                    ack_file(&app),
                    m.acked
                ));
            }
        }
        Ok(())
    }

    /// Given a fresh app, When random window / listener / restart steps run over IPC,
    /// Then each response kind, each `widget-lifecycle` event and the ack file follow the
    /// model: events = diff(acked, live) exactly once per sync of a listened group, nothing
    /// acked without a listener (listeners count per webview page; a page reload drops that
    /// page's listeners only), removals while the app was closed reported at the next
    /// subscribe.
    #[test]
    fn lifecycle_follows_the_model_over_ipc() {
        let result = runner(cases(24)).run(&prop::collection::vec(action(), 1..24), |steps| {
            run_case(&steps).map_err(proptest::test_runner::TestCaseError::fail)
        });
        match result {
            Ok(()) => {}
            Err(TestError::Fail(why, steps)) => panic!("{why}\nminimal scenario:\n{steps:#?}"),
            Err(e) => panic!("{e}"),
        }
    }
}
