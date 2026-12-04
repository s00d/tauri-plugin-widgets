//! Corpus: the shared push fixture `tests/activity-push/content.json` (also read by the push
//! crate and the Android / Swift ports) is a valid `ActivityContent`, so server pushes and
//! local requests stay one shape.

use serde_json::Value;
use tauri_plugin_widgets::models::ActivityContent;

#[test]
fn push_fixture_is_valid_content() {
    let path =
        std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/activity-push/content.json");
    let raw = std::fs::read_to_string(path).unwrap();
    let c: ActivityContent = serde_json::from_str(&raw).unwrap();
    c.validate().unwrap();
    assert_eq!(c.id, "order.42");
    // Nothing in the fixture is dropped or renamed by the plugin's type.
    let original: Value = serde_json::from_str(&raw).unwrap();
    let back = serde_json::to_value(&c).unwrap();
    for (k, v) in original.as_object().unwrap() {
        if k != "layout" {
            assert_eq!(&back[k], v, "{k}");
        }
    }
    assert_eq!(back["layout"]["type"], "vstack");
    assert_eq!(back["layout"]["children"].as_array().unwrap().len(), 3);
}

/// `escaped-near-limit.json` (A1): 4062 bytes as a request, under 4 KiB, but 5092 as the
/// `ContentState { json }` ActivityKit stores (every `"` escaped again), so it is rejected.
#[test]
fn escaped_near_limit_is_rejected_by_its_content_state_size() {
    let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("tests/activity-push/escaped-near-limit.json");
    let c: ActivityContent = serde_json::from_str(&std::fs::read_to_string(path).unwrap()).unwrap();
    let raw = serde_json::to_string(&c).unwrap();
    assert_eq!(raw.len(), 4062);
    let state = serde_json::to_vec(&serde_json::json!({ "json": raw })).unwrap();
    assert_eq!(state.len(), 5092);
    assert_eq!(c.content_state_bytes().unwrap(), 5092);
    let err = c.validate().unwrap_err().to_string();
    assert!(err.contains("5092"), "{err}");
}
