//! Stories: the island over time (delayed dismissal, hover collapse), on the virtual clock
//! and fake cursor of `common::island`: no real time, no real mouse.
#![cfg(not(any(target_os = "android", target_os = "ios")))]
// Linux pins the window through `WebviewWindow::gtk_window`, which MockRuntime does not
// implement (`unimplemented!()`).
#![cfg(not(target_os = "linux"))]

use crate::common::island::{Clock, HOVER_TICK};
use crate::common::*;
use tauri_plugin_widgets::test_support::JobKey;

fn island_events(app: &App) -> Vec<Value> {
    app.drain_events()
        .into_iter()
        .filter(|e| e.name == "activity-island")
        .map(|e| e.payload)
        .collect()
}

fn shown_ids(app: &App) -> Vec<String> {
    let view = app.ok("activity_island", json!({}));
    view["activities"]
        .as_array()
        .map(|a| a.iter().map(|a| a["id"].as_str().unwrap().into()).collect())
        .unwrap_or_default()
}

/// Given a running activity on the island,
/// When it ends with final content and `dismissAfterMs: 5000`,
/// Then it leaves `list_activities` at once while the island keeps showing the final
/// content; 4999 ms later it is still there, and at 5000 ms an `activity-island` `null`
/// drops it.
#[test]
fn delayed_dismissal_keeps_the_final_state_until_the_delay() {
    let app = App::new();
    let clock = Clock::install(&app);
    app.ok(
        "start_activity",
        json!({ "content": { "id": "late", "title": "Running" } }),
    );

    let end = json!({
        "id": "late",
        "dismissAfterMs": 5000,
        "content": { "id": "late", "title": "Finished" },
    });
    assert_eq!(app.ok("end_activity", end), json!(true));
    assert_eq!(app.ok("list_activities", json!({})), json!([]));
    let shown = app.ok("activity_island", json!({}));
    assert_eq!(shown["activities"].as_array().unwrap().len(), 1, "{shown}");
    assert_eq!(shown["activities"][0]["id"], json!("late"));
    assert!(shown.to_string().contains("Finished"), "{shown}");
    assert!(!shown.to_string().contains("Running"), "{shown}");

    app.drain_events();
    clock.advance(Duration::from_millis(4999));
    assert_eq!(shown_ids(&app), ["late"]);

    clock.advance(Duration::from_millis(1));
    assert_eq!(
        island_events(&app),
        [Value::Null],
        "no activity-island null after the delay"
    );
    assert_eq!(app.ok("activity_island", json!({})), Value::Null);
}

/// Given an expanded island and the cursor away from it,
/// When the hover poller takes its samples,
/// Then at the 2nd sample the page is asked to animate closed (an `activity-island` with
/// `expanded: false`, the island still expanded), and when the page never answers the
/// island collapses by itself at the 15th sample.
#[test]
fn expanded_island_collapses_when_the_cursor_is_away() {
    let app = App::new();
    let clock = Clock::install(&app);
    // MockRuntime's window is 0x0 at the origin: any point is outside it.
    clock.set_cursor(Some((5000.0, 5000.0)));
    app.ok(
        "start_activity",
        json!({ "content": { "id": "hover", "title": "Hover" } }),
    );
    let view = app.ok("activity_island", json!({ "expanded": true }));
    assert_eq!(view["expanded"], json!(true));
    app.drain_events();

    clock.advance(HOVER_TICK);
    assert_eq!(
        island_events(&app),
        Vec::<Value>::new(),
        "1st sample: grace"
    );

    clock.advance(HOVER_TICK);
    let ask = island_events(&app);
    assert_eq!(ask.len(), 1, "{ask:?}");
    assert_eq!(ask[0]["expanded"], json!(false));
    assert_eq!(
        app.ok("activity_island", json!({}))["expanded"],
        json!(true)
    );

    for n in 3..15 {
        clock.advance(HOVER_TICK);
        assert_eq!(island_events(&app), Vec::<Value>::new(), "sample {n}");
    }
    assert_eq!(
        app.ok("activity_island", json!({}))["expanded"],
        json!(true)
    );

    clock.advance(HOVER_TICK);
    let collapsed = island_events(&app);
    assert_eq!(collapsed.len(), 1, "{collapsed:?}");
    assert_eq!(collapsed[0]["expanded"], json!(false));
    assert_eq!(
        app.ok("activity_island", json!({}))["expanded"],
        json!(false)
    );

    app.ok("end_activity", json!({ "id": "hover" }));
}

/// Given an activity ended with `dismissAfterMs: 1000`,
/// When the wall clock is set back an hour (NTP, the user) and then 1000 ms pass,
/// Then the activity is dismissed on time: timers run on elapsed time, the wall clock only
/// stamps.
#[test]
fn a_wall_clock_step_back_does_not_stall_timers() {
    let app = App::clean();
    let clock = Clock::install(&app);
    app.ok(
        "start_activity",
        json!({ "content": { "id": "step", "title": "Step" } }),
    );
    app.ok(
        "end_activity",
        json!({ "id": "step", "dismissAfterMs": 1000 }),
    );
    app.clock.set_wall_back(Duration::from_secs(3600));
    clock.advance(Duration::from_millis(1000));
    assert_eq!(shown_ids(&app), Vec::<String>::new());
    assert_eq!(activity_jobs(&app), []);
}

