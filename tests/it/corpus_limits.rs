//! Corpus: every contract limit equals its generated TS / Swift / Kotlin value (ADR 0012
//! decision "Limits"), and the Rust users still agree with `src/limits.rs`.

use std::path::Path;
use tauri_plugin_widgets::codegen::limits::{
    all, emit_kinds_ts, emit_limits_kotlin, emit_limits_swift, emit_limits_ts, SOURCE_STATUSES,
};

fn on_disk(rel: &str) -> String {
    std::fs::read_to_string(Path::new(env!("CARGO_MANIFEST_DIR")).join(rel))
        .unwrap_or_else(|_| panic!("{rel} (run `pnpm codegen`)"))
}

fn value(all: &[(&str, u64, &str)], name: &str) -> u64 {
    all.iter()
        .find(|(n, ..)| *n == name)
        .unwrap_or_else(|| panic!("{name}"))
        .1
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
        (
            "android/src/main/java/render/WireLimits.kt",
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

/// Given the Rust consts the host checks today, then each equals its `src/limits.rs` value
/// (until those consts are re-exports of it).
#[test]
fn rust_users_agree_with_limits() {
    use tauri_plugin_widgets::{images, models, resolve, secrets};
    let a = all();
    for (name, used) in [
        ("MAX_SOURCE_BYTES", resolve::MAX_SOURCE_BYTES as u64),
        (
            "DEFAULT_REFRESH_MINUTES",
            resolve::DEFAULT_REFRESH_MINUTES as u64,
        ),
        ("MAX_TEMPLATE_DEPTH", resolve::MAX_TEMPLATE_DEPTH as u64),
        ("MAX_ACTIVITY_BYTES", models::MAX_ACTIVITY_BYTES as u64),
        ("MAX_INFLATED_BYTES", models::MAX_INFLATED_BYTES as u64),
        ("DEFAULT_IMAGE_MAX_BYTES", images::DEFAULT_MAX_BYTES),
        ("MAX_IMAGE_STORE_BYTES", images::MAX_TOTAL_BYTES),
        ("MAX_QUICK_ACTIONS", models::MAX_QUICK_ACTIONS as u64),
        ("MAX_SECRET_NAME_LEN", secrets::MAX_NAME_LEN as u64),
        ("MAX_SECRET_VALUE_BYTES", secrets::MAX_VALUE_BYTES as u64),
    ] {
        assert_eq!(value(a, name), used, "{name}");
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
