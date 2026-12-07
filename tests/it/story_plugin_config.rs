//! Stories: `plugins.widgets` in tauri.conf → the app starts or refuses → defaults →
//! effective transport (conf vs `WIDGET_TRANSPORT`) → the driver it can build.
#![cfg(not(any(target_os = "android", target_os = "ios")))]

use serde_json::{json, Value};
use tauri::test::{mock_builder, mock_context, noop_assets};
use tauri_plugin_widgets::config::effective_transport_with;
use tauri_plugin_widgets::transport::{build_driver, resolve_driver, validate_mobile_transport};
use tauri_plugin_widgets::{TransportKind, WidgetsPluginConfig};

const KINDS: [TransportKind; 3] = [
    TransportKind::AppGroup,
    TransportKind::UserDefaults,
    TransportKind::WidgetContainer,
];

/// `plugins.widgets` as Tauri hands it to the plugin.
fn conf(v: Value) -> Result<WidgetsPluginConfig, serde_json::Error> {
    serde_json::from_value(v)
}

/// A mock app whose tauri.conf carries `plugins.widgets = widgets`; `Err` when it does not
/// start. Only used for configs that must be refused: a started app would run the
/// plugin (store driver, action poller) next to the IPC tests' app.
fn start_app(widgets: Value) -> Result<(), String> {
    let mut ctx = mock_context(noop_assets());
    ctx.config_mut().plugins.0.insert("widgets".into(), widgets);
    mock_builder()
        .plugin(tauri_plugin_widgets::init_with_store_paths_and_shell(
            crate::common::store_paths(),
            Box::new(tauri_plugin_widgets::surfaces::NoShell),
        ))
        .build(ctx)
        .map(drop)
        .map_err(|e| e.to_string())
}

/// Given a `transport` in tauri.conf,
/// When the app reads it (each conf spelling; anything else),
/// Then the three camelCase spellings are the three kinds and print back the same; the
/// removed `auto` reads as unset with a warning; an unknown spelling or a wrong type stops
/// the app at startup; the default kind is the one used when nothing is set.
/// `WIDGET_TRANSPORT` is looser: case, `_` / `-`, short aliases and surrounding blanks,
/// but no inner blanks, fuzzy matches or `auto`.
#[test]
fn transport_spellings_in_conf_and_env() {
    // 1. Conf: camelCase only, and `as_str` is that spelling.
    for kind in KINDS {
        let c = conf(json!({ "transport": kind.as_str() })).unwrap();
        assert_eq!(c.transport, Some(kind));
        assert_eq!(TransportKind::parse(kind.as_str()), Some(kind));
    }
    assert_eq!(
        TransportKind::default(),
        effective_transport_with(&WidgetsPluginConfig::default(), None)
    );
    // `auto` (removed): unset, and a warning that says so.
    let logs = crate::common::log::subscribe();
    let auto = conf(json!({"transport": "auto", "appGroup": "group.auto.warn"})).unwrap();
    assert_eq!(auto.transport, None);
    assert!(
        logs.try_iter().any(|l| l.level == ::log::Level::Warn
            && l.message.contains("\"auto\"")
            && l.message.contains("removed")),
        "no warning for transport=auto"
    );
    // 2. Anything else in conf: the app does not start.
    for bad in [
        json!({"transport": "app-group"}),
        json!({"transport": "fanout"}),
        json!({"transport": 1}),
    ] {
        assert!(conf(bad.clone()).is_err(), "{bad}");
        assert!(start_app(bad.clone()).is_err(), "app started with {bad}");
    }
    // 3. Env spellings.
    let accepted = [
        ("appgroup", TransportKind::AppGroup),
        ("app_group", TransportKind::AppGroup),
        ("app-group", TransportKind::AppGroup),
        (" App-Group ", TransportKind::AppGroup),
        ("user_defaults", TransportKind::UserDefaults),
        ("user-defaults", TransportKind::UserDefaults),
        ("defaults", TransportKind::UserDefaults),
        ("widget_container", TransportKind::WidgetContainer),
        ("widget-container", TransportKind::WidgetContainer),
        ("container", TransportKind::WidgetContainer),
    ];
    for (raw, want) in accepted {
        assert_eq!(TransportKind::parse(raw), Some(want), "parse({raw:?})");
    }
    for raw in ["", "app group", "fanout", "auto", "AUTO"] {
        assert_eq!(TransportKind::parse(raw), None, "parse({raw:?})");
    }
}

