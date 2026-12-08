//! Model of the stored-value codec (ADR 0015): any text packs to the envelope and reads
//! back exactly; any input reads without a panic, as plain (not envelope-shaped), inflated
//! (then it is exactly `n` bytes) or broken, never anything else; an envelope only ever
//! inflates to at most its `n`, capped.

use proptest::prelude::*;
use tauri_plugin_widgets::codec::{self, Unpacked};

const MAX: usize = 4096;

/// Envelope-like inputs: valid ones with `n` moved, `z` cut or changed, keys added.
fn near_envelope() -> impl Strategy<Value = String> {
    (".{0,200}", -3i64..3, 0usize..8, any::<bool>()).prop_map(|(text, dn, cut, extra)| {
        let packed = codec::pack(&text, usize::MAX).unwrap();
        let v: serde_json::Value = serde_json::from_str(&packed).unwrap();
        let z = v["z"].as_str().unwrap();
        let z = &z[..z.len().saturating_sub(cut * 4)];
        let n = text.len() as i64 + dn;
        if extra {
            format!("{{\"n\":{n},\"z\":\"{z}\",\"x\":0}}")
        } else {
            format!("{{\"n\":{n},\"z\":\"{z}\"}}")
        }
    })
}

proptest! {
    #![proptest_config(ProptestConfig { failure_persistence: None, ..ProptestConfig::default() })]

    /// Every text up to the cap packs to the canonical envelope and reads back exactly;
    /// one byte more is refused.
    #[test]
    fn pack_then_text_is_identity(text in "\\PC{0,400}") {
        let stored = codec::pack(&text, MAX.max(text.len())).unwrap();
        let prefix = format!("{{\"n\":{},\"z\":\"", text.len());
        prop_assert!(stored.starts_with(&prefix), "{}", stored);
        prop_assert_eq!(codec::text(&stored, MAX.max(text.len())).unwrap(), text.clone());
        if !text.is_empty() {
            prop_assert!(codec::pack(&text, text.len() - 1).is_err());
        }
    }

    /// Any input reads without a panic: plain iff it is not an object with exactly the keys
    /// `n` and `z`; an inflated value is exactly `n` bytes and `n` is at most the cap.
    #[test]
    fn unpack_classifies_any_input(stored in prop_oneof![".{0,120}", near_envelope()]) {
        let shaped = serde_json::from_str::<serde_json::Value>(&stored)
            .ok()
            .and_then(|v| v.as_object().cloned())
            .is_some_and(|m| m.len() == 2 && m.contains_key("n") && m.contains_key("z"));
        match codec::unpack(&stored, MAX) {
            Unpacked::Plain(p) => {
                prop_assert!(!shaped, "{}", stored);
                prop_assert_eq!(p, stored.as_str());
            }
            Unpacked::Inflated(t) => {
                prop_assert!(shaped);
                let v: serde_json::Value = serde_json::from_str(&stored).unwrap();
                prop_assert_eq!(v["n"].as_u64(), Some(t.len() as u64));
                prop_assert!(t.len() <= MAX);
            }
            Unpacked::Broken(_) => prop_assert!(shaped, "{}", stored),
        }
    }
}
