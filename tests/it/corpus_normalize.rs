//! Corpus: every config fixture under `tests/fixtures/*/` normalizes for the platforms
//! without a native renderer (no panics).

use std::fs;
use std::path::PathBuf;
use tauri_plugin_widgets::capabilities::WidgetPlatform;
use tauri_plugin_widgets::models::WidgetConfig;
use tauri_plugin_widgets::normalize::normalize;

#[test]
fn fixtures_normalize_without_panic() {
    let root = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures");
    let mut n = 0;
    for entry in fs::read_dir(&root).unwrap() {
        let entry = entry.unwrap();
        if !entry.path().is_dir() {
            continue;
        }
        for f in fs::read_dir(entry.path()).unwrap() {
            let f = f.unwrap().path();
            if f.extension().and_then(|e| e.to_str()) != Some("json") {
                continue;
            }
            let raw = fs::read_to_string(&f).unwrap();
            let Ok(cfg) = serde_json::from_str::<WidgetConfig>(&raw) else {
                continue; // event before/after blobs etc.
            };
            let _ = normalize(&cfg, WidgetPlatform::Desktop);
            let _ = normalize(&cfg, WidgetPlatform::Windows);
            n += 1;
        }
    }
    assert!(n > 10, "expected to normalize many fixtures, got {n}");
}