/// Given `plugins.widgets` with a blank / explicit / missing appGroup and transport,
/// When the plugin fills its defaults from the app identifier and picks the transport,
/// Then a blank group becomes `group.<identifier>` (trimmed), an explicit one is kept, no
/// identifier leaves none; the transport is the OS default (`widgetContainer` on macOS,
/// else `appGroup`) unless conf sets one, and a known `WIDGET_TRANSPORT` beats conf while
/// a blank or unknown one is ignored.
#[test]
fn defaults_then_effective_transport() {
    // 1. Defaults.
    let blank = conf(json!({"appGroup": "  "})).unwrap();
    assert_eq!(blank.transport, None);
    assert!(!blank.restore_windows_on_start);
    let filled = blank.with_defaults(" com.ex.app ");
    assert_eq!(filled.app_group.as_deref(), Some("group.com.ex.app"));
    let unset = WidgetsPluginConfig::default().with_defaults("com.ex.app");
    assert_eq!(unset.app_group.as_deref(), Some("group.com.ex.app"));
    let kept = conf(json!({"appGroup": "group.custom", "transport": "appGroup"}))
        .unwrap()
        .with_defaults("com.ex.app");
    assert_eq!(kept.app_group.as_deref(), Some("group.custom"));
    assert_eq!(kept.transport, Some(TransportKind::AppGroup));
    assert_eq!(
        WidgetsPluginConfig::default().with_defaults("  ").app_group,
        None
    );
    // The shared vectors Android's `WidgetStoreKeys.defaultGroup` runs too.
    let path = concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/tests/fixtures/plugin/default-group.json"
    );
    let vectors: Value = serde_json::from_str(&std::fs::read_to_string(path).unwrap()).unwrap();
    for case in vectors["cases"].as_array().unwrap() {
        let identifier = case["identifier"].as_str().unwrap();
        assert_eq!(
            WidgetsPluginConfig::default()
                .with_defaults(identifier)
                .app_group
                .as_deref(),
            case["group"].as_str(),
            "{identifier}"
        );
    }

    // 2. Effective transport.
    let os_default = if cfg!(target_os = "macos") {
        TransportKind::WidgetContainer
    } else {
        TransportKind::AppGroup
    };
    assert_eq!(effective_transport_with(&filled, None), os_default);
    assert_eq!(
        effective_transport_with(&kept, None),
        TransportKind::AppGroup
    );
    assert_eq!(
        effective_transport_with(&kept, Some("widget-container")),
        TransportKind::WidgetContainer
    );
    for ignored in ["", "bogus"] {
        assert_eq!(
            effective_transport_with(&kept, Some(ignored)),
            TransportKind::AppGroup,
            "{ignored:?}"
        );
    }
}

/// Given a transport choice in conf,
/// When the host builds its driver,
/// Then every explicit kind first needs an appGroup (a blank one counts as missing),
/// off macOS no Apple driver exists, and a mobile app accepts only appGroup (iOS rules;
/// Android maps everything to its store).
#[test]
fn driver_choice_from_config() {
    let paths = Default::default();
    let cfg = |kind: Option<TransportKind>, group: Option<&str>| WidgetsPluginConfig {
        transport: kind,
        app_group: group.map(Into::into),
        ..Default::default()
    };
    // 1. appGroup is checked first, for every explicit kind.
    for kind in [
        TransportKind::AppGroup,
        TransportKind::UserDefaults,
        TransportKind::WidgetContainer,
    ] {
        for group in [None, Some("  ")] {
            let err = build_driver(kind, &cfg(Some(kind), group), &paths)
                .err()
                .expect("no group");
            assert!(err.to_string().contains("appGroup"), "{kind:?}: {err}");
        }
    }
    // 2. Platform gate.
    #[cfg(not(target_os = "macos"))]
    {
        let c = cfg(Some(TransportKind::WidgetContainer), Some("group.t"));
        for err in [
            build_driver(TransportKind::WidgetContainer, &c, &paths)
                .err()
                .unwrap(),
            resolve_driver(&c, &paths).err().unwrap(),
        ] {
            assert!(
                matches!(err, tauri_plugin_widgets::Error::String(_)),
                "{err}"
            );
        }
    }
    #[cfg(target_os = "macos")]
    let _ = resolve_driver;
    // 3. Mobile rules (this host is not Android: the iOS rules).
    assert_eq!(
        validate_mobile_transport(&cfg(Some(TransportKind::AppGroup), Some("group.t"))).unwrap(),
        TransportKind::AppGroup
    );
    assert!(validate_mobile_transport(&cfg(Some(TransportKind::AppGroup), None)).is_err());
    for kind in [TransportKind::UserDefaults, TransportKind::WidgetContainer] {
        let err = validate_mobile_transport(&cfg(Some(kind), Some("group.t"))).unwrap_err();
        assert!(err.to_string().contains(kind.as_str()), "{err}");
    }
}

