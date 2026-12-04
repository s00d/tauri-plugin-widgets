//! Stories: the island over time (delayed dismissal, hover collapse), on the virtual clock
//! and fake cursor of `common::island`: no real time, no real mouse.
#![cfg(not(any(target_os = "android", target_os = "ios")))]
// Linux pins the window through `WebviewWindow::gtk_window`, which MockRuntime does not
// implement (`unimplemented!()`).
#![cfg(not(target_os = "linux"))]

use crate::common::island::{Clock, HOVER_TICK};
use crate::common::*;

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

    let mark = clock.mark();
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

    // The dismissal waits on the clock from here.
    clock.wait_park(mark, Duration::from_millis(5000));
    app.drain_events();
    clock.advance(Duration::from_millis(4999));
    assert_eq!(shown_ids(&app), ["late"]);

    clock.advance(Duration::from_millis(1));
    let gone = app.wait_event("activity-island", Duration::from_secs(10), Value::is_null);
    assert_eq!(
        gone,
        Some(Value::Null),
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
    let mark = clock.mark();
    app.ok(
        "start_activity",
        json!({ "content": { "id": "hover", "title": "Hover" } }),
    );
    clock.wait_park(mark, HOVER_TICK);
    let view = app.ok("activity_island", json!({ "expanded": true }));
    assert_eq!(view["expanded"], json!(true));
    app.drain_events();

    clock.step(HOVER_TICK);
    assert_eq!(
        island_events(&app),
        Vec::<Value>::new(),
        "1st sample: grace"
    );

    clock.step(HOVER_TICK);
    let ask = island_events(&app);
    assert_eq!(ask.len(), 1, "{ask:?}");
    assert_eq!(ask[0]["expanded"], json!(false));
    assert_eq!(
        app.ok("activity_island", json!({}))["expanded"],
        json!(true)
    );

    for n in 3..15 {
        clock.step(HOVER_TICK);
        assert_eq!(island_events(&app), Vec::<Value>::new(), "sample {n}");
    }
    assert_eq!(
        app.ok("activity_island", json!({}))["expanded"],
        json!(true)
    );

    clock.step(HOVER_TICK);
    let collapsed = island_events(&app);
    assert_eq!(collapsed.len(), 1, "{collapsed:?}");
    assert_eq!(collapsed[0]["expanded"], json!(false));
    assert_eq!(
        app.ok("activity_island", json!({}))["expanded"],
        json!(false)
    );

    app.ok("end_activity", json!({ "id": "hover" }));
    // Let the poller see the empty island and end.
    clock.advance(HOVER_TICK);
}
