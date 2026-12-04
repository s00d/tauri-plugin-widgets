//! Story: an app follows its desktop widget placements with `onWidgetLifecycle`
//! (ADR 0008 §2), across a stretch without a listener and a restart.
#![cfg(not(any(target_os = "android", target_os = "ios")))]

use crate::common::*;

fn lifecycle(app: &App) -> Vec<(String, String, Option<String>)> {
    app.drain_events()
        .into_iter()
        .filter(|e| e.name == "widget-lifecycle")
        .map(|e| {
            assert_eq!(e.payload["group"], DEFAULT_GROUP);
            (
                e.payload["kind"].as_str().unwrap().to_string(),
                e.payload["placement"].as_str().unwrap().to_string(),
                e.payload["previous"]["size"].as_str().map(String::from),
            )
        })
        .collect()
}

fn ev(
    kind: &str,
    placement: &str,
    previous_size: Option<&str>,
) -> (String, String, Option<String>) {
    (
        kind.into(),
        placement.into(),
        previous_size.map(String::from),
    )
}

fn open(app: &App, label: &str, size: &str) {
    app.ok(
        "create_widget_window",
        json!({"config": {"label": label, "width": 160, "height": 160, "widgetId": "clock", "size": size}}),
    );
}

/// Given a widget window `a` opened before the app listens,
/// When the app subscribes, opens `b`, reopens `a` larger, unsubscribes, closes `b`,
/// restarts and subscribes again,
/// Then the first subscribe reports `a` added, each change while listening is reported once
/// at once (`b` added, `a` resized with its old size), nothing goes out without a listener,
/// and the restart reports what changed meanwhile (`a` and `b` gone) exactly once; the live
/// list names every window's `placement`.
#[test]
fn placements_are_reported_once_across_listeners_and_restarts() {
    let app = App::clean();
    open(&app, "a", "small");
    assert_eq!(lifecycle(&app), vec![], "no listener: nothing emitted");
    let active = app.ok("get_active_widgets", json!({}));
    assert_eq!(active[0]["placement"], "a");

    assert_eq!(
        app.ok("sync_widget_lifecycle", json!({"listener": "add"})),
        1
    );
    assert_eq!(lifecycle(&app), vec![ev("added", "a", None)]);
    assert_eq!(
        app.ok("sync_widget_lifecycle", json!({})),
        0,
        "a wake finds nothing new"
    );

    open(&app, "b", "medium");
    assert_eq!(lifecycle(&app), vec![ev("added", "b", None)]);
    open(&app, "a", "large");
    assert_eq!(lifecycle(&app), vec![ev("resized", "a", Some("small"))]);

    assert_eq!(
        app.ok("sync_widget_lifecycle", json!({"listener": "remove"})),
        0
    );
    app.ok("close_widget_window", json!({"label": "b"}));
    assert_eq!(
        lifecycle(&app),
        vec![],
        "unsubscribed: nothing emitted or acked"
    );

    let app = app.restart();
    assert_eq!(
        app.ok("sync_widget_lifecycle", json!({})),
        0,
        "a wake without listener"
    );
    assert_eq!(
        app.ok("sync_widget_lifecycle", json!({"listener": "add"})),
        2
    );
    assert_eq!(
        lifecycle(&app),
        vec![ev("removed", "a", None), ev("removed", "b", None)]
    );
    assert_eq!(
        app.ok("sync_widget_lifecycle", json!({"listener": "add"})),
        0,
        "reported once"
    );

    // Windows: the Widgets Board provider lists its placements in the store; the tap
    // poller's tick notices them.
    #[cfg(target_os = "windows")]
    {
        app.ok(
            "set_items",
            json!({"key": "board_widgets", "value": r#"[{"widgetId":"clock","instance":"B1"}]"#}),
        );
        app.widget().poll_once();
        assert_eq!(lifecycle(&app), vec![ev("added", "B1", None)]);
    }
}
