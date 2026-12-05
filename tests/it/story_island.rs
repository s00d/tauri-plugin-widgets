//! Stories: live activities on the desktop island as the page sees them (`activity-island`
//! events). Timed behaviour (delayed dismissal, hover collapse) is in
//! `story_island_lifecycle`; the command semantics (validation, templates, stale
//! `timestamp`, final content) are in the model test (tests/it/model_ipc.rs).
#![cfg(not(any(target_os = "android", target_os = "ios")))]
// Linux pins the window through `WebviewWindow::gtk_window`, which MockRuntime does not
// implement (`unimplemented!()`).
#![cfg(not(target_os = "linux"))]

use crate::common::island::Clock;
use crate::common::*;

fn start(app: &App, id: &str, title: &str) -> Value {
    app.ok(
        "start_activity",
        json!({ "content": { "id": id, "title": title } }),
    )
}

fn island_ids(view: &Value) -> Vec<&str> {
    view["activities"]
        .as_array()
        .unwrap()
        .iter()
        .map(|a| a["id"].as_str().unwrap())
        .collect()
}

/// `activity-island` payloads emitted so far.
fn island_events(app: &App) -> Vec<Value> {
    app.drain_events()
        .into_iter()
        .filter(|e| e.name == "activity-island")
        .map(|e| e.payload)
        .collect()
}

/// Given a running activity on the island,
/// When a second one starts, the first is updated, then both end,
/// Then each change sends the page one `activity-island` (the newest in the pill, the
/// update in place, the survivor alone), and the last end sends `null`.
#[test]
fn island_lifecycle_with_events() {
    let app = App::new();
    // The hover poller waits on this clock, which never moves: no hover events.
    let _clock = Clock::install(&app);

    // The first activity opens the window; the page reads its view on load.
    assert_eq!(start(&app, "life-a", "A")["surface"], json!("desktop"));
    assert_eq!(island_events(&app), Vec::<Value>::new());
    assert_eq!(
        island_ids(&app.ok("activity_island", json!({}))),
        ["life-a"]
    );

    start(&app, "life-b", "B");
    let ev = island_events(&app);
    assert_eq!(ev.len(), 1, "{ev:?}");
    assert_eq!(island_ids(&ev[0]), ["life-b", "life-a"]);
    assert_eq!(ev[0]["activities"][0]["widgetId"], json!("activity.life-b"));

    let updated = json!({ "content": { "id": "life-a", "title": "A2" } });
    assert_eq!(app.ok("update_activity", updated), json!(true));
    let ev = island_events(&app);
    assert_eq!(ev.len(), 1, "{ev:?}");
    assert_eq!(
        island_ids(&ev[0]),
        ["life-b", "life-a"],
        "update keeps its place"
    );
    assert!(
        ev[0]["activities"][1].to_string().contains("A2"),
        "{}",
        ev[0]
    );

    assert_eq!(
        app.ok("end_activity", json!({ "id": "life-a" })),
        json!(true)
    );
    let ev = island_events(&app);
    assert_eq!(ev.len(), 1, "{ev:?}");
    assert_eq!(island_ids(&ev[0]), ["life-b"]);

    assert_eq!(
        app.ok("end_activity", json!({ "id": "life-b" })),
        json!(true)
    );
    assert_eq!(island_events(&app), [Value::Null]);
    assert_eq!(app.ok("list_activities", json!({})), json!([]));
    assert_eq!(app.ok("activity_island", json!({})), Value::Null);
}

/// Windows: given a running island activity,
/// When it is updated 10 times (a demo's frames),
/// Then the update path reads the store file at most 4 times per frame: the frame's
/// `stale:` / `data:` keys in one read-modify-write, the config's change check, its write and
/// the trace's nonce (debug builds only). On Windows a read right after a write waits for
/// the on-access scan of the new file (15-80 ms on the VM): five reads a frame made each
/// update take 100-270 ms.
#[cfg(target_os = "windows")]
#[test]
fn an_island_update_reads_the_store_at_most_four_times() {
    let app = App::clean();
    let _clock = Clock::install(&app);
    start(&app, "frames", "0");
    let root = sandbox();
    let before = tauri_plugin_widgets::test_support::store_reads(root);
    for i in 1..=10 {
        let frame = json!({ "content": { "id": "frames", "title": i.to_string(), "progress": i as f64 / 10.0 } });
        assert_eq!(app.ok("update_activity", frame), json!(true));
    }
    let reads = tauri_plugin_widgets::test_support::store_reads(root) - before;
    assert!(reads <= 40, "{reads} store reads for 10 updates");
}
