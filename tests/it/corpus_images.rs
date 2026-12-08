//! Corpus: the image read order of `tests/fixtures/images/asset-order.json` (ADR 0008 §3) on
//! the Widgets Board path — `images::inline_store_images` before the card is built. The
//! Board has no bundle, so `bundled: true` cases are skipped.

use serde_json::Value;
use tauri_plugin_widgets::images::{inline_store_images, ImageItem, ImageStore};
use tauri_plugin_widgets::models::{WidgetConfig, WidgetElement};

/// Given each fixture case (an image element; the store holding `storePng` under `logo` or
/// not), When the Board inlines store images, Then the source the card shows is the fixture's
/// `expect`: store bytes, else the element's own `data`, else its `url`, else none.
#[test]
fn board_follows_the_read_order() {
    let path = concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/tests/fixtures/images/asset-order.json"
    );
    let doc: Value = serde_json::from_str(&std::fs::read_to_string(path).unwrap()).unwrap();
    let store_png = doc["storePng"].as_str().unwrap();
    let mut ran = 0;
    for case in doc["cases"].as_array().unwrap() {
        if case["bundled"] == true {
            continue;
        }
        let name = case["name"].as_str().unwrap();
        let tmp = tempfile::tempdir().unwrap();
        let store = ImageStore::new(tmp.path(), tauri_plugin_widgets::images::MAX_TOTAL_BYTES);
        if case["store"] == true {
            let item = ImageItem {
                key: doc["storeKey"].as_str().unwrap().into(),
                data: Some(store_png.into()),
                ..Default::default()
            };
            let r = store.preload(&[item], &|_, _| unreachable!()).unwrap();
            assert!(r[0].error.is_none(), "{name}: {r:?}");
        }
        let element: WidgetElement = serde_json::from_value(case["element"].clone()).unwrap();
        let original = case["element"].clone();
        let mut config = WidgetConfig::small(element);
        inline_store_images(&mut config, &store);
        let shown = serde_json::to_value(config.small.unwrap()).unwrap();
        let got = match (shown["data"].as_str(), shown["url"].as_str()) {
            (Some(d), _) if d.ends_with(store_png) => "store",
            (Some(d), _) if Some(d) == original["data"].as_str() => "data",
            (None, Some(_)) => "url",
            (None, None) => "none",
            other => panic!("{name}: unexpected {other:?}"),
        };
        assert_eq!(got, case["expect"].as_str().unwrap(), "{name}");
        ran += 1;
    }
    assert!(ran >= 7, "fixture cases run: {ran}");
}
