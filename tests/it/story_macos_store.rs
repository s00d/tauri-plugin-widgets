//! Stories: the macOS App Group store shared with the WidgetKit extension.
#![cfg(target_os = "macos")]

use crate::common::*;

/// Given the store paths of an App Group build and of a `widgetContainer` build without
/// an App Group container,
/// When either side locks the store for a change,
/// Then both take `widget_data.json.lock` next to the shared data file: the App Group
/// file's, else the extension container file's (never no lock at all).
#[test]
fn both_sides_lock_the_shared_data_file() {
    use tauri_plugin_widgets::macos_transport::{
        app_group_transport, sandbox_widget_data_path, store_lock_path,
    };
    use tauri_plugin_widgets::transport::StorePaths;
    const GROUP: &str = "group.test.lock";
    let tmp = tempfile::tempdir().unwrap();
    let lock_of = |p: &std::path::Path| std::path::PathBuf::from(format!("{}.lock", p.display()));
    let app_group = StorePaths {
        container_root: tmp.path().to_path_buf(),
        extension_bundle: Some("test.lock.widgetkit".into()),
        app_group_file: Some(tmp.path().join("ag/widget_data.json")),
        defaults_file: None,
        secrets_file: None,
        skip_fsync: false,
    };
    assert_eq!(
        store_lock_path(&app_group, GROUP),
        lock_of(&tmp.path().join("ag/widget_data.json"))
    );

    let container = StorePaths {
        app_group_file: None,
        ..app_group
    };
    let lock = store_lock_path(&container, GROUP);
    if app_group_transport(&container, GROUP).is_err() {
        // No App Group container on this machine: the extension container file.
        assert_eq!(lock, lock_of(&sandbox_widget_data_path(&container, GROUP)));
    } else {
        // macOS hands out a container for any group here: its data file.
        assert!(lock.ends_with("widget_data.json.lock"), "{lock:?}");
    }
}

