//! Corpus: canonical layout dumps (`src/snapshot.rs`) of `tests/fixtures/core` against
//! `tests/snapshots/core`; the core / extended renderer tiers.

use std::fs;
use std::path::PathBuf;
use tauri_plugin_widgets::capabilities::ELEMENT_TYPES;
use tauri_plugin_widgets::models::WidgetConfig;
use tauri_plugin_widgets::snapshot::{dump_config, CORE_ELEMENTS, EXTENDED_ELEMENTS};

/// The two tiers partition the element types (`repeat` / `use` are expanded before
/// rendering: no tier).
#[test]
fn core_and_extended_partition_element_types() {
    let mut all: Vec<&str> = CORE_ELEMENTS
        .iter()
        .chain(EXTENDED_ELEMENTS)
        .copied()
        .collect();
    all.sort();
    let mut expected: Vec<&str> = ELEMENT_TYPES
        .iter()
        .copied()
        .filter(|t| !matches!(*t, "repeat" | "use"))
        .collect();
    expected.sort();
    assert_eq!(all, expected);
}

/// The core layout fixture dumps to its snapshot (written when missing); a divider in an
/// hstack is vertical and a capsule is twice as wide as tall.
#[test]
fn core_layout_snapshot() {
    let root = PathBuf::from(env!("CARGO_MANIFEST_DIR"));
    let path = root.join("tests/fixtures/core/layout.json");
    let cfg: WidgetConfig = serde_json::from_str(&fs::read_to_string(&path).unwrap()).unwrap();
    let dump = dump_config(&cfg);
    let pretty = serde_json::to_string_pretty(&dump).unwrap() + "\n";

    let snap = root.join("tests/snapshots/core/layout.snap.json");
    if !snap.exists() {
        fs::create_dir_all(snap.parent().unwrap()).unwrap();
        fs::write(&snap, &pretty).unwrap();
    }
    assert_eq!(
        pretty,
        fs::read_to_string(&snap).unwrap(),
        "core layout snapshot drifted"
    );

    let hstack = &dump["small"]["children"][1];
    assert_eq!(hstack["type"], "hstack");
    assert_eq!(hstack["children"][1]["type"], "divider");
    assert_eq!(hstack["children"][1]["axis"], "vertical");
    assert_eq!(hstack["children"][0]["width"], 16.0);
    assert_eq!(hstack["children"][0]["height"], 8.0);
}