/// Given an activity ended with `dismissAfterMs: 1000` and a Rust listener that starts it
/// again when the island empties (inside the dismissal, between the surface close and the
/// key delete),
/// When the delay passes,
/// Then the new run keeps its store keys and stays listed: the dismissal deletes keys only
/// while no run of that id exists.
#[test]
fn a_restart_inside_the_dismissal_keeps_the_new_keys() {
    use tauri::{Listener, Manager};
    use tauri_plugin_widgets::models::ActivityContent;
    let app = App::clean();
    let clock = Clock::install(&app);
    app.ok(
        "start_activity",
        json!({ "content": { "id": "race", "title": "One", "staleAt": 1, "data": { "n": 1 } } }),
    );
    app.ok(
        "end_activity",
        json!({ "id": "race", "dismissAfterMs": 1000 }),
    );
    let handle = app.app.handle().clone();
    let once = std::sync::atomic::AtomicBool::new(false);
    app.app.listen_any("activity-island", move |e| {
        if e.payload() != "null" || once.swap(true, std::sync::atomic::Ordering::SeqCst) {
            return;
        }
        let w = handle.state::<tauri_plugin_widgets::Widget<tauri::test::MockRuntime>>();
        let content: ActivityContent = serde_json::from_value(
            json!({ "id": "race", "title": "Two", "staleAt": 1, "data": { "n": 2 } }),
        )
        .unwrap();
        w.start_activity(content, DEFAULT_GROUP).unwrap();
    });
    clock.advance(Duration::from_millis(1000));

    assert_eq!(app.ok("list_activities", json!({})), json!(["race"]));
    let keys = activity_keys(&app, "race");
    assert!(keys.iter().all(|v| v.is_string()), "{keys:?}");
    app.ok("end_activity", json!({ "id": "race" }));
}

/// The store keys of `activity.<id>` (`config:`, `data:`, `stale:`).
fn activity_keys(app: &App, id: &str) -> Vec<Value> {
    ["config", "data", "stale"]
        .iter()
        .map(|k| app.ok("get_items", json!({ "key": format!("{k}:activity.{id}") })))
        .collect()
}

/// Given two running activities with data and `staleAt`,
/// When one ends at once and the other ends with `dismissAfterMs: 1000`,
/// Then the first one's `config:`, `data:` and `stale:` keys are gone at its end; the
/// second one's stay while its final state is shown and are gone when it is dismissed.
#[test]
fn activity_store_keys_go_at_end() {
    let app = App::clean();
    let clock = Clock::install(&app);
    for id in ["keys-now", "keys-late"] {
        let content = json!({ "id": id, "title": id, "staleAt": 1, "data": { "n": 1 } });
        app.ok("start_activity", json!({ "content": content }));
        assert!(
            activity_keys(&app, id).iter().all(|v| v.is_string()),
            "{id} stored: {:?}",
            activity_keys(&app, id)
        );
    }

    app.ok("end_activity", json!({ "id": "keys-now" }));
    assert_eq!(
        activity_keys(&app, "keys-now"),
        [Value::Null, Value::Null, Value::Null]
    );

    app.ok(
        "end_activity",
        json!({ "id": "keys-late", "dismissAfterMs": 1000 }),
    );
    assert!(activity_keys(&app, "keys-late")
        .iter()
        .all(|v| v.is_string()));
    clock.advance(Duration::from_millis(1000));
    assert_eq!(
        activity_keys(&app, "keys-late"),
        [Value::Null, Value::Null, Value::Null]
    );
    assert_eq!(
        activity_jobs(&app),
        [],
        "no island timer outlives the island"
    );
}

/// The app's pending activity jobs (dismissals, hover samples).
fn activity_jobs(app: &App) -> Vec<JobKey> {
    tauri_plugin_widgets::test_support::pending(app.app.handle())
        .into_iter()
        .map(|(k, _)| k)
        .filter(|k| matches!(k, JobKey::DismissActivity(_) | JobKey::Hover))
        .collect()
}

/// Given an activity ended with `dismissAfterMs: 1000`,
/// When it starts again before the delay is over,
/// Then the new run is not dismissed when the old delay passes: it stays on the island,
/// in `list_activities`, with its store keys.
#[test]
fn restart_during_a_delayed_dismissal_keeps_the_new_run() {
    let app = App::clean();
    let clock = Clock::install(&app);
    let start = json!({ "content": { "id": "again", "title": "One" } });
    app.ok("start_activity", start);
    app.ok(
        "end_activity",
        json!({ "id": "again", "dismissAfterMs": 1000 }),
    );
    clock.advance(Duration::from_millis(500));
    let again = json!({ "content": { "id": "again", "title": "Two" } });
    app.ok("start_activity", again);
    clock.advance(Duration::from_millis(1000));

    assert_eq!(shown_ids(&app), ["again"]);
    assert_eq!(app.ok("list_activities", json!({})), json!(["again"]));
    assert!(activity_keys(&app, "again")[0].is_string());
    app.ok("end_activity", json!({ "id": "again" }));
    assert_eq!(shown_ids(&app), Vec::<String>::new());
}
