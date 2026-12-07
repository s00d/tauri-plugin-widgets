//! Untrusted stored values through the codec (ADR 0015): `unpack` never panics and never
//! inflates past its cap; an inflated value is exactly its `n` bytes.
//! Run: `cargo +nightly fuzz run codec -- -max_total_time=300` (corpus: tests/fixtures/codec).
#![no_main]

use tauri_plugin_widgets::codec::{self, Unpacked};

libfuzzer_sys::fuzz_target!(|data: &[u8]| {
    let Ok(text) = std::str::from_utf8(data) else {
        return;
    };
    if let Unpacked::Inflated(t) = codec::unpack(text, 4096) {
        assert!(t.len() <= 4096);
    }
    let _ = codec::text(text, 65536);
});
