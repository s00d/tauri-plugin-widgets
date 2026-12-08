//! Untrusted stored values through the codec (ADR 0015): `unpack` never panics and never
//! inflates past its cap; an inflated value is exactly its `n` bytes.
//! Run: `cargo +nightly fuzz run codec fuzz/corpus/codec fuzz/seeds/codec -- -max_total_time=300`
//! (`fuzz/seeds/codec`: the raw `stored` values of tests/fixtures/codec/vectors.json, one per file).
#![no_main]

use tauri_plugin_widgets::codec::{self, Unpacked};

libfuzzer_sys::fuzz_target!(|data: &[u8]| {
    let Ok(text) = std::str::from_utf8(data) else {
        return;
    };
    if let Unpacked::Inflated(t) = codec::unpack(text, 4096) {
        assert!(t.len() <= 4096);
        let n = serde_json::from_str::<serde_json::Value>(text)
            .ok()
            .and_then(|v| v.get("n")?.as_u64());
        assert_eq!(n, Some(t.len() as u64), "inflated to the envelope's n bytes");
    }
    let _ = codec::text(text, 65536);
});
