//! Stories: the host→widget transports. The freshest-map pick (every platform); on macOS
//! the file transports the host and the WidgetKit extension share (App Group file, sandbox
//! container), driven through `macos_transport` with each test's own `StorePaths` (temp
//! dirs, no process env), so they run in parallel with everything else; the extension's
//! side is plain files (`common::macos`).

use tauri_plugin_widgets::store::{
    map_nonce, map_updated_at, now_ms, pick_freshest, touch_meta, touch_meta_above, DataMap,
    StoredValue, META_NONCE_KEY, META_UPDATED_AT_KEY,
};

/// Whether `map` carries at least one `config:{widgetId}` payload.
fn has_config(map: &DataMap) -> bool {
    map.keys().any(|k| k.starts_with("config:"))
}

/// A map holding `config:{widget}` at `nonce`.
fn map(nonce: u64, widget: &str) -> DataMap {
    let mut m = DataMap::new();
    m.insert(
        format!("config:{widget}"),
        crate::common::sv(r#"{"version":1}"#),
    );
    touch_meta_above(&mut m, nonce.saturating_sub(1));
    m
}

/// Given several transports holding copies of the map,
/// When the host writes (nonce + 1, updatedAt = now) and a reader picks the freshest,
/// Then the higher nonce wins whatever the maps hold, then the newer updatedAt, and a
/// full tie keeps the first; a write placed above a stale sibling's nonce wins again.
#[test]
fn freshest_map_wins() {
    let m = |tag: &str, config: bool, nonce: u64, ts: u64| {
        let mut d = DataMap::new();
        d.insert("tag".into(), crate::common::sv(tag));
        if config {
            d.insert("config:w".into(), crate::common::sv("{}"));
        }
        // 0.8.0 stores hold plain stamps: both forms read (ADR 0015).
        d.insert(
            META_NONCE_KEY.into(),
            StoredValue::from_stored(nonce.to_string()),
        );
        d.insert(
            META_UPDATED_AT_KEY.into(),
            crate::common::sv(&ts.to_string()),
        );
        d
    };
    let pick = |maps: Vec<DataMap>| crate::common::text(&pick_freshest(maps)["tag"]);

    // 1. A write: nonce + 1, updatedAt = now (Unix ms).
    let before = now_ms();
    assert!(before > 1_600_000_000_000, "now_ms is Unix ms");
    let mut live = m("live", true, 7, 0);
    touch_meta(&mut live);
    assert_eq!(map_nonce(&live), 8);
    assert!((before..=now_ms()).contains(&map_updated_at(&live)));
    assert_eq!(map_updated_at(&m("x", false, 0, 123)), 123);
    assert_eq!(
        (map_nonce(&DataMap::new()), map_updated_at(&DataMap::new())),
        (0, 0)
    );
    assert!(has_config(&live) && !has_config(&m("p", false, 0, 0)));

    // 2. Content does not count (ADR 0011 I2): a map without a config but with a higher
    //    nonce is the fresher one, in either order.
    let probe = m("probe", false, 99, 0);
    assert_eq!(pick(vec![probe.clone(), live.clone()]), "probe");
    assert_eq!(pick(vec![live.clone(), probe]), "probe");
    // 3. A stale sibling stuck at nonce 65: the next write goes above it and wins.
    let stale = m("stale", true, 65, 0);
    assert_eq!(pick(vec![live.clone(), stale.clone()]), "stale");
    touch_meta_above(&mut live, 65);
    assert_eq!(map_nonce(&live), 66);
    assert_eq!(pick(vec![stale, live]), "live");

    // 4. Same config axis: higher nonce wins whatever the order and timestamps.
    assert_eq!(pick(vec![m("a", false, 1, 9), m("b", false, 2, 0)]), "b");
    assert_eq!(pick(vec![m("a", true, 1, 9), m("b", true, 2, 0)]), "b");
    assert_eq!(pick(vec![m("a", false, 2, 0), m("b", false, 1, 9)]), "a");
    // 5. Equal nonce: newer updatedAt wins; a full tie keeps the first.
    assert_eq!(pick(vec![m("a", false, 2, 1), m("b", false, 2, 5)]), "b");
    assert_eq!(pick(vec![m("a", false, 2, 5), m("b", false, 2, 1)]), "a");
    assert_eq!(pick(vec![m("a", false, 2, 5), m("b", false, 2, 5)]), "a");
    assert!(pick_freshest(Vec::new()).is_empty());
    let picked = pick_freshest(vec![map(3, "old"), map(7, "new"), map(5, "mid")]);
    assert!(picked.contains_key("config:new"), "{picked:?}");
}

#[cfg(target_os = "macos")]
mod files {
    use super::*;
    use crate::common::macos::{config_json, config_map, on_disk, paths, write_file};
    use std::path::Path;
    use std::sync::Arc;
    use tauri_plugin_widgets::config::TransportKind;
    use tauri_plugin_widgets::macos_transport::{
        self as mt, app_group_transport, widget_container_transport,
    };
    use tauri_plugin_widgets::store::{
        config_key, encode_pending_actions, parse_pending_actions, WidgetActionEnvelope,
        PENDING_ACTIONS_KEY,
    };
    use tauri_plugin_widgets::transport::{
        build_driver, resolve_driver, Read, StorePaths, NAME_APPGROUP, NAME_CONTAINER,
    };
    use tauri_plugin_widgets::{Receipt, WidgetsPluginConfig};

    /// Given the plugin's paths (the environment the test harness set, the bundle id from
    /// tauri.conf) and a container driver on a temp root,
    /// When the host writes, a widget writes a receipt, a newer write follows, writers
    /// race, and the file gets corrupted,
    /// Then the config's bundle id beats the environment's, every read returns what is on
    /// disk, the receipt reads back, concurrent writers leave one whole map and no temp
    /// files, a missing file reads `Missing` and a corrupt one `Unreadable` (no map either
    /// way), and the next write recovers; appGroup fails
    /// loudly without a container and works with an App Group file.
    #[test]
    fn file_driver_write_read_concurrent_and_recovery() {
        // 1. The plugin's paths from the environment (a lookup here, not process env) +
        //    conf bundle id: the container root beats HOME, conf beats the env bundle,
        //    blank values count as unset; the UserDefaults suite stays the real one.
        let conf = WidgetsPluginConfig {
            extension_bundle_id: Some(" conf.widgetkit ".into()),
            ..Default::default()
        };
        let env = |vars: &'static [(&'static str, &'static str)]| {
            move |k: &str| {
                vars.iter()
                    .find(|(n, _)| *n == k)
                    .map(|(_, v)| v.to_string())
            }
        };
        let from_env = StorePaths::from_vars(
            &conf,
            env(&[
                ("HOME", "/home/u"),
                ("WIDGET_CONTAINER_ROOT", "/sandbox"),
                ("WIDGET_EXTENSION_BUNDLE", "env.widgetkit"),
                (
                    "WIDGET_APP_GROUP_DATA_FILE",
                    "/sandbox/group/widget_data.json",
                ),
            ]),
        );
        assert_eq!(
            from_env,
            StorePaths {
                container_root: "/sandbox".into(),
                extension_bundle: Some("conf.widgetkit".into()),
                app_group_file: Some("/sandbox/group/widget_data.json".into()),
                defaults_file: None,
                secrets_file: None,
                skip_fsync: false,
            }
        );
        let plain = StorePaths::from_vars(
            &Default::default(),
            env(&[
                ("HOME", "/home/u"),
                ("WIDGET_CONTAINER_ROOT", " "),
                ("WIDGET_EXTENSION_BUNDLE", "env.widgetkit"),
                ("WIDGET_APP_GROUP_DATA_FILE", ""),
            ]),
        );
        assert_eq!(plain.container_root, Path::new("/home/u"));
        assert_eq!(plain.extension_bundle.as_deref(), Some("env.widgetkit"));
        assert_eq!(plain.app_group_file, None);

        // 2. Explicit container driver on its own root.
        let tmp = tempfile::tempdir().unwrap();
        let p = paths(tmp.path(), "test.driver.widgetkit");
        let c = WidgetsPluginConfig {
            transport: Some(TransportKind::WidgetContainer),
            app_group: Some("group.test.driver".into()),
            ..Default::default()
        };
        let t = resolve_driver(&c, &p).unwrap();
        assert_eq!(t.name(), NAME_CONTAINER);
        assert!(t.available());
        let path = mt::sandbox_widget_data_path(&p, "group.test.driver");
        assert_eq!(
            path,
            tmp.path()
                .join("Library/Containers/test.driver.widgetkit/Data/widget_data.json")
        );
        assert!(t.read().is_none());
        assert!(matches!(t.read_checked(), Read::Missing));

        // 3. Write → read → receipt → newer write.
        let v1 = map(1, "w");
        t.write(&v1).unwrap();
        assert_eq!(t.read(), Some(v1.clone()));
        let r = Receipt {
            read_from: NAME_CONTAINER.into(),
            nonce: 1,
            ts: 5,
        };
        t.write_receipt(&r).unwrap();
        assert_eq!(t.read_receipt(), Some(r));
        let v2 = map(2, "w");
        t.write(&v2).unwrap();
        assert_eq!(map_nonce(&t.read().unwrap()), 2);

        // 4. Concurrent writers: one complete map, no temp leftovers, and a read returns
        //    the map on disk (not one a racing writer replaced).
        let writers: Vec<_> = (10..18u64)
            .map(|n| {
                let t = Arc::clone(&t);
                std::thread::spawn(move || {
                    for k in 0..5 {
                        t.write(&map(n * 10 + k, "w")).unwrap();
                    }
                })
            })
            .collect();
        writers.into_iter().for_each(|h| h.join().unwrap());
        let last = t.read().expect("whole map after concurrent writes");
        assert!((100..180).contains(&map_nonce(&last)), "{last:?}");
        assert_eq!(Some(last), on_disk(&path), "read is not what is on disk");
        let leftovers: Vec<_> = std::fs::read_dir(path.parent().unwrap())
            .unwrap()
            .flatten()
            .filter(|e| e.file_name().to_string_lossy().contains(".tmp."))
            .collect();
        assert!(leftovers.is_empty(), "{leftovers:?}");

        // 5. Corruption → nothing read → next write recovers.
        std::fs::write(&path, "{truncated").unwrap();
        assert!(t.read().is_none());
        assert!(matches!(t.read_checked(), Read::Unreadable(_)));
        t.write(&v1).unwrap();
        assert_eq!(t.read(), Some(v1));

        // 6. appGroup: loud error without a container (some macOS installs return one),
        //    a working file driver with an App Group file.
        let none = StorePaths {
            app_group_file: None,
            ..p.clone()
        };
        let missing = WidgetsPluginConfig {
            app_group: Some("group.test.missing".into()),
            ..Default::default()
        };
        if let Err(err) = build_driver(TransportKind::AppGroup, &missing, &none) {
            assert!(err.to_string().contains("App Group"), "{err}");
        }
        let ag = build_driver(TransportKind::AppGroup, &c, &p).unwrap();
        assert_eq!(ag.name(), NAME_APPGROUP);
        ag.write(&v2).unwrap();
        assert_eq!(
            on_disk(p.app_group_file.as_deref().unwrap()),
            Some(v2.clone())
        );
        assert_eq!(ag.read(), Some(v2));
    }

    /// Given the App Group file and the sandbox container of one group,
    /// When the host writes a config, a fresher copy lands in the sandbox, and the sandbox
    /// file gets corrupted,
    /// Then the freshest pick over the two transports returns the written config, then
    /// the fresher copy, then falls back to the App Group copy, and the next host write
    /// recovers.
    #[test]
    fn config_delivery_freshest_and_recovery() {
        const GROUP: &str = "group.test.app";
        const WIDGET: &str = "probe";
        let tmp = tempfile::tempdir().unwrap();
        let p = paths(tmp.path(), "test.app.widgetkit");
        let (ag, ct) = (
            app_group_transport(&p, GROUP).unwrap(),
            widget_container_transport(&p, GROUP),
        );
        let freshest = || {
            pick_freshest([&ag, &ct].iter().filter_map(|t| t.read()))
                .get(&config_key(WIDGET))
                .map(crate::common::text)
        };
        assert_eq!(freshest(), None);

        // 1. v1 on the App Group file.
        ag.write(&config_map(None, WIDGET, "v1")).unwrap();
        assert_eq!(freshest(), Some(config_json("v1")));
        // 2. The sandbox gets v2 with a higher nonce → it wins.
        let v2 = config_map(Some(99), WIDGET, "v2");
        ct.write(&v2).unwrap();
        assert_eq!(freshest(), Some(config_json("v2")), "higher nonce must win");
        // 3. Corrupt sandbox file → the App Group copy → a host rewrite recovers.
        let sandbox = mt::sandbox_widget_data_path(&p, GROUP);
        std::fs::write(&sandbox, "{\"__meta_nonce__\": ").unwrap();
        assert_eq!(freshest(), Some(config_json("v1")));
        ct.write(&v2).unwrap();
        assert_eq!(freshest(), Some(config_json("v2")));
    }

    /// Given the extension enqueued taps on the transports,
    /// When the host clears after a partial drain, and writes a config,
    /// Then the undrained tap survives the clear everywhere without a nonce bump, and the
    /// config write keeps a sibling's pending tap while wiping the sibling's stale config.
    #[test]
    fn action_queue_clear_and_merge() {
        let tmp = tempfile::tempdir().unwrap();

        // 1. Partial drain: only the drained tap is removed, on every file, nonce unchanged.
        {
            const GROUP: &str = "group.test.clear-pending";
            let p = paths(&tmp.path().join("clear"), "test.app.widgetkit");
            let drained = WidgetActionEnvelope::new("tap", Some("a".into()), "w", GROUP);
            let keep = WidgetActionEnvelope::new("tap", Some("b".into()), "w", GROUP);
            let mut map = DataMap::new();
            map.insert(
                PENDING_ACTIONS_KEY.into(),
                crate::common::sv(
                    &encode_pending_actions(&[drained.clone(), keep.clone()]).unwrap(),
                ),
            );
            map.insert(META_NONCE_KEY.into(), crate::common::sv("7"));
            let files = [
                p.app_group_file.clone().unwrap(),
                mt::sandbox_widget_data_path(&p, GROUP),
            ];
            for f in &files {
                write_file(f, &map);
            }

            mt::clear_pending_actions_everywhere(&p, GROUP, &[drained]);

            for f in &files {
                let m = on_disk(f).unwrap();
                let left = parse_pending_actions(
                    m.get(PENDING_ACTIONS_KEY)
                        .map(crate::common::text)
                        .as_deref(),
                );
                assert_eq!(left.len(), 1, "only undrained action remains");
                assert_eq!(left[0].payload.as_deref(), Some("b"));
                assert_eq!(map_nonce(&m), 7, "clear must not bump nonce");
            }
        }

        // 2. Host write: merge taps from siblings → wipe sibling leftovers → write live map.
        {
            const GROUP: &str = "group.test.clear-leftover";
            const WIDGET: &str = "probe";
            let p = paths(&tmp.path().join("leftover"), "test.app.widgetkit");
            let app_group_file = p.app_group_file.clone().unwrap();
            let mut stale = config_map(None, WIDGET, "v1");
            stale.insert(
                PENDING_ACTIONS_KEY.into(),
                encode_pending_actions(&[WidgetActionEnvelope::new(
                    "tap",
                    Some("1".into()),
                    WIDGET,
                    GROUP,
                )])
                .map(|q| crate::common::sv(&q))
                .unwrap(),
            );
            write_file(&app_group_file, &stale);

            let mut live = config_map(Some(50), WIDGET, "v2");
            mt::merge_pending_into_map(&p, &mut live, GROUP);
            mt::clear_sibling_transports(&p, GROUP, NAME_CONTAINER, &mut live);
            widget_container_transport(&p, GROUP).write(&live).unwrap();

            let pending = parse_pending_actions(
                live.get(PENDING_ACTIONS_KEY)
                    .map(crate::common::text)
                    .as_deref(),
            );
            assert_eq!(pending.len(), 1);
            assert_eq!(pending[0].payload.as_deref(), Some("1"));
            // App Group leftover must be empty (no stale config). Primary was not wiped.
            let wiped = on_disk(&app_group_file).unwrap_or_default();
            assert!(
                !has_config(&wiped),
                "clear_sibling must wipe non-primary config"
            );
            assert!(has_config(
                &on_disk(&mt::sandbox_widget_data_path(&p, GROUP)).unwrap()
            ));
        }
    }
}

