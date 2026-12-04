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