/// Given the host wrote a key and reloaded WidgetKit (its files hold the write), and the
/// widget extension then wrote `state:` after a `set` tap straight into the store files
/// (fan-out, higher nonce, like `applyStatePatch`),
/// When the host writes another key from its cached map,
/// Then the extension's state survives next to both host keys, and reads see it.
#[test]
fn host_write_keeps_extension_state() {
    let app = App::new();
    app.ok("set_items", json!({ "key": "story.before", "value": "1" }));
    // Host writes reach the files from a writer thread; a reload waits for them (WidgetKit
    // reads the files).
    app.ok("reload_all_timelines", json!({}));

    let files = store_files(sandbox());
    // Stored values are envelopes (ADR 0015); read them as the extension does.
    let plain = |v: &Value| {
        v.as_str().map(|s| {
            tauri_plugin_widgets::codec::text(
                s,
                tauri_plugin_widgets::codec::MAX_STORED_VALUE_BYTES,
            )
            .unwrap()
            .into_owned()
        })
    };
    let nonce_of = |m: &serde_json::Map<String, Value>| {
        m.get("__meta_nonce__")
            .and_then(plain)
            .and_then(|n| n.parse::<u64>().ok())
            .unwrap_or(0)
    };
    let mut map = files
        .iter()
        .filter_map(|f| std::fs::read_to_string(f).ok())
        .filter_map(|s| serde_json::from_str::<serde_json::Map<String, Value>>(&s).ok())
        .max_by_key(|m| nonce_of(m))
        .expect("host wrote a store file");
    assert_eq!(
        map.get("story.before").and_then(plain).as_deref(),
        Some("1")
    );
    let nonce = nonce_of(&map);
    map.insert("state:ext".into(), json!(r#"{"done":true}"#));
    map.insert("__meta_nonce__".into(), json!((nonce + 100).to_string()));
    for f in &files {
        std::fs::write(f, serde_json::to_string(&map).unwrap()).unwrap();
    }

    app.ok("set_items", json!({ "key": "story.after", "value": "2" }));

    assert_eq!(
        app.ok("get_widget_state", json!({ "widgetId": "ext" })),
        json!({ "done": true })
    );
    assert_eq!(
        app.ok("get_items", json!({ "key": "story.before" })),
        json!("1")
    );
    assert_eq!(
        app.ok("get_items", json!({ "key": "story.after" })),
        json!("2")
    );
}

/// Given a running app (its store writes reach the files from a writer thread),
/// When it sets a widget config (which reloads WidgetKit) and then reloads all timelines,
/// Then every reload happens when the store file already holds the config, the explicit
/// reload included (WidgetKit reads the file the moment it reloads);
/// When a Rust `widget-reload` listener reloads again from inside a reload,
/// Then nothing deadlocks and both reloads run (the outer one waits only for what was
/// queued before it, so the inner one may finish after it returns).
#[test]
fn every_reload_comes_after_the_writes_before_it() {
    use std::sync::{Arc, Mutex};
    use tauri::Listener;
    use tauri_plugin_widgets::macos_transport::sandbox_widget_data_path;
    let app = App::clean();
    let file = sandbox_widget_data_path(&store_paths(), DEFAULT_GROUP);
    let seen = Arc::new(Mutex::new(Vec::new()));
    let log = seen.clone();
    app.app.listen_any("widget-reload", move |_| {
        let has = crate::common::macos::on_disk(&file).is_some_and(|m| m.contains_key("config:w"));
        log.lock().unwrap().push(has);
    });
    let config = json!({"version": 1, "small": {"type": "text", "content": "hi"}});
    app.ok(
        "set_widget_config",
        json!({"config": config, "widgetId": "w"}),
    );
    app.ok("reload_all_timelines", json!({}));
    let seen = seen.lock().unwrap().clone();
    assert!(!seen.is_empty(), "no reload");
    assert!(
        seen.iter().all(|has| *has),
        "reloads before the write: {seen:?}"
    );

    // A Rust listener that reloads again from inside a reload: it only queues (no deadlock
    // on the writer thread), and that reload runs too.
    use std::sync::atomic::{AtomicUsize, Ordering};
    use std::sync::mpsc::channel;
    let runs = Arc::new(AtomicUsize::new(0));
    let (ran, reloads) = channel();
    let ran = Mutex::new(ran);
    let (handle, count) = (app.app.handle().clone(), runs.clone());
    app.app.listen_any("widget-reload", move |_| {
        use tauri::Manager;
        let run = count.fetch_add(1, Ordering::SeqCst);
        if run == 0 {
            let w = handle.state::<tauri_plugin_widgets::Widget<tauri::test::MockRuntime>>();
            w.reload_all_timelines().unwrap();
        }
        let _ = ran.lock().unwrap().send(run);
    });
    app.ok("reload_all_timelines", json!({}));
    let wait = || {
        reloads
            .recv_timeout(std::time::Duration::from_secs(10))
            .expect("no reload")
    };
    let mut got = [wait(), wait()];
    got.sort();
    assert_eq!(got, [0, 1]);
    app.widget().flush_store();
    assert_eq!(runs.load(Ordering::SeqCst), 2, "no third reload");
}

/// Given the writer thread that persists host writes in the background,
/// When the app stores a new value and reads it back at once, many times over,
/// Then every read returns the value just stored: a read never falls between the
/// writer's file write and the moment the write leaves the pending overlay.
#[test]
fn a_read_right_after_a_write_sees_it() {
    let app = App::clean();
    for i in 0..3000 {
        let v = format!("v{i}");
        app.ok("set_items", serde_json::json!({"key": "k", "value": v}));
        assert_eq!(
            app.ok("get_items", serde_json::json!({"key": "k"})),
            serde_json::json!(v),
            "read {i}"
        );
    }
}

/// Given a widget with a `source` (the WidgetKit extension caches the response in its own
/// container, out of the host's reach), and a Rust `widget-reload` listener that reads the
/// shared store file,
/// When the app calls `refreshWidgetSource("w", "p1")`,
/// Then it starts a fetch, and every reload it runs finds `source-due:w#p1` = the refresh
/// time already on disk (the extension refetches a response older than that, as a refresh
/// tap marks it due on iOS);
/// When it calls again within 60 s,
/// Then it is throttled: no new stamp, no reload.
#[test]
fn a_source_refresh_makes_the_extension_cache_due() {
    use std::sync::{Arc, Mutex};
    use tauri::Listener;
    use tauri_plugin_widgets::clock::Clock as _;
    use tauri_plugin_widgets::macos_transport::sandbox_widget_data_path;
    let app = App::clean();
    let api = crate::common::source::SourceServer::start();
    let cfg = json!({
        "source": {"url": api.url("/w"), "headers": {"Accept": "application/json"}, "refreshMinutes": 15},
        "small": {"type": "text", "content": "{{data.temp}}"}
    });
    app.ok("set_widget_config", json!({"config": cfg, "widgetId": "w"}));
    app.widget().flush_store();

    let file = sandbox_widget_data_path(&store_paths(), DEFAULT_GROUP);
    let seen = Arc::new(Mutex::new(Vec::new()));
    let log = seen.clone();
    app.app.listen_any("widget-reload", move |_| {
        let due = crate::common::macos::on_disk(&file)
            .and_then(|m| m.get("source-due:w#p1").map(crate::common::text));
        log.lock().unwrap().push(due);
    });
    let now = app.clock.now_ms().to_string();
    let refresh = || {
        app.ok(
            "refresh_widget_source",
            json!({"widgetId": "w", "instance": "p1"}),
        )
    };
    assert_eq!(refresh(), "started");
    assert_eq!(api.next().path, "/w");
    let reloads = seen.lock().unwrap().clone();
    assert!(!reloads.is_empty(), "no reload");
    assert!(
        reloads.iter().all(|d| d.as_deref() == Some(now.as_str())),
        "{reloads:?}"
    );

    assert_eq!(refresh(), "throttled");
    app.widget().flush_store();
    assert_eq!(
        seen.lock().unwrap().len(),
        reloads.len(),
        "a throttled refresh reloaded"
    );
    assert_eq!(
        app.ok("get_items", json!({"key": "source-due:w#p1"})),
        json!(now)
    );
}

/// Given widget `w` and its placement `w#p1` whose `source` headers name secret `api_token`,
/// widget `other` whose source names none, and a Rust `widget-reload` listener that reads the
/// shared store file (no window shows any of them: only the WidgetKit extension draws them),
/// When the app stores the secret,
/// Then every reload it runs finds `source-due:w` and `source-due:w#p1` = now on disk, and
/// `other` gets no stamp (the extension refetches only the sources the change touches);
/// When the app deletes the secret a minute later,
/// Then both stamps move to the new time (the extension refetches and reports
/// `secret-missing`).
#[test]
fn a_secret_change_makes_the_extension_caches_due() {
    use std::sync::{Arc, Mutex};
    use tauri::Listener;
    use tauri_plugin_widgets::clock::Clock as _;
    use tauri_plugin_widgets::macos_transport::sandbox_widget_data_path;
    let app = App::clean_with_plugin_config(json!({"secretHosts": ["api.example.com"]}));
    let clock = crate::common::island::Clock::install(&app);
    let with = |auth: &str| {
        json!({
            "source": {"url": "https://api.example.com/w", "headers": {"Authorization": auth}},
            "small": {"type": "text", "content": "{{data.temp}}"}
        })
    };
    let secret = with("Bearer {{secret.api_token}}");
    app.ok(
        "set_widget_config",
        json!({"config": secret, "widgetId": "w"}),
    );
    app.ok(
        "set_widget_config",
        json!({"config": secret, "widgetId": "w", "instance": "p1"}),
    );
    app.ok(
        "set_widget_config",
        json!({"config": with("Bearer plain"), "widgetId": "other"}),
    );
    app.widget().flush_store();

    let file = sandbox_widget_data_path(&store_paths(), DEFAULT_GROUP);
    let seen = Arc::new(Mutex::new(Vec::new()));
    let log = seen.clone();
    app.app.listen_any("widget-reload", move |_| {
        let map = crate::common::macos::on_disk(&file).unwrap_or_default();
        let due = |k: &str| map.get(k).map(crate::common::text);
        log.lock()
            .unwrap()
            .push((due("source-due:w"), due("source-due:w#p1")));
    });
    let stamped = |now: &str| {
        let reloads = std::mem::take(&mut *seen.lock().unwrap());
        assert!(!reloads.is_empty(), "no reload");
        let want = (Some(now.to_string()), Some(now.to_string()));
        assert!(reloads.iter().all(|r| *r == want), "{reloads:?}");
        assert_eq!(
            app.ok("get_items", json!({"key": "source-due:other"})),
            Value::Null
        );
    };

    let now = app.clock.now_ms().to_string();
    app.ok(
        "set_widget_secret",
        json!({"name": "api_token", "value": "test-value-due"}),
    );
    stamped(&now);

    clock.advance(Duration::from_secs(60));
    let now = app.clock.now_ms().to_string();
    assert_eq!(
        app.ok("delete_widget_secret", json!({"name": "api_token"})),
        json!(true)
    );
    stamped(&now);
}