/// Stories through the running app: the host's store against the native writer of
/// `model_store` (WidgetKit extension / Widgets Board provider).
#[cfg(any(target_os = "macos", target_os = "windows"))]
mod host {
    use crate::common::*;
    use crate::model_store::Ext;

    /// Given a running app that listens to taps (its first poll also did the start-up
    /// sweep of the sibling transports), and a tap the WidgetKit extension fanned out to
    /// every transport (App Group file, UserDefaults suite, container file),
    /// When the app polls, then polls again 30 s later (the next sibling sweep),
    /// Then the first poll returns the tap and no transport still holds a copy, the
    /// second poll returns nothing.
    #[cfg(target_os = "macos")]
    #[test]
    fn a_drained_tap_is_not_delivered_again_from_a_sibling() {
        use tauri_plugin_widgets::store::{parse_pending_actions, PENDING_ACTIONS_KEY};
        let app = App::clean();
        let ext = Ext::new();
        ext.reset();
        assert_eq!(app.ok("poll_pending_actions", json!({})), json!([]));

        ext.tap("once");
        let copies = || {
            let paths = crate::common::store_paths();
            tauri_plugin_widgets::macos_transport::all_transports(&paths, DEFAULT_GROUP)
                .iter()
                .filter_map(|t| t.read())
                .filter(|m| {
                    !parse_pending_actions(
                        m.get(PENDING_ACTIONS_KEY)
                            .map(crate::common::text)
                            .as_deref(),
                    )
                    .is_empty()
                })
                .count()
        };
        assert_eq!(copies(), 3);

        let got = app.ok("poll_pending_actions", json!({}));
        assert_eq!(got.as_array().map(Vec::len), Some(1), "{got}");
        assert_eq!(got[0]["payload"], json!("once"));
        assert_eq!(copies(), 0, "a sibling still holds the drained tap");

        tauri_plugin_widgets::test_support::store::expire_sweeps(app.app.handle());
        assert_eq!(app.ok("poll_pending_actions", json!({})), json!([]));
    }

