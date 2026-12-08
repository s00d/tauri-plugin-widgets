//! Corpus: the element x platform capability matrix (`src/capabilities.rs`) and its two
//! generated artifacts, `docs/generated/capability-matrix.md` and `schemas/capabilities.json`.
//! A missing artifact is written; a drifted one fails (delete it and re-run to regenerate:
//! `cargo test --test it corpus_capabilities::`).

use std::path::Path;
use tauri_plugin_widgets::capabilities::{
    render_capabilities_json, render_capability_matrix_md, support_for, WidgetPlatform,
    ELEMENT_TYPES,
};
use tauri_plugin_widgets::models::WidgetConfig;

/// Every element type has a cell per platform; the rendered Markdown names elements,
/// features, sections, doc links and footnotes; element type names match the IR.
#[test]
fn matrix_has_every_cell_and_renders_to_markdown() {
    for el in ELEMENT_TYPES {
        for p in WidgetPlatform::all() {
            let e = support_for(el, p);
            assert_eq!(e.element, *el);
            assert_eq!(e.platform, p);
        }
    }
    let md = render_capability_matrix_md();
    assert!(md.contains("`vstack`"));
    assert!(md.contains("image.url"));
    assert!(md.contains("### Core\n"));
    assert!(!md.contains("## Core "));
    assert!(md.contains("/elements/layout#vstack"));
    assert!(md.contains("### Choosing a surface set"));
    assert!(md.contains("<sup>"));
    let chart: WidgetConfig = serde_json::from_value(serde_json::json!({"small": {"type": "chart",
        "chartType": "bar", "chartData": [{"label": "a", "value": 1}]}}))
    .unwrap();
    assert_eq!(chart.small.unwrap().type_name(), "chart");
}

/// Compare a generated artifact with the file on disk (write it when missing).
fn matches_on_disk(rel: &str, expected: &str) {
    let path = Path::new(env!("CARGO_MANIFEST_DIR")).join(rel);
    if !path.exists() {
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(&path, expected).unwrap();
        return;
    }
    let on_disk = std::fs::read_to_string(&path).unwrap();
    assert_eq!(
        on_disk, expected,
        "{rel} drifted — delete it and re-run: cargo test --test it corpus_capabilities::"
    );
}

#[test]
fn capability_matrix_doc_matches() {
    matches_on_disk(
        "docs/generated/capability-matrix.md",
        &render_capability_matrix_md(),
    );
}

#[test]
fn capabilities_json_matches() {
    matches_on_disk("schemas/capabilities.json", &render_capabilities_json());
}
