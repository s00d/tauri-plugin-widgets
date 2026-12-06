//! Dump Adaptive Card JSON snapshots for `tests/cases` → `tests/snapshots/adaptive/`.
//!
//! ```bash
//! cargo run --bin gen-adaptive-snapshots
//! CASE=weather.small cargo run --bin gen-adaptive-snapshots
//! # chart/canvas/gauge data-URIs need: --features rasterize
//! ```

use serde_json::Value;
use std::fs;
use std::path::PathBuf;
use tauri_plugin_widgets::adaptive_card::{
    snapshot_card, to_adaptive_card_for_size, with_light_theme, with_now, SNAPSHOT_NOW_MS,
};
use tauri_plugin_widgets::models::WidgetConfig;

fn main() {
    let root = PathBuf::from(env!("CARGO_MANIFEST_DIR"));
    let cases_dir = root.join("tests/cases");
    let fixtures = root.join("tests/fixtures");
    // ADAPTIVE_OUT: real cards for the Windows PreviewHost shots (all cases, `v2-*` included,
    // nothing redacted). Default: the committed structural snapshots.
    let shots_out = std::env::var("ADAPTIVE_OUT").ok().filter(|s| !s.is_empty());
    let ac_dir = shots_out
        .as_ref()
        .map(|p| root.join(p))
        .unwrap_or_else(|| root.join("tests/snapshots/adaptive"));
    fs::create_dir_all(&ac_dir).unwrap();

    let only = std::env::var("CASE").ok().filter(|s| !s.is_empty());
    let mut entries: Vec<_> = fs::read_dir(&cases_dir)
        .expect("tests/cases")
        .flatten()
        .collect();
    entries.sort_by_key(|e| e.file_name());

    let mut wrote = 0usize;
    for entry in entries {
        let path = entry.path();
        if path.extension().and_then(|e| e.to_str()) != Some("json") {
            continue;
        }
        let name = path.file_stem().unwrap().to_string_lossy().to_string();
        // `v2-*` snapshots are owned by `corpus_adaptive_card::v2_cases_match_snapshots` (tests/it)
        // (pinned clock, font-independent PNG redaction).
        if name.starts_with("v2-") && shots_out.is_none() {
            continue;
        }
        if let Some(ref only) = only {
            if only != &name {
                continue;
            }
        }

        let case: Value = serde_json::from_str(&fs::read_to_string(&path).unwrap()).unwrap();
        let fixture = case["fixture"].as_str().unwrap_or("");
        let size = case["size"].as_str().unwrap_or("small");
        let cfg_path = fixtures.join(format!("{fixture}.json"));
        if !cfg_path.exists() {
            eprintln!("skip {name}: missing fixture {fixture}");
            continue;
        }
        let raw = fs::read_to_string(&cfg_path).unwrap();
        let v: Value = serde_json::from_str(&raw).unwrap();
        let cfg: WidgetConfig = match serde_json::from_value(v) {
            Ok(c) => c,
            Err(e) => {
                eprintln!("skip {name}: parse {e}");
                continue;
            }
        };
        let light = case["theme"] == "light";
        // Pinned clock (`SNAPSHOT_NOW_MS`): the same card on every run. Shot cards keep the
        // rasterized canvas / chart / gauge (the Board's card); the committed snapshots never
        // rasterize (`snapshot_card`).
        let result = if shots_out.is_some() {
            with_now(SNAPSHOT_NOW_MS, || {
                with_light_theme(light, || to_adaptive_card_for_size(&cfg, size))
            })
        } else {
            snapshot_card(&cfg, size, light)
        };
        let Some(result) = result else {
            eprintln!("skip {name}: no layout for size={size}");
            continue;
        };

        let dest = ac_dir.join(format!("{name}.json"));
        let pretty = serde_json::to_string_pretty(&result.card).unwrap();
        fs::write(&dest, pretty).unwrap();
        println!("ac {}", dest.display());
        wrote += 1;
    }
    println!("wrote {wrote} adaptive snapshots → {}", ac_dir.display());
}
