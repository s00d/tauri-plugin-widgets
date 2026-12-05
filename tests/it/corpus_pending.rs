//! Corpus: take-by-stream of the pending tap queue (ADR 0012 core 6).
//! `tests/fixtures/pending/*.json` — a queue and the open streams → the envelopes taken
//! (oldest first) and the ones that stay queued; the files the Swift (iOS plugin) and
//! Kotlin ports run too.

use serde_json::Value;
use std::path::PathBuf;
use tauri_plugin_widgets::store::{take_open, Stream, StreamSet, WidgetActionEnvelope};

fn envelopes(case: &Value, key: &str) -> Vec<WidgetActionEnvelope> {
    serde_json::from_value(case[key].clone()).unwrap_or_else(|e| panic!("{key}: {e}"))
}

/// Given each fixture, when the queue is taken with the fixture's open streams, then the
/// taken and kept envelopes are the expected ones.
#[test]
fn pending_fixtures_match() {
    let root = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/pending");
    let mut files: Vec<PathBuf> = std::fs::read_dir(&root)
        .unwrap()
        .map(|e| e.unwrap().path())
        .filter(|p| p.extension().and_then(|e| e.to_str()) == Some("json"))
        .collect();
    files.sort();
    assert!(files.len() >= 5, "fixtures in {}", root.display());
    for path in files {
        let case: Value = serde_json::from_str(&std::fs::read_to_string(&path).unwrap()).unwrap();
        let open = case["open"]
            .as_array()
            .unwrap()
            .iter()
            .fold(StreamSet::default(), |set, s| {
                set.with(match s.as_str().unwrap() {
                    "action" => Stream::Action,
                    "state" => Stream::State,
                    other => panic!("{}: stream {other}", path.display()),
                })
            });
        let (taken, kept) = take_open(envelopes(&case, "queue"), open);
        assert_eq!(
            taken,
            envelopes(&case, "taken"),
            "{}: taken",
            path.display()
        );
        assert_eq!(kept, envelopes(&case, "kept"), "{}: kept", path.display());
    }
}
