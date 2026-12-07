//! Story: a store file some other tool rewrote with a UTF-8 byte order mark (Windows
//! PowerShell 5 `Set-Content -Encoding UTF8`, Notepad) still reads; the host's next write
//! keeps its keys.
#![cfg(any(target_os = "macos", target_os = "windows"))]

use crate::common::*;

/// Given a store file another tool wrote with a UTF-8 BOM and a key of its own,
/// When the app writes the next key,
/// Then the write succeeds (it was "unreadable store file" before) and the file holds both
/// keys, without the BOM.
#[test]
fn a_store_file_with_a_utf8_bom_still_reads() {
    #[cfg(target_os = "macos")]
    let (app, file) = (
        App::clean_with_plugin_config(json!({"transport": "appGroup"})),
        store_paths().app_group_file.unwrap(),
    );
    #[cfg(target_os = "windows")]
    let (app, file) = (App::clean(), sandbox().join("win/widget_data.json"));
    app.ok("set_items", json!({"key": "kept", "value": "1"}));
    #[cfg(target_os = "macos")] // Windows writes before the call returns.
    app.widget().flush_store();
    let mut map: serde_json::Map<String, Value> =
        serde_json::from_str(&std::fs::read_to_string(&file).unwrap()).unwrap();
    // The tool writes a plain value (as 0.8.0 did): it still reads (ADR 0015).
    map.insert("tool".into(), json!("x"));
    std::fs::write(&file, format!("\u{feff}{}", Value::Object(map))).unwrap();

    app.ok("set_items", json!({"key": "next", "value": "2"}));
    #[cfg(target_os = "macos")]
    app.widget().flush_store();
    let raw = std::fs::read_to_string(&file).unwrap();
    assert!(!raw.starts_with('\u{feff}'), "{raw}");
    let map = tauri_plugin_widgets::store::parse_store_map(&raw).unwrap();
    for (k, v) in [("kept", "1"), ("tool", "x"), ("next", "2")] {
        assert_eq!(map.get(k).map(text).as_deref(), Some(v), "{map:?}");
    }
}
