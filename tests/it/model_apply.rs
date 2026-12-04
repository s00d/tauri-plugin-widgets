//! Model: the reload throttle and the config content hash (`apply`) against their
//! reference models, plus the throttled reload outcome on the wire. The unchanged outcome
//! over IPC is in `model_ipc`. `PROPTEST_CASES` overrides the case count.

use proptest::prelude::*;
use proptest::test_runner::Config;
use tauri_plugin_widgets::apply::{config_content_hash, throttle_remaining_secs, ReloadOutcome};

proptest! {
    #![proptest_config(Config {
        cases: std::env::var("PROPTEST_CASES").ok().and_then(|c| c.parse().ok()).unwrap_or(256),
        failure_persistence: None,
        ..Config::default()
    })]
    /// Throttle: no interval or the interval elapsed → not throttled, else the rest.
    /// Hash: equal bytes → equal hash; bytes that differ (one appended char) → another.
    #[test]
    fn throttle_and_hash_follow_the_model(
        elapsed in 0u64..2_000,
        interval in 0u64..2_000,
        json in ".{0,40}",
        extra in any::<char>(),
    ) {
        let want = (interval != 0 && elapsed < interval).then(|| interval - elapsed);
        prop_assert_eq!(throttle_remaining_secs(elapsed, interval), want);
        prop_assert_eq!(config_content_hash(&json), config_content_hash(&json.clone()));
        prop_assert_ne!(config_content_hash(&json), config_content_hash(&format!("{json}{extra}")));
    }
}

/// Given a mobile release throttle of 900 s, When a reload comes 60 s after the last,
/// Then it is throttled for 840 s and goes on the wire as `{"outcome": "throttled",
/// "remainingSecs": 840}`; at 900 s it is not throttled.
#[test]
fn throttled_reload_on_the_wire() {
    assert_eq!(throttle_remaining_secs(900, 900), None);
    let remaining_secs = throttle_remaining_secs(60, 900).unwrap();
    assert_eq!(remaining_secs, 840);
    let v = serde_json::to_value(ReloadOutcome::Throttled { remaining_secs }).unwrap();
    assert_eq!(v["outcome"], "throttled");
    assert_eq!(v["remainingSecs"], 840);
}
