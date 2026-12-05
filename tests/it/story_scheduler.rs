//! Stories: the scheduler (ADR 0012 §3): one pending job per key, jobs run only when the
//! test moves the virtual clock.
#![cfg(not(any(target_os = "android", target_os = "ios")))]

use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::Arc;

use crate::common::island::Clock;
use crate::common::*;
use tauri_plugin_widgets::clock::Clock as _;
use tauri_plugin_widgets::test_support::{pending, run_due, JobKey};

/// Pending jobs whose key matches.
fn jobs(app: &App, f: impl Fn(&JobKey) -> bool) -> Vec<(JobKey, u64)> {
    pending(app.app.handle())
        .into_iter()
        .filter(|(k, _)| f(k))
        .collect()
}

/// Given a shown placement with a 15-minute `source`,
/// When the user refreshes it three times, a minute apart, and each fetch finishes,
/// Then one `Fetch` job is pending, due 15 minutes after the last fetch; when the clock
/// gets there, the placement fetches again and one job is pending again.
#[cfg(feature = "image-prefetch")]
#[test]
fn refetches_leave_one_fetch_timer() {
    use crate::common::source::SourceServer;
    let app = App::clean();
    let clock = Clock::install(&app);
    let api = SourceServer::start();
    api.answer(200, r#"{"n":1}"#);
    app.ok(
        "set_widget_config",
        json!({"widgetId": "sched", "config": {
            "source": {"url": api.url("/sched"), "refreshMinutes": 15},
            "small": {"type": "text", "content": "{{data.n}}"}
        }}),
    );
    // A fetch has finished (and scheduled its successor) once its push arrived.
    let fetched = || {
        assert_eq!(api.next().path, "/sched");
        app.wait_event("widget-data-push", Duration::from_secs(10), |p| {
            p["widgetId"] == "sched" && p.get("fetched").is_some()
        })
        .expect("no push of the fetch");
    };
    let fetch_jobs = || {
        jobs(
            &app,
            |k| matches!(k, JobKey::Fetch(_, w, _) if w == "sched"),
        )
    };

    app.ok(
        "create_widget_window",
        json!({"config": {"label": "schedwin", "width": 160, "height": 160, "widgetId": "sched"}}),
    );
    fetched();
    for _ in 0..3 {
        clock.advance(Duration::from_secs(60));
        let r = app.ok(
            "refresh_widget_source",
            json!({"widgetId": "sched", "instance": "schedwin"}),
        );
        assert_eq!(r, "started");
        fetched();
    }
    let last = app.clock.now_ms();
    assert_eq!(
        fetch_jobs().iter().map(|(_, due)| *due).collect::<Vec<_>>(),
        [last + 15 * 60_000]
    );

    clock.advance(Duration::from_secs(15 * 60));
    fetched();
    assert_eq!(fetch_jobs().len(), 1);
    assert!(api.pending().is_empty(), "{:?}", api.pending());
}

/// Given a poll source registered with a 2 s interval,
/// When the scheduler runs what is due now, then the clock moves 2 s,
/// Then the source was called once, then twice, and the widget's data is its last value;
/// When the source is unregistered,
/// Then no poll job is pending and moving the clock calls it no more.
#[test]
fn a_poll_source_runs_on_the_clock() {
    let app = App::clean();
    let clock = Clock::install(&app);
    let calls = Arc::new(AtomicUsize::new(0));
    let counter = calls.clone();
    app.widget().register_poll_source(
        "cpu",
        Duration::from_secs(2),
        move || json!({"n": counter.fetch_add(1, Ordering::SeqCst) + 1}),
    );
    let polls = || jobs(&app, |k| matches!(k, JobKey::PollSource(w) if w == "cpu"));
    assert_eq!(calls.load(Ordering::SeqCst), 0, "nothing runs on its own");
    assert_eq!(polls().len(), 1);
    // A call has finished once its value was pushed (it runs on a blocking task).
    let pushed = |n: u64| {
        app.wait_event("widget-data-push", Duration::from_secs(10), |p| {
            p["widgetId"] == "cpu" && p["data"]["n"] == n
        })
        .unwrap_or_else(|| panic!("no push of call {n}"));
    };

    run_due(app.app.handle());
    pushed(1);
    clock.advance(Duration::from_secs(2));
    pushed(2);
    assert_eq!(calls.load(Ordering::SeqCst), 2);
    assert_eq!(
        app.ok("get_items", json!({"key": "data:cpu"})),
        json!(r#"{"n":2}"#)
    );

    assert!(app.widget().unregister_source("cpu"));
    assert!(polls().is_empty());
    clock.advance(Duration::from_secs(10));
    assert_eq!(calls.load(Ordering::SeqCst), 2);
}

/// Given a poll source whose value is 1,
/// When it runs, runs again 2 s later with the same value, and then the value becomes 2
/// and 2 s pass,
/// Then it never runs on the thread that runs the scheduler's jobs (its closure and store
/// write may block), and open windows get two pushes, 1 and 2: the unchanged second value
/// pushes nothing.
#[test]
fn a_poll_source_runs_off_the_scheduler_and_pushes_changes_only() {
    use std::sync::atomic::AtomicU64;
    use std::sync::mpsc::channel;
    use std::sync::Mutex;
    let app = App::clean();
    let clock = Clock::install(&app);
    let value = Arc::new(AtomicU64::new(1));
    let threads = Arc::new(Mutex::new(Vec::new()));
    let (called, calls) = channel();
    let (source_value, seen) = (value.clone(), threads.clone());
    let called = Mutex::new(called);
    app.widget()
        .register_poll_source("cpu2", Duration::from_secs(2), move || {
            seen.lock().unwrap().push(std::thread::current().id());
            let v = source_value.load(Ordering::SeqCst);
            let _ = called.lock().unwrap().send(v);
            json!({ "v": v })
        });
    let call = || {
        calls
            .recv_timeout(Duration::from_secs(10))
            .expect("no call")
    };
    app.drain_events();
    run_due(app.app.handle());
    assert_eq!(call(), 1);
    clock.advance(Duration::from_secs(2));
    assert_eq!(call(), 1, "the second call, same value");
    value.store(2, Ordering::SeqCst);
    clock.advance(Duration::from_secs(2));

    let mut pushed = Vec::new();
    while pushed.last() != Some(&json!(2)) {
        let e = app
            .next_event(Duration::from_secs(10))
            .expect("no push of the changed value");
        if e.name == "widget-data-push" && e.payload["widgetId"] == "cpu2" {
            pushed.push(e.payload["data"]["v"].clone());
        }
    }
    assert_eq!(pushed, [json!(1), json!(2)]);
    let here = std::thread::current().id();
    assert!(
        threads.lock().unwrap().iter().all(|t| *t != here),
        "on the job thread"
    );
    assert!(app.widget().unregister_source("cpu2"));
}

/// Windows: given a widget whose Board card changes at a future entry,
/// When its config is stored three times,
/// Then one `BoardCard` job is pending, not three.
#[cfg(target_os = "windows")]
#[test]
fn board_rebuilds_leave_one_board_timer() {
    let app = App::clean();
    let at = app.clock.now_ms() + 60_000;
    for n in 0..3 {
        app.ok(
            "set_widget_config",
            json!({"widgetId": "board", "config": {
                "small": {"type": "text", "content": format!("v{n}")},
                "entries": [{"at": at, "small": {"type": "text", "content": "later"}}]
            }}),
        );
    }
    let timers = jobs(&app, |k| matches!(k, JobKey::BoardCard(w) if w == "board"));
    assert_eq!(timers.len(), 1, "{timers:?}");
}

/// Windows: given an app with nothing on the Board yet,
/// When `setWidgetConfig` stores a widget with a canvas (a rasterized picture),
/// Then the command returns before any card is built: no `ac:template:` is written by it,
/// one `BoardCard` job is due now; when the scheduler runs it, the card is written. (The
/// first build ran inline and held the command for the card and its rasters.)
#[cfg(target_os = "windows")]
#[test]
fn set_widget_config_leaves_the_board_card_build_to_the_scheduler() {
    let app = App::clean();
    let card = || app.ok("get_items", json!({"key": "ac:template:off"}));
    app.ok(
        "set_widget_config",
        json!({"widgetId": "off", "config": {"small": {"type": "vstack", "children": [
            {"type": "text", "content": "built"},
            {"type": "canvas", "width": 40, "height": 40,
             "elements": [{"draw": "circle", "cx": 20, "cy": 20, "r": 18, "fill": "#ef4444"}]}
        ]}}}),
    );
    assert_eq!(card(), Value::Null, "the command built the card");
    let due = jobs(&app, |k| matches!(k, JobKey::BoardCard(w) if w == "off"));
    assert_eq!(due.len(), 1, "{due:?}");
    assert!(due[0].1 <= app.clock.mono_ms(), "{due:?}");
    run_due(app.app.handle());
    assert!(
        card().as_str().is_some_and(|c| c.contains("built")),
        "{}",
        card()
    );
}

/// Windows: given a widget with a `source` and no entries that no window or Board shows,
/// When its config is stored, its first card is built (a job due now) and the clock moves,
/// Then no `BoardCard` job is armed: the card does not wake for a fetch nobody makes (it
/// was armed for "now" again on every rebuild, and `run_due` never returned).
#[cfg(target_os = "windows")]
#[test]
fn an_unfetched_source_arms_no_board_card_job() {
    let app = App::clean();
    let clock = Clock::install(&app);
    app.ok(
        "set_widget_config",
        json!({"widgetId": "src", "config": {
            "source": {"url": "http://127.0.0.1:9/never", "refreshMinutes": 15},
            "small": {"type": "text", "content": "{{data.temp}}"}
        }}),
    );
    clock.advance(Duration::ZERO);
    let armed = jobs(&app, |k| matches!(k, JobKey::BoardCard(w) if w == "src"));
    assert!(armed.is_empty(), "{armed:?}");
    clock.advance(Duration::from_secs(60));
    assert!(jobs(&app, |k| matches!(k, JobKey::BoardCard(_))).is_empty());
}

/// Windows: given a Board card that shows `{{data.n}}`,
/// When the app pushes data every 150 ms (a live preset),
/// Then the card is written at once for the first push, then at most once per
/// `BOARD_CARD_MIN_MS` with the newest data: the pushes in between wait in one
/// `BoardCard` job;
/// When the data stops changing,
/// Then the card is not written again.
#[cfg(target_os = "windows")]
#[test]
fn live_data_rewrites_the_board_card_at_most_once_per_bound() {
    let app = App::clean();
    let clock = Clock::install(&app);
    app.ok(
        "set_widget_config",
        json!({"widgetId": "live", "config": {"small": {"type": "text", "content": "n={{data.n}}"}}}),
    );
    clock.advance(Duration::ZERO); // the config's first card
    let card = || {
        app.ok("get_items", json!({"key": "ac:template:live"}))
            .as_str()
            .unwrap_or_default()
            .to_string()
    };
    let push = |n: u32| {
        app.ok(
            "set_widget_data",
            json!({"widgetId": "live", "data": {"n": n}}),
        )
    };
    use tauri_plugin_widgets::test_support::BOARD_CARD_MIN_MS;
    clock.advance(Duration::from_millis(BOARD_CARD_MIN_MS));
    push(0);
    // Built by the scheduler, not in the command.
    clock.advance(Duration::ZERO);
    assert!(card().contains("n=0"), "the first push is written at once");
    for n in 1..=6 {
        clock.advance(Duration::from_millis(150));
        push(n);
        if n < 6 {
            assert!(
                card().contains("n=0"),
                "push {n} rewrote the card: {}",
                card()
            );
        }
    }
    let waiting = jobs(&app, |k| matches!(k, JobKey::BoardCard(w) if w == "live"));
    assert_eq!(waiting.len(), 1, "{waiting:?}");
    // 900 ms after the first write; the next one is due at the bound.
    clock.advance(Duration::from_millis(BOARD_CARD_MIN_MS - 900 - 1));
    assert!(
        card().contains("n=0"),
        "rewritten before the bound: {}",
        card()
    );
    clock.advance(Duration::from_millis(1));
    assert!(
        card().contains("n=6"),
        "the newest data after the bound: {}",
        card()
    );
    let before = card();
    clock.advance(Duration::from_millis(3 * BOARD_CARD_MIN_MS));
    assert_eq!(card(), before);
    assert!(jobs(&app, |k| matches!(k, JobKey::BoardCard(w) if w == "live")).is_empty());
}
