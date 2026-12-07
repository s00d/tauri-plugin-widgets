//! macOS store files the way the WidgetKit extension sees them: plain `fs` + `serde_json`,
//! never the host's transport code (ADR 0012 structure 8: these were helpers in `src/`).
#![cfg(target_os = "macos")]

use std::path::Path;

use tauri_plugin_widgets::store::{
    config_key, touch_meta, DataMap, META_NONCE_KEY, META_UPDATED_AT_KEY,
};
use tauri_plugin_widgets::transport::StorePaths;

use super::sv;

/// Paths under `root`: the sandbox container of `bundle`, the App Group file in
/// `appgroup/`, a file for the `UserDefaults` suite in `defaults/`.
pub fn paths(root: &Path, bundle: &str) -> StorePaths {
    StorePaths {
        container_root: root.to_path_buf(),
        extension_bundle: Some(bundle.into()),
        app_group_file: Some(root.join("appgroup/widget_data.json")),
        defaults_file: Some(root.join("defaults/widget_data.json")),
        secrets_file: None,
        skip_fsync: true,
    }
}

/// What the file holds, parsed from disk (no read cache); `None` when missing or unparsable.
pub fn on_disk(path: &Path) -> Option<DataMap> {
    serde_json::from_str(&std::fs::read_to_string(path).ok()?).ok()
}

/// Write `map` to `path` as the extension does (temp file + rename).
pub fn write_file(path: &Path, map: &DataMap) {
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    let tmp = path.with_extension("ext.tmp");
    std::fs::write(&tmp, serde_json::to_string(map).unwrap()).unwrap();
    std::fs::rename(&tmp, path).unwrap();
}

/// A map holding `config:{widget}` = a text config of `text`, at `nonce` (`None`: the next
/// nonce after an empty map, updatedAt now).
pub fn config_map(nonce: Option<u64>, widget: &str, text: &str) -> DataMap {
    let mut map = DataMap::new();
    map.insert(config_key(widget), sv(&config_json(text)));
    touch_meta(&mut map);
    if let Some(n) = nonce {
        map.insert(META_NONCE_KEY.into(), sv(&n.to_string()));
        map.insert(
            META_UPDATED_AT_KEY.into(),
            sv(&tauri_plugin_widgets::store::now_ms().to_string()),
        );
    }
    map
}

/// The stored JSON of a `{small: text}` config.
pub fn config_json(text: &str) -> String {
    serde_json::json!({"version": 1, "small": {"type": "text", "content": text}}).to_string()
}
