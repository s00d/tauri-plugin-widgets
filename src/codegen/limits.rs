//! Contract limits (`crate::limits`) and the wire kinds (error kinds, source statuses) for
//! TS, Swift and Kotlin (ADR 0012 decisions "Limits" and "Error kinds").

/// Every limit: `(RUST_NAME, value, doc)`, from `src/limits.rs`.
pub fn all() -> &'static [(&'static str, u64, &'static str)] {
    crate::limits::ALL
}

/// Desktop source fetch statuses (`sourceError`, `refreshWidgetSource`): event values, not
/// errors, kebab-case on the wire.
pub const SOURCE_STATUSES: &[&str] = &[
    "started",
    "not-due",
    "throttled",
    "no-source",
    "secret-missing",
    "secret-host-not-allowed",
    "fetch-failed",
];

/// The [`SOURCE_STATUSES`] entry a native port answered (Android / iOS `refreshWidgetSource`).
pub fn source_status(wire: &str) -> Option<&'static str> {
    SOURCE_STATUSES.iter().copied().find(|s| *s == wire)
}

const HEADER: &str = "AUTO-GENERATED from src/limits.rs by `pnpm codegen`. Do not edit.";

/// `MAX_SOURCE_BYTES` → `maxSourceBytes`.
fn lower_camel(name: &str) -> String {
    let mut out = String::new();
    for (i, part) in name.split('_').enumerate() {
        let lower = part.to_ascii_lowercase();
        if i == 0 {
            out.push_str(&lower);
        } else {
            out.push_str(&lower[..1].to_ascii_uppercase());
            out.push_str(&lower[1..]);
        }
    }
    out
}

/// `guest-js/generated/limits.ts`.
pub fn emit_limits_ts() -> String {
    let mut out = format!("// {HEADER}\n");
    for (name, value, doc) in all() {
        out.push_str(&format!(
            "\n/** {} */\nexport const {name} = {value};\n",
            doc.trim()
        ));
    }
    out
}

/// `guest-js/generated/kinds.ts`: `WidgetErrorKind` ([`crate::Error::KINDS`]) and
/// `SourceStatus` ([`SOURCE_STATUSES`]).
pub fn emit_kinds_ts() -> String {
    let union = |items: &[&str]| {
        items
            .iter()
            .map(|s| format!("\"{s}\""))
            .collect::<Vec<_>>()
            .join(" | ")
    };
    let list = |items: &[&str]| {
        items
            .iter()
            .map(|s| format!("\"{s}\""))
            .collect::<Vec<_>>()
            .join(", ")
    };
    let kinds = crate::Error::KINDS;
    format!(
        "// AUTO-GENERATED from src/error.rs (`Error::KINDS`) and src/codegen/limits.rs by `pnpm codegen`. Do not edit.\n\n\
         /** The stable `\"<Kind>: \"` prefix of a plugin error (`Error::kind()` in Rust). */\n\
         export type WidgetErrorKind = {};\n\n\
         export const WIDGET_ERROR_KINDS: readonly WidgetErrorKind[] = [{}];\n\n\
         /** A desktop source fetch status (`sourceError`, `refreshWidgetSource`): an event value, not an error. */\n\
         export type SourceStatus = {};\n",
        union(&kinds),
        list(&kinds),
        union(SOURCE_STATUSES),
    )
}

/// `swift/Sources/TauriWidgets/Generated/Limits.swift`.
pub fn emit_limits_swift() -> String {
    let mut out = format!(
        "// {HEADER}\n\n/// Contract limits shared with the Rust host (ADR 0012).\npublic enum TauriLimits {{\n"
    );
    for (name, value, doc) in all() {
        out.push_str(&format!(
            "    /// {}\n    public static let {} = {value}\n",
            doc.trim(),
            lower_camel(name)
        ));
    }
    out.push_str("}\n");
    out
}

/// `android/core/src/main/java/render/WireLimits.kt`.
pub fn emit_limits_kotlin() -> String {
    let mut out = format!(
        "// {HEADER}\n\npackage git.s00d.widgets\n\n/** Contract limits shared with the Rust host (ADR 0012). */\nobject WireLimits {{\n"
    );
    for (name, value, doc) in all() {
        out.push_str(&format!(
            "    /** {} */\n    const val {name} = {value}\n",
            doc.trim()
        ));
    }
    out.push_str("}\n");
    out
}
