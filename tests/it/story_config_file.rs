//! Stories: `setWidgetConfigFromPath` (a config JSON file on disk instead of an object).
//! Not in `widgets:default`; paths only under the app's resource / data dirs.
#![cfg(not(any(target_os = "android", target_os = "ios")))]

use crate::common::*;

const FROM_PATH: &str = "widgets:allow-set-widget-config-from-path";

fn preset(name: &str) -> String {
    format!("{ROOT}/tests/fixtures/presets/{name}")
}

/// An app granted `widgets:default` plus the from-path command.
fn app() -> App {
    App::clean_with_permissions(&["widgets:default", FROM_PATH])
}

/// `name` copied from the presets into the app's data dir; its path.
fn in_data(app: &App, name: &str) -> String {
    let dir = app.data_dir().join("configs");
    std::fs::create_dir_all(&dir).unwrap();
    let to = dir.join(name);
    std::fs::copy(preset(name), &to).unwrap();
    to.to_string_lossy().into_owned()
}

/// The number of children of the first `list` element in a layout.
fn list_children(el: &Value) -> Option<usize> {
    if el["type"] == "list" {
        return el["children"].as_array().map(Vec::len);
    }
    el["children"].as_array()?.iter().find_map(list_children)
}

/// Given preset config files in the app's data dir,
/// When the app applies them by path,
/// Then the stored config is the file's (a deeply nested preset keeps its rich list
/// children).
#[test]
fn preset_files_are_applied() {
    let app = app();
    let set = |file: &str, id: &str| {
        app.ok(
            "set_widget_config_from_path",
            json!({ "path": in_data(&app, file), "widgetId": id, "skipReload": true }),
        )
    };
    assert_eq!(
        set("weather.json", "from-path-weather")["written"],
        json!(true)
    );
    let cfg = app.ok(
        "get_widget_config",
        json!({ "widgetId": "from-path-weather" }),
    );
    assert!(cfg["small"].is_object(), "{cfg}");

    set("stress-nest.json", "from-path-nest");
    let cfg = app.ok("get_widget_config", json!({ "widgetId": "from-path-nest" }));
    assert_eq!(list_children(&cfg["large"]), Some(3), "{cfg}");
}

/// Given paths that are blank, a device, a directory, missing, outside the app's dirs
/// (an existing preset in the repo), a symlink in the data dir pointing outside, a `..`
/// escape, and a data-dir file that is not a config,
/// When the app applies them,
/// Then each is rejected with one and the same error (nothing tells a missing file from
/// an existing one, its size or its content) and nothing is stored.
#[test]
fn bad_paths_are_rejected_alike() {
    let app = app();
    let data = app.data_dir();
    std::fs::create_dir_all(&data).unwrap();
    let secret_text = "TOPSECRET-in-file";
    // A bare JSON string: serde would echo it in its error. (An unknown element `type` is a
    // config: the typed gate keeps it as `WidgetElement::Unknown`.)
    let notes = format!("\"{secret_text}\"");
    std::fs::write(data.join("notes.json"), notes).unwrap();
    let outside = preset("weather.json");
    #[cfg(unix)]
    std::os::unix::fs::symlink(&outside, data.join("link.json")).unwrap();
    let escape = format!(
        "{}/../../../../../../../..{outside}",
        data.to_string_lossy()
    );
    #[cfg_attr(not(unix), allow(unused_mut))]
    let mut paths = vec![
        String::new(),
        "   ".into(),
        "/dev/zero".into(),
        ROOT.into(),
        "/no/such/widget-config-xyz.json".into(),
        outside.clone(),
        escape,
        data.to_string_lossy().into_owned(),
        data.join("missing.json").to_string_lossy().into_owned(),
        data.join("notes.json").to_string_lossy().into_owned(),
    ];
    #[cfg(unix)]
    paths.push(data.join("link.json").to_string_lossy().into_owned());
    let mut texts = std::collections::BTreeSet::new();
    for path in &paths {
        let e = app
            .call(
                "set_widget_config_from_path",
                json!({ "path": path, "widgetId": "from-path-bad", "skipReload": true }),
            )
            .expect_err(path);
        let text = e.to_string();
        assert!(!text.contains(secret_text), "{path:?}: {text}");
        assert!(!text.contains("bytes"), "{path:?}: {text}");
        texts.insert(text);
    }
    assert_eq!(texts.len(), 1, "errors differ: {texts:?}");
    assert_eq!(
        app.ok("get_widget_config", json!({ "widgetId": "from-path-bad" })),
        Value::Null
    );
}

/// Given an app granted only `widgets:default`,
/// When it calls `set_widget_config_from_path`,
/// Then the ACL refuses it (a file reader is opt-in).
#[test]
fn default_permission_does_not_read_files() {
    let app = App::clean();
    let e = app
        .call(
            "set_widget_config_from_path",
            json!({ "path": preset("weather.json"), "widgetId": "w", "skipReload": true }),
        )
        .unwrap_err();
    assert!(is_acl_denial(&e), "{e}");
}