/// Given each shape of `plugins.widgets.appGroup` (set, padded, blank, missing) and an app
/// identifier or none,
/// When the plugin starts (desktop and mobile `init` seed the groups they poll from
/// `store::initial_groups`, ADR 0011 I8 / M4),
/// Then the configured or defaulted App Group is polled from the start, trimmed, so a tap
/// that launched the app is found before any command names a group; no group, no polling.
#[test]
fn initial_groups_for_each_config_shape() {
    use tauri_plugin_widgets::store::initial_groups;
    let cases: [(Value, &str, Vec<&str>); 5] = [
        (
            json!({"appGroup": "group.custom"}),
            "com.ex.app",
            vec!["group.custom"],
        ),
        (
            json!({"appGroup": "  group.pad  "}),
            "com.ex.app",
            vec!["group.pad"],
        ),
        (
            json!({"appGroup": "  "}),
            "com.ex.app",
            vec!["group.com.ex.app"],
        ),
        (json!({}), " com.ex.app ", vec!["group.com.ex.app"]),
        (json!({}), "  ", vec![]),
    ];
    for (widgets, identifier, want) in cases {
        let cfg = conf(widgets.clone()).unwrap().with_defaults(identifier);
        assert_eq!(initial_groups(&cfg), want, "{widgets} / {identifier:?}");
    }
    // A config built by hand, without defaults: a blank group is none.
    assert!(initial_groups(&conf(json!({"appGroup": " "})).unwrap()).is_empty());
}

/// Given another app's config defaulted in this process first (`com.other.app`),
/// When the test app (`com.example.mockruntime`) stores a key without naming a group,
/// Then the key lands in the test app's own group: the default group is the app's state,
/// not the first config this process happened to default.
#[test]
fn default_group_belongs_to_the_app() {
    let other = WidgetsPluginConfig::default().with_defaults("com.other.app");
    assert_eq!(other.app_group.as_deref(), Some("group.com.other.app"));
    let app = crate::common::App::clean();
    app.ok("set_items", json!({"key": "k", "value": "v"}));
    assert_eq!(
        app.ok(
            "get_items",
            json!({"key": "k", "group": crate::common::DEFAULT_GROUP})
        ),
        json!("v")
    );
    assert_eq!(
        app.widget().default_group(),
        Some(crate::common::DEFAULT_GROUP)
    );
}

/// Given a tauri.conf without `watchSecrets` / `watchGroups`,
/// When the plugin reads it and the published schema describes it,
/// Then secrets stay on the phone (`false`) and there are no extra watch groups (`[]`): plain
/// defaults, never `null` in the schema.
#[test]
fn watch_options_default_off_and_empty() {
    let c = conf(json!({})).unwrap();
    assert_eq!(serde_json::to_value(c.watch_secrets).unwrap(), json!(false));
    assert_eq!(serde_json::to_value(&c.watch_groups).unwrap(), json!([]));
    let c = conf(json!({"watchSecrets": true, "watchGroups": ["group.a"]})).unwrap();
    assert_eq!(serde_json::to_value(c.watch_secrets).unwrap(), json!(true));
    assert_eq!(
        serde_json::to_value(&c.watch_groups).unwrap(),
        json!(["group.a"])
    );
    let path =
        std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("schemas/plugin-config.v1.json");
    let schema: Value = serde_json::from_str(&std::fs::read_to_string(path).unwrap()).unwrap();
    let props = &schema["properties"];
    assert_eq!(props["watchSecrets"]["default"], json!(false));
    assert_eq!(props["watchSecrets"]["type"], json!("boolean"));
    assert_eq!(props["watchGroups"]["default"], json!([]));
    assert_eq!(props["watchGroups"]["type"], json!("array"));
}
