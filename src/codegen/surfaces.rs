//! TypeScript types of the controls / quick-action models (ADR 0010), from one table
//! (`SURFACE_SPECS`) that `corpus_codegen` checks against the Rust models' schema. Native
//! decoders come from this table too: Swift field names ([`emit_surfaces_swift`]), Kotlin
//! ([`emit_surfaces_kotlin`]).

/// One field: wire name, TypeScript type, optional, doc.
pub type SurfaceField = (&'static str, &'static str, bool, &'static str);

/// `(interface, fields)` in emission order; field names are the serde (camelCase) names of
/// `models::ControlConfig`, `models::QuickAction`, `models::ControlsManifest`.
pub const SURFACE_SPECS: &[(&str, &[SurfaceField])] = &[
    (
        "ControlConfig",
        &[
            (
                "id",
                "string",
                false,
                "`[A-Za-z0-9._-]`; fixed by the manifest.",
            ),
            (
                "kind",
                "ControlKind",
                false,
                "Fixed by the manifest (one Swift type per control).",
            ),
            (
                "configurable",
                "boolean",
                true,
                "The user picks an instance when adding it (Apple; manifest only).",
            ),
            (
                "displayName",
                "string",
                true,
                "Controls-gallery name (manifest only).",
            ),
            (
                "description",
                "string",
                true,
                "Gallery description (manifest only).",
            ),
            (
                "title",
                "string",
                false,
                "Title; placeholders like widget text (`{{t.x}}`, `{{data.x}}`, `{{state.x}}`).",
            ),
            (
                "valueLabel",
                "string | { on: string; off: string }",
                true,
                "Value text; `{ on, off }` for a toggle.",
            ),
            (
                "systemName",
                "string",
                false,
                "SF Symbol (Material glyph on Android).",
            ),
            (
                "systemNameOn",
                "string",
                true,
                "Symbol while a toggle is on.",
            ),
            ("tint", "ColorValue", true, "Accent color."),
            (
                "isOn",
                "boolean",
                true,
                "Toggle state when nothing is bound.",
            ),
            (
                "bind",
                "{ isOn?: `state.${string}` }",
                true,
                "The toggle reads and writes that state key.",
            ),
            (
                "action",
                "string",
                true,
                "`widget-action` queued on tap (`widgetId: \"control.<id>\"`).",
            ),
            ("payload", "unknown", true, "Payload of `action`."),
            (
                "set",
                "Record<string, unknown>",
                true,
                "State patch on tap (`$toggle`, `$inc`, `$dec`, `null`).",
            ),
            (
                "open",
                "{ url?: string }",
                true,
                "Open the app (or `url`) on tap.",
            ),
            ("requiresAuth", "boolean", true, "Unlock before running."),
            (
                "private",
                "boolean",
                true,
                "Redact the value on the Lock Screen.",
            ),
            ("actionHint", "string", true, "Action button hint."),
            ("status", "string", true, "Momentary status text."),
            (
                "stateOf",
                "string",
                true,
                "Share widget `<id>`'s state (default `control.<id>`).",
            ),
            (
                "data",
                "Record<string, unknown>",
                true,
                "Data for `{{data.…}}`.",
            ),
            (
                "state",
                "Record<string, unknown>",
                true,
                "State defaults for `{{state.…}}` / `bind`.",
            ),
            (
                "strings",
                "Record<string, Record<string, string>>",
                true,
                "Localized strings for `{{t.…}}`.",
            ),
            (
                "defaultLocale",
                "string",
                true,
                "Locale used when the device's has no table.",
            ),
        ],
    ),
    (
        "QuickAction",
        &[
            (
                "id",
                "string",
                false,
                "The `action` of its `widget-action` (`widgetId: \"shortcut\"`).",
            ),
            ("title", "string", false, "Menu title."),
            (
                "subtitle",
                "string",
                true,
                "Second line (iOS); Android long label.",
            ),
            (
                "systemName",
                "string",
                true,
                "SF Symbol / Material glyph / menu image.",
            ),
            (
                "url",
                "string",
                true,
                "Deep link opened instead of sending an action.",
            ),
            ("payload", "unknown", true, "Sent with the action."),
        ],
    ),
    (
        "ControlsManifest",
        &[
            (
                "controls",
                "ControlConfig[]",
                true,
                "Controls compiled into the extension, with their defaults.",
            ),
            (
                "quickActions",
                "QuickAction[]",
                true,
                "Static quick actions (at most 15).",
            ),
        ],
    ),
    (
        "ImageSource",
        &[
            (
                "systemName",
                "string",
                true,
                "SF Symbol / Material glyph name.",
            ),
            (
                "asset",
                "string",
                true,
                "Bundled asset, then the image store key of that name.",
            ),
            ("url", "string", true, "Remote image URL."),
            ("data", "string", true, "Base64 image data."),
        ],
    ),
    (
        "SurfaceTap",
        &[
            (
                "action",
                "string",
                true,
                "Action queued for the app (`widget-action`).",
            ),
            ("payload", "unknown", true, "Sent with the action."),
            (
                "set",
                "Record<string, unknown>",
                true,
                "State patch (`$toggle`, `$inc`, `$dec`, `null`).",
            ),
        ],
    ),
    (
        "ComplicationConfig",
        &[
            (
                "text",
                "string",
                true,
                "Main text; placeholders like widget text.",
            ),
            ("title", "string", true, "Secondary text."),
            (
                "value",
                "number | string",
                true,
                "Ranged value (`\"{{data.progress}}\"`); not a number: no ranged data.",
            ),
            ("min", "number | string", true, "Range start (default 0)."),
            ("max", "number | string", true, "Range end (default 1)."),
            (
                "icon",
                "ImageSource",
                true,
                "Icon: the image element's source fields.",
            ),
            (
                "tap",
                "SurfaceTap",
                true,
                "Tap behaviour; none: the tap opens the app.",
            ),
        ],
    ),
];

/// `swift/Sources/TauriWidgets/Generated/Surfaces.swift`: the wire field names of
/// `ControlConfig` as constants (`TauriControlField`), the only surface type Swift reads by
/// key (as JSON dictionaries: the resolve port is dictionary based).
pub fn emit_surfaces_swift() -> String {
    let mut out = String::from(
        "// Generated by `cargo run --bin gen-native --features codegen` from src/codegen/surfaces.rs.\n\
         // Do not edit.\n\nimport Foundation\n",
    );
    for (name, fields) in &SURFACE_SPECS[..1] {
        let enum_name = format!("Tauri{}Field", name.replace("Config", ""));
        out.push_str(&format!(
            "\n/// Wire field names of `{name}` (ADR 0010).\npublic enum {enum_name} {{\n"
        ));
        for (field, _, _, doc) in *fields {
            out.push_str(&format!(
                "    /// {doc}\n    public static let `{field}` = \"{field}\"\n"
            ));
        }
        out.push_str("}\n");
    }
    out
}

/// `guest-js/generated/surface-types.ts`.
pub fn emit_surface_types_ts() -> String {
    let mut out = String::from(
        "// Generated by `cargo run --bin gen-ts --features codegen` from src/codegen/surfaces.rs.\n\
         // Do not edit.\n\n\
         import type { ColorValue } from \"./widget-types\";\n\n\
         /** Button or toggle (fixed by the controls manifest). */\n\
         export type ControlKind = \"button\" | \"toggle\";\n",
    );
    for (name, fields) in SURFACE_SPECS {
        out.push_str(&format!("\nexport interface {name} {{\n"));
        for (field, ty, optional, doc) in *fields {
            let q = if *optional { "?" } else { "" };
            out.push_str(&format!("  /** {doc} */\n  {field}{q}: {ty};\n"));
        }
        out.push_str("}\n");
    }
    out
}

/// `android/core/src/main/java/render/Surfaces.kt`: JSON key constants of `ControlConfig` and
/// `QuickAction` (`ControlField.TITLE`), as `WireField` is for elements.
pub fn emit_surfaces_kotlin() -> String {
    let mut out = String::from(
        "// AUTO-GENERATED by `cargo run --bin gen-native --features codegen`\n\
         // Do not edit. Source: SURFACE_SPECS (src/codegen/surfaces.rs).\n\n\
         package git.s00d.widgets\n",
    );
    for (name, fields) in SURFACE_SPECS
        .iter()
        .filter(|(n, _)| *n != "ControlsManifest")
    {
        out.push_str(&format!(
            "\n/** JSON keys of `{name}`. */\nobject {name}Field {{\n"
        ));
        for (field, ..) in *fields {
            out.push_str(&format!(
                "    const val {} = \"{field}\"\n",
                super::kotlin_field_const(field)
            ));
        }
        out.push_str("}\n");
    }
    out
}