    /// Given an app whose tauri.conf still says `transport: "auto"` (removed in ADR 0012:
    /// it probed every channel at start-up and never got an answer),
    /// When it starts and stores a key,
    /// Then it runs on the platform default (the extension's container file) and no
    /// transport holds a probe map.
    #[cfg(target_os = "macos")]
    #[test]
    fn auto_is_the_default_transport_and_probes_nothing() {
        use crate::common::macos::on_disk;
        use tauri_plugin_widgets::macos_transport::{all_transports, sandbox_widget_data_path};
        let app = App::clean_with_plugin_config(json!({"transport": "auto"}));
        app.ok("set_items", json!({"key": "k", "value": "v"}));
        app.widget().flush_store();
        let paths = store_paths();
        let container = on_disk(&sandbox_widget_data_path(&paths, DEFAULT_GROUP)).unwrap();
        assert_eq!(
            container.get("k").map(crate::common::text).as_deref(),
            Some("v")
        );
        let probed: Vec<_> = all_transports(&paths, DEFAULT_GROUP)
            .iter()
            .filter(|t| t.read().is_some_and(|m| m.contains_key("__probe__")))
            .map(|t| t.name())
            .collect();
        assert!(probed.is_empty(), "probe map on {probed:?}");
    }

    /// Given the Widgets Board provider listed one placed widget before the host first
    /// read the store, and listed a second one after,
    /// When the host writes a key,
    /// Then the store keeps the provider's newer list next to both host keys, and the host
    /// reads that list.
    #[cfg(target_os = "windows")]
    #[test]
    fn host_write_keeps_the_providers_newer_board_list() {
        use tauri_plugin_widgets::store::BOARD_WIDGETS_KEY;
        let app = App::clean();
        let ext = Ext::new();
        let one = r#"[{"widgetId":"w","instance":"x"}]"#;
        let two = r#"[{"widgetId":"w","instance":"x"},{"widgetId":"w","instance":"y"}]"#;
        ext.set(BOARD_WIDGETS_KEY, one);
        app.ok("set_items", json!({"key": "a", "value": "1"}));
        ext.set(BOARD_WIDGETS_KEY, two);
        app.ok("set_items", json!({"key": "b", "value": "2"}));

        let disk = ext.read();
        assert_eq!(
            disk.get(BOARD_WIDGETS_KEY)
                .map(crate::common::text)
                .as_deref(),
            Some(two)
        );
        assert_eq!(disk.get("a").map(crate::common::text).as_deref(), Some("1"));
        assert_eq!(disk.get("b").map(crate::common::text).as_deref(), Some("2"));
        assert_eq!(
            app.ok("get_items", json!({"key": BOARD_WIDGETS_KEY})),
            json!(two)
        );
    }
}
