//! Corpus: every contract limit equals its generated TS / Swift / Kotlin value (ADR 0012
//! decision "Limits"); the Rust users re-export `src/limits.rs`.

use std::path::Path;
use tauri_plugin_widgets::codegen::limits::{
    all, emit_kinds_ts, emit_limits_kotlin, emit_limits_swift, emit_limits_ts, source_status,
    SOURCE_STATUSES,
};

fn on_disk(rel: &str) -> String {
    std::fs::read_to_string(Path::new(env!("CARGO_MANIFEST_DIR")).join(rel))
        .unwrap_or_else(|_| panic!("{rel} (run `pnpm codegen`)"))
}

/// Given `src/limits.rs`, when the limits are generated, then each port's file is current and
/// states every limit with the Rust value (TS `NAME = v`, Swift `name = v`, Kotlin `NAME = v`).
#[test]
fn generated_limits_equal_the_rust_values() {
    for (rel, body) in [
        ("guest-js/generated/limits.ts", emit_limits_ts()),
        ("widget-src/generated/limits.ts", emit_limits_ts()),
        ("src-cli/lib/generated/limits.ts", emit_limits_ts()),
        (
            "swift/Sources/TauriWidgets/Generated/Limits.swift",
            emit_limits_swift(),
        ),
        ("ios/Sources/Generated/Limits.swift", emit_limits_swift()),
        (
            "android/core/src/main/java/render/WireLimits.kt",
            emit_limits_kotlin(),
        ),
        ("guest-js/generated/kinds.ts", emit_kinds_ts()),
    ] {
        assert_eq!(on_disk(rel), body, "{rel}: run `pnpm codegen`");
    }
    let (ts, swift, kt) = (emit_limits_ts(), emit_limits_swift(), emit_limits_kotlin());
    for (name, v, _) in all() {
        let camel: String = name
            .split('_')
            .enumerate()
            .map(|(i, p)| {
                let p = p.to_ascii_lowercase();
                if i == 0 {
                    p
                } else {
                    p[..1].to_ascii_uppercase() + &p[1..]
                }
            })
            .collect();
        assert!(
            ts.contains(&format!("export const {name} = {v};\n")),
            "TS {name}"
        );
        assert!(
            swift.contains(&format!("public static let {camel} = {v}\n")),
            "Swift {camel}"
        );
        assert!(
            kt.contains(&format!("const val {name} = {v}\n")),
            "Kotlin {name}"
        );
    }
}

/// Given `Error::KINDS` and the source statuses, then the generated TS unions name each once.
#[test]
fn generated_kinds_name_every_error_kind_and_source_status() {
    let ts = emit_kinds_ts();
    for k in tauri_plugin_widgets::Error::KINDS {
        assert_eq!(
            ts.matches(&format!("\"{k}\"")).count(),
            2,
            "{k}: union + list"
        );
    }
    for s in SOURCE_STATUSES {
        assert_eq!(ts.matches(&format!("\"{s}\"")).count(), 1, "{s}");
    }
}

/// Given the native `refreshWidgetSource` (Android `WidgetSource.refreshNow`, iOS
/// `WidgetPlugin.refreshSource`), when it answers, then every outcome it can send is a source
/// status the Rust mobile layer maps back (an unknown one is an error, not a guess).
#[test]
fn native_refresh_outcomes_are_source_statuses() {
    for (file, func, min) in [
        (
            "android/src/main/java/WidgetSource.kt",
            "fun refreshNow(",
            5,
        ),
        (
            "ios/Sources/WidgetPlugin.swift",
            "static func refreshSource(",
            3,
        ),
    ] {
        let src = on_disk(file);
        let start = src.find(func).expect(func);
        let body = &src[start..start + src[start..].find("\n    }\n").expect("end of function")];
        // String literals, without subscript keys (`cfg["source"]`, `e["ts"]`).
        let pieces: Vec<&str> = body.split('"').collect();
        let outcomes: Vec<&str> = (1..pieces.len())
            .step_by(2)
            .filter(|&i| !pieces[i - 1].ends_with('['))
            .map(|i| pieces[i])
            .filter(|s| !s.is_empty() && s.chars().all(|c| c.is_ascii_lowercase() || c == '-'))
            .collect();
        assert!(outcomes.len() >= min, "{file}: {outcomes:?}");
        for o in outcomes {
            assert_eq!(source_status(o), Some(o), "{file}: {o}");
        }
    }
    assert_eq!(source_status("queued"), None);
}
