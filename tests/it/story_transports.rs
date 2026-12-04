//! Stories: the host→widget transports. The `auto` probe and the freshest-map pick over
//! in-memory fakes (every platform); on macOS the file transports the host and the
//! WidgetKit extension share (App Group file, sandbox container), driven through
//! `macos_transport` with each test's own `StorePaths` (temp dirs, no process env), so
//! they run in parallel with everything else.

use std::sync::Arc;

use tauri_plugin_widgets::store::{
    map_has_config, map_nonce, map_updated_at, now_ms, pick_freshest, touch_meta, touch_meta_above,
    DataMap, META_NONCE_KEY, META_UPDATED_AT_KEY,
};
use tauri_plugin_widgets::transport::{
    pick_freshest_maps, probe_among, FakeTransport, NAME_APPGROUP, NAME_CONTAINER, NAME_DEFAULTS,
};
use tauri_plugin_widgets::{Receipt, Transport};

/// A map holding `config:{widget}` at `nonce`.
fn map(nonce: u64, widget: &str) -> DataMap {
    let mut m = DataMap::new();
    m.insert(format!("config:{widget}"), r#"{"version":1}"#.into());
    touch_meta_above(&mut m, nonce.saturating_sub(1));
    m
}

fn dyns(fakes: &[&Arc<FakeTransport>]) -> Vec<Arc<dyn Transport>> {
    fakes
        .iter()
        .map(|f| Arc::clone(f) as Arc<dyn Transport>)
        .collect()
}

/// Given several transports holding copies of the map,
/// When the host writes (nonce + 1, updatedAt = now) and a reader picks the freshest,
/// Then the higher nonce wins whatever the maps hold, then the newer updatedAt, and a
/// full tie keeps the first; a write placed above a stale sibling's nonce wins again.
#[test]
fn freshest_map_wins() {
    let m = |tag: &str, config: bool, nonce: u64, ts: u64| {
        let mut d = DataMap::new();
        d.insert("tag".into(), tag.into());
        if config {
            d.insert("config:w".into(), "{}".into());
        }
        d.insert(META_NONCE_KEY.into(), nonce.to_string());
        d.insert(META_UPDATED_AT_KEY.into(), ts.to_string());
        d
    };
    let pick = |maps: Vec<DataMap>| pick_freshest(maps)["tag"].clone();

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
    assert!(map_has_config(&live) && !map_has_config(&m("p", false, 0, 0)));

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
    let picked = pick_freshest_maps(vec![map(3, "old"), map(7, "new"), map(5, "mid")]);
    assert!(picked.contains_key("config:new"), "{picked:?}");
}

/// Given the `auto` transport and candidate channels (fakes),
/// When the host probes,
/// Then every available candidate gets one probe map built on the freshest existing map
/// (its config and taps survive) with a nonce above every map and receipt; the channel
/// whose widget acks that nonce is latched; a receipt from before the probe or naming
/// another channel does not count, so the container is the fallback; an unavailable
/// candidate is not written; without an ack and without a container the probe fails.
#[test]
fn auto_probe_latches_the_acked_channel_else_the_container() {
    let ack = |from: &str, nonce: u64| Receipt {
        read_from: from.into(),
        nonce,
        ts: now_ms(),
    };

    // 1. The App Group widget acks the probe → appgroup; the probe kept the live map.
    let (ag, ud, ct) = (
        FakeTransport::new(NAME_APPGROUP),
        FakeTransport::new(NAME_DEFAULTS),
        FakeTransport::new(NAME_CONTAINER),
    );
    ct.write(&map(9, "live")).unwrap();
    ud.plant_receipt(ack(NAME_DEFAULTS, 12));
    ag.ack_writes(true);
    let latched = probe_among(dyns(&[&ag, &ud, &ct])).unwrap();
    assert_eq!(latched.name(), NAME_APPGROUP);
    assert_eq!(
        (ag.write_count(), ud.write_count(), ct.write_count()),
        (1, 1, 2)
    );
    let probe = ag.read().unwrap();
    assert_eq!(probe.get("__probe__").map(String::as_str), Some("1"));
    assert!(probe.contains_key("config:live"), "{probe:?}");
    assert_eq!(
        map_nonce(&probe),
        13,
        "above the map (9) and every receipt (12)"
    );
    assert_eq!(ud.read(), Some(probe.clone()));

    // 2. Receipts from before the probe (even a matching name and a high nonce) or
    //    naming another channel → container; an unavailable candidate is skipped.
    for planted in [ack(NAME_APPGROUP, 40), ack(NAME_CONTAINER, 1)] {
        let (ag, ct) = (
            FakeTransport::new(NAME_APPGROUP),
            FakeTransport::new(NAME_CONTAINER),
        );
        ag.plant_receipt(planted.clone());
        let off = FakeTransport::new(NAME_DEFAULTS);
        off.set_available(false);
        let latched = probe_among(dyns(&[&ag, &off, &ct])).unwrap();
        assert_eq!(latched.name(), NAME_CONTAINER, "{planted:?}");
        assert_eq!(off.write_count(), 0);
        assert!(!off.available() && ag.available());
    }
    // 3. No ack and no container candidate.
    let ag = FakeTransport::new(NAME_APPGROUP);
    assert!(probe_among(dyns(&[&ag])).is_err());
}

#[cfg(target_os = "macos")]
mod files {
    use super::*;
    use std::path::Path;
    use tauri_plugin_widgets::config::TransportKind;
    use tauri_plugin_widgets::macos_transport::{
        self as mt, enqueue_action_like_extension, get_config_freshest, map_with_nonce,
        poll_pending_actions_files, put_config_in_map, write_map_file, write_sandbox_map,
    };
    use tauri_plugin_widgets::models::WidgetConfig;
    use tauri_plugin_widgets::store::{
        encode_pending_actions, parse_pending_actions, WidgetActionEnvelope, PENDING_ACTIONS_KEY,
    };
    use tauri_plugin_widgets::transport::{build_driver, resolve_driver, StorePaths};
    use tauri_plugin_widgets::WidgetsPluginConfig;

    fn cfg_text(text: &str) -> WidgetConfig {
        serde_json::from_value(serde_json::json!({
            "version": 1,
            "small": { "type": "text", "content": text }
        }))
        .unwrap()
    }

    fn content(cfg: &WidgetConfig) -> String {
        serde_json::to_string(cfg).unwrap()
    }

    /// Paths under `root`: the sandbox container of `bundle`, App Group file in `appgroup/`.
    fn paths(root: &Path, bundle: &str) -> StorePaths {
        StorePaths {
            container_root: root.to_path_buf(),
            extension_bundle: Some(bundle.into()),
            app_group_file: Some(root.join("appgroup/widget_data.json")),
            defaults_file: Some(root.join("defaults/widget_data.json")),
            secrets_file: None,
            skip_fsync: true,
        }
    }

    /// What the file holds, parsed from disk (no read cache).
    fn on_disk(path: &Path) -> Option<DataMap> {
        serde_json::from_str(&std::fs::read_to_string(path).ok()?).ok()
    }

    /// Given the plugin's paths (the environment the test harness set, the bundle id from
    /// tauri.conf) and a container driver on a temp root,
    /// When the host writes, a widget writes a receipt, a newer write follows, writers
    /// race, and the file gets corrupted,
    /// Then the config's bundle id beats the environment's, every read returns what is on
    /// disk, the receipt reads back, concurrent writers leave one whole map and no temp
    /// files, a corrupt file reads as nothing and the next write recovers; appGroup fails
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
    /// When the host writes a config, a fresher copy lands in the sandbox, writers race,
    /// and the sandbox file gets corrupted,
    /// Then reads return the written config, then the freshest copy, then a whole freshest
    /// map, then fall back to the App Group copy, and the next host write recovers.
    #[test]
    fn config_delivery_write_read_concurrent_recovery() {
        const GROUP: &str = "group.test.app";
        const WIDGET: &str = "probe";
        let tmp = tempfile::tempdir().unwrap();
        let p = Arc::new(paths(tmp.path(), "test.app.widgetkit"));
        let app_group_file = p.app_group_file.clone().unwrap();
        assert!(get_config_freshest(&p, GROUP, WIDGET, [])
            .unwrap()
            .is_none());

        // 1. Write v1 on the App Group file → read back.
        let mut map_a = DataMap::new();
        put_config_in_map(&mut map_a, WIDGET, &cfg_text("v1")).unwrap();
        write_map_file(&app_group_file, &map_a).unwrap();
        let got = get_config_freshest(&p, GROUP, WIDGET, []).unwrap().unwrap();
        assert_eq!(content(&got), content(&cfg_text("v1")));

        // 2. Sandbox gets v2 with a higher nonce → it wins.
        let map_b = map_with_nonce(99, WIDGET, &cfg_text("v2")).unwrap();
        write_sandbox_map(&p, GROUP, &map_b).unwrap();
        let got = get_config_freshest(&p, GROUP, WIDGET, []).unwrap().unwrap();
        assert_eq!(
            content(&got),
            content(&cfg_text("v2")),
            "higher nonce must win"
        );

        // 3. Concurrent writers on the sandbox file: never a torn file, the result is one
        //    of the written maps, and the freshest pick still sees a config.
        let handles: Vec<_> = (0..8u64)
            .map(|t| {
                let p = Arc::clone(&p);
                std::thread::spawn(move || {
                    for k in 0..10 {
                        let m = map_with_nonce(100 + t * 10 + k, WIDGET, &cfg_text("v2")).unwrap();
                        write_sandbox_map(&p, GROUP, &m).unwrap();
                    }
                })
            })
            .collect();
        handles.into_iter().for_each(|h| h.join().unwrap());
        let sandbox = mt::sandbox_widget_data_path(&p, GROUP);
        let last = mt::read_map_file(&sandbox).expect("whole map after concurrent writes");
        assert!((100..180).contains(&map_nonce(&last)), "{last:?}");
        assert_eq!(Some(last), on_disk(&sandbox), "read is not what is on disk");
        let got = get_config_freshest(&p, GROUP, WIDGET, []).unwrap().unwrap();
        assert_eq!(content(&got), content(&cfg_text("v2")));

        // 4. Corrupt sandbox file → the App Group copy is used → a host rewrite recovers.
        std::fs::write(&sandbox, "{\"__meta_nonce__\": ").unwrap();
        let got = get_config_freshest(&p, GROUP, WIDGET, []).unwrap().unwrap();
        assert_eq!(content(&got), content(&cfg_text("v1")));
        write_sandbox_map(&p, GROUP, &map_b).unwrap();
        let got = get_config_freshest(&p, GROUP, WIDGET, []).unwrap().unwrap();
        assert_eq!(content(&got), content(&cfg_text("v2")));
    }

    /// Given the extension enqueued taps on the transports,
    /// When the host polls, clears after a partial drain, and writes a config,
    /// Then each tap is polled once (queue cleared), the undrained tap survives the clear
    /// everywhere without a nonce bump, and the config write keeps a sibling's pending tap
    /// while wiping the sibling's stale config.
    #[test]
    fn action_queue_enqueue_poll_clear_merge() {
        let tmp = tempfile::tempdir().unwrap();

        // 1. Enqueue → poll → empty on the second poll.
        {
            const GROUP: &str = "group.test.app";
            let p = StorePaths {
                app_group_file: None,
                ..paths(&tmp.path().join("poll"), "test.app.widgetkit")
            };
            enqueue_action_like_extension(&p, "toggle", Some("true"), "probe", GROUP).unwrap();
            let got = poll_pending_actions_files(&p, GROUP).unwrap();
            assert_eq!(got.len(), 1);
            assert_eq!(got[0].action, "toggle");
            assert_eq!(got[0].payload.as_deref(), Some("true"));
            assert!(
                poll_pending_actions_files(&p, GROUP).unwrap().is_empty(),
                "queue was not cleared"
            );
        }

        // 2. Partial drain: only the drained tap is removed, on every file, nonce unchanged.
        {
            const GROUP: &str = "group.test.clear-pending";
            let p = paths(&tmp.path().join("clear"), "test.app.widgetkit");
            let drained = WidgetActionEnvelope::new("tap", Some("a".into()), "w", GROUP);
            let keep = WidgetActionEnvelope::new("tap", Some("b".into()), "w", GROUP);
            let mut map = DataMap::new();
            map.insert(
                PENDING_ACTIONS_KEY.into(),
                encode_pending_actions(&[drained.clone(), keep.clone()]).unwrap(),
            );
            map.insert(META_NONCE_KEY.into(), "7".into());
            write_map_file(p.app_group_file.as_deref().unwrap(), &map).unwrap();
            write_sandbox_map(&p, GROUP, &map).unwrap();

            mt::clear_pending_actions_everywhere(&p, GROUP, &[drained]);

            let maps = mt::read_file_transports(&p, GROUP);
            assert_eq!(maps.len(), 2);
            for m in maps {
                let left = parse_pending_actions(m.get(PENDING_ACTIONS_KEY).map(|s| s.as_str()));
                assert_eq!(left.len(), 1, "only undrained action remains");
                assert_eq!(left[0].payload.as_deref(), Some("b"));
                assert_eq!(map_nonce(&m), 7, "clear must not bump nonce");
            }
        }

        // 3. Host write: merge taps from siblings → wipe sibling leftovers → write live map.
        {
            const GROUP: &str = "group.test.clear-leftover";
            const WIDGET: &str = "probe";
            let p = paths(&tmp.path().join("leftover"), "test.app.widgetkit");
            let app_group_file = p.app_group_file.clone().unwrap();
            let mut stale = DataMap::new();
            put_config_in_map(&mut stale, WIDGET, &cfg_text("v1")).unwrap();
            stale.insert(
                PENDING_ACTIONS_KEY.into(),
                encode_pending_actions(&[WidgetActionEnvelope::new(
                    "tap",
                    Some("1".into()),
                    WIDGET,
                    GROUP,
                )])
                .unwrap(),
            );
            write_map_file(&app_group_file, &stale).unwrap();

            let mut live = map_with_nonce(50, WIDGET, &cfg_text("v2")).unwrap();
            mt::merge_pending_into_map(&p, &mut live, GROUP);
            mt::clear_sibling_transports(&p, GROUP, NAME_CONTAINER, &mut live);
            write_sandbox_map(&p, GROUP, &live).unwrap();

            let pending = parse_pending_actions(live.get(PENDING_ACTIONS_KEY).map(|s| s.as_str()));
            assert_eq!(pending.len(), 1);
            assert_eq!(pending[0].payload.as_deref(), Some("1"));
            // App Group leftover must be empty (no stale config). Primary was not wiped.
            let wiped = on_disk(&app_group_file).unwrap_or_default();
            assert!(
                !map_has_config(&wiped),
                "clear_sibling must wipe non-primary config"
            );
            assert!(map_has_config(
                &mt::read_map_file(&mt::sandbox_widget_data_path(&p, GROUP)).unwrap()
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
        use crate::common::island::{Clock, ACTION_TICK};
        use tauri_plugin_widgets::store::{parse_pending_actions, PENDING_ACTIONS_KEY};
        let app = App::clean();
        let ext = Ext::new();
        ext.reset();
        let clock = Clock::install(&app);
        clock.wait_park(0, ACTION_TICK);
        assert_eq!(app.ok("poll_pending_actions", json!({})), json!([]));

        ext.tap("once");
        let copies = || {
            let paths = crate::common::store_paths();
            tauri_plugin_widgets::macos_transport::all_transports(&paths, DEFAULT_GROUP)
                .iter()
                .filter_map(|t| t.read())
                .filter(|m| {
                    !parse_pending_actions(m.get(PENDING_ACTIONS_KEY).map(String::as_str))
                        .is_empty()
                })
                .count()
        };
        assert_eq!(copies(), 3);

        let got = app.ok("poll_pending_actions", json!({}));
        assert_eq!(got.as_array().map(Vec::len), Some(1), "{got}");
        assert_eq!(got[0]["payload"], json!("once"));
        assert_eq!(copies(), 0, "a sibling still holds the drained tap");

        app.widget().expire_sweeps();
        assert_eq!(app.ok("poll_pending_actions", json!({})), json!([]));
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
        assert_eq!(disk.get(BOARD_WIDGETS_KEY).map(String::as_str), Some(two));
        assert_eq!(disk.get("a").map(String::as_str), Some("1"));
        assert_eq!(disk.get("b").map(String::as_str), Some("2"));
        assert_eq!(
            app.ok("get_items", json!({"key": BOARD_WIDGETS_KEY})),
            json!(two)
        );
    }
}
