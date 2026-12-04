//! Corpus: the shared push fixtures `tests/activity-push/` (also read by the push crate and
//! the Android / Swift ports): `content.json` is a valid `ActivityContent`, so server pushes
//! and local requests stay one shape; the compact `{"z", "n"}` states decode or are rejected
//! as in every reader.

use serde_json::Value;
use tauri_plugin_widgets::models::{
    decode_content_state, ActivityContent, COMPACT_THRESHOLD, MAX_ACTIVITY_BYTES,
};
use tauri_plugin_widgets::trace::TraceEvent;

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

fn read(name: &str) -> String {
    let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("tests/activity-push")
        .join(name);
    std::fs::read_to_string(path).unwrap()
}

/// `escaped-near-limit.json` (A1): 4062 bytes as a request, 5092 escaped as a plain
/// `ContentState { json }` — over 4 KiB. Over the 1536-byte threshold it travels compact
/// (0008 §7), and the compact state, measured the same way, fits: it is accepted.
#[test]
fn escaped_near_limit_fits_once_compact() {
    let c: ActivityContent = serde_json::from_str(&read("escaped-near-limit.json")).unwrap();
    let raw = serde_json::to_string(&c).unwrap();
    assert_eq!(raw.len(), 4062);
    let plain = serde_json::to_vec(&serde_json::json!({ "json": raw })).unwrap();
    assert_eq!(plain.len(), 5092);
    let state = c.content_state_json().unwrap();
    assert_ne!(state, raw);
    assert_eq!(decode_content_state(&state).unwrap(), raw);
    let bytes = c.content_state_bytes().unwrap();
    assert_eq!(
        bytes,
        serde_json::to_vec(&serde_json::json!({ "json": state }))
            .unwrap()
            .len()
    );
    assert!(bytes <= MAX_ACTIVITY_BYTES, "{bytes}");
    c.validate().unwrap();
}

/// The compact corpus: `content.json` (under the threshold) travels as its own JSON;
/// `compressed-content.json` (over it) travels compact and fits; the push crate's
/// `compressed-apns-start.json` / `compressed-fcm-start.json` decode to that content plus
/// the message's `timestamp`; `compressed-n-mismatch.json` and `compressed-over-cap.json`
/// are rejected.
#[test]
fn compact_states_decode_or_are_rejected() {
    let small: ActivityContent = serde_json::from_str(&read("content.json")).unwrap();
    let raw = serde_json::to_string(&small).unwrap();
    assert!(raw.len() <= COMPACT_THRESHOLD);
    assert_eq!(small.content_state_json().unwrap(), raw);

    let big: ActivityContent = serde_json::from_str(&read("compressed-content.json")).unwrap();
    big.validate().unwrap();
    let raw = serde_json::to_string(&big).unwrap();
    assert!(raw.len() > COMPACT_THRESHOLD);
    let state = big.content_state_json().unwrap();
    let compact: Value = serde_json::from_str(&state).unwrap();
    assert_eq!(compact["n"], raw.len());
    assert_eq!(compact.as_object().unwrap().len(), 2);
    assert_eq!(decode_content_state(&state).unwrap(), raw);

    let message: Value = serde_json::from_str(&read("message.json")).unwrap();
    let mut want: Value = serde_json::from_str(&read("compressed-content.json")).unwrap();
    want["timestamp"] = message["timestamp"].clone();
    let apns: Value = serde_json::from_str(&read("compressed-apns-start.json")).unwrap();
    let fcm: Value = serde_json::from_str(&read("compressed-fcm-start.json")).unwrap();
    for state in [
        apns.pointer("/aps/content-state/json").unwrap(),
        fcm.pointer("/message/data/content").unwrap(),
    ] {
        let state = state.as_str().unwrap();
        let json = decode_content_state(state).unwrap();
        assert_eq!(serde_json::from_str::<Value>(&json).unwrap(), want);
        let pushed: ActivityContent = serde_json::from_str(&json).unwrap();
        assert_eq!(pushed.id, "order.77");
        // The trace shows the inflated request next to the size sent.
        assert_eq!(
            TraceEvent::activity("order.77", "start", state),
            TraceEvent::Activity {
                id: "order.77".into(),
                event: "start".into(),
                bytes: state.len(),
                compact: true,
                json,
            }
        );
    }
    let plain = serde_json::to_string(&small).unwrap();
    assert!(matches!(
        TraceEvent::activity("order.42", "update", &plain),
        TraceEvent::Activity { compact: false, json, .. } if json == plain
    ));

    for name in ["compressed-n-mismatch.json", "compressed-over-cap.json"] {
        let f: Value = serde_json::from_str(&read(name)).unwrap();
        assert!(
            decode_content_state(f["json"].as_str().unwrap()).is_err(),
            "{name}"
        );
    }
}

/// Every file of the shared corpus has a case here (a new one must get one).
#[test]
fn corpus_files_are_all_read() {
    let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/activity-push");
    let mut names: Vec<String> = std::fs::read_dir(dir)
        .unwrap()
        .map(|e| e.unwrap().file_name().into_string().unwrap())
        .collect();
    names.sort();
    assert_eq!(
        names,
        [
            "apns-reload.json", // push crate `corpus_fixtures::reloads_are_the_fixture`
            "apns-start.json",
            "compressed-apns-start.json",
            "compressed-content.json",
            "compressed-fcm-start.json",
            "compressed-n-mismatch.json",
            "compressed-over-cap.json",
            "content.json",
            "escaped-near-limit.json",
            "fcm-start.json",
            "message.json",
            "set-in-slot.json", // `set_in_slot_is_refused` here and in the push crate
        ]
    );
}

/// `set-in-slot.json`: `set` on a slot element (or below it) is refused, the same cases the
/// push crate refuses before sending.
#[test]
fn set_in_slot_is_refused() {
    let f: Value = serde_json::from_str(&read("set-in-slot.json")).unwrap();
    for case in f["cases"].as_array().unwrap() {
        let c: ActivityContent = serde_json::from_value(case["content"].clone()).unwrap();
        let refused = case["refused"].as_bool().unwrap();
        assert_eq!(c.validate().is_err(), refused, "{}", case["content"]);
    }
}
