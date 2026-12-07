//! Corpus: code generated from the Rust IR (`src/codegen`). Generated files on disk must
//! equal what the emitters produce now (`pnpm codegen` refreshes them), and every element
//! type reaches every emitter.

use tauri_plugin_widgets::capabilities::ELEMENT_TYPES;
use tauri_plugin_widgets::codegen::{emit_widget_types_ts, emit_wire_catalog_swift};
use tauri_plugin_widgets::models::{SpacerElement, WidgetElement};

/// `(wire, [(field, optional)])` per element interface of the generated TS
/// (`export interface X extends ElementStyle {\n  type: "wire";\n  field?: T;\n…}`).
fn ts_element_interfaces(ts: &str) -> Vec<(String, Vec<(String, bool)>)> {
    ts.split("export interface ")
        .filter_map(|block| {
            let body = block.split_once(" extends ElementStyle {\n")?.1;
            let body = &body[..body.find("\n}")?];
            let mut lines = body.lines();
            let wire = lines
                .next()?
                .trim()
                .strip_prefix("type: \"")?
                .strip_suffix("\";")?
                .to_string();
            let fields = lines
                .filter_map(|l| {
                    let (name, _) = l.trim().split_once(':')?;
                    Some(match name.strip_suffix('?') {
                        Some(n) => (n.to_string(), true),
                        None => (name.to_string(), false),
                    })
                })
                .collect();
            Some((wire, fields))
        })
        .collect()
}

/// Every IR element type reaches every emitter: one generated TS interface per type (plus
/// the hand-written spacer), and with `schema` every schema field is in the TS spec with
/// the schema's optionality; the Swift and Kotlin wire catalogs name every type; Kotlin
/// field constants are SCREAMING_SNAKE; `type_name` agrees.
#[test]
fn every_element_type_reaches_every_emitter() {
    let ts = emit_widget_types_ts();
    let interfaces = ts_element_interfaces(&ts);
    let mut wires: Vec<&str> = interfaces
        .iter()
        .map(|(w, _)| w.as_str())
        .chain(["spacer"])
        .collect();
    let mut want: Vec<&str> = ELEMENT_TYPES.to_vec();
    wires.sort_unstable();
    want.sort_unstable();
    assert_eq!(wires, want, "generated TS element interfaces");
    for ty in ELEMENT_TYPES {
        assert!(
            ts.contains(&format!("type: \"{ty}\"")),
            "generated TS missing `{ty}`"
        );
    }
    assert!(ts.contains("export interface WidgetConfig"));
    assert!(ts.contains("export type WidgetElement"));
    assert!(ts.contains("Emitter: `src/codegen.rs` IR_SPEC"));

    #[cfg(feature = "schema")]
    {
        use tauri_plugin_widgets::codegen::element_fields;
        // The TS spec (element interfaces + ElementStyle in supporting.ts) names every
        // field the Rust IR accepts.
        let missing: Vec<String> = element_fields()
            .keys()
            .filter(|f| !ts.contains(&format!("  {f}?:")) && !ts.contains(&format!("  {f}:")))
            .cloned()
            .collect();
        assert!(
            missing.is_empty(),
            "add to IR_ELEMENTS / supporting.ts: {missing:?}"
        );

        // A TS field is required exactly when the schema requires it (the host accepts
        // `{"type":"vstack"}`, so `children` must be optional in TS too).
        let variants = schema_variants();
        for (wire, fields) in &interfaces {
            let required: Vec<&str> = variant(&variants, wire)["required"]
                .as_array()
                .map(|r| r.iter().filter_map(|x| x.as_str()).collect())
                .unwrap_or_default();
            for (name, optional) in fields {
                assert_eq!(
                    *optional,
                    !required.contains(&name.as_str()),
                    "`{wire}.{name}`: TS optionality differs from the schema"
                );
            }
        }
        assert!(tauri_plugin_widgets::codegen::emit_wire_fields_kotlin()
            .contains("const val MINIMUM_SCALE_FACTOR = \"minimumScaleFactor\""));
    }

    let swift = emit_wire_catalog_swift();
    for ty in ELEMENT_TYPES {
        let needle = format!("= \"{ty}\"");
        assert!(swift.contains(&needle), "Swift catalog missing `{ty}`");
    }

    assert_eq!(
        WidgetElement::Spacer(SpacerElement { min_length: None }).type_name(),
        "spacer"
    );
}

#[cfg(feature = "schema")]
fn schema_variants() -> Vec<serde_json::Value> {
    let schema = serde_json::to_value(schemars::schema_for!(
        tauri_plugin_widgets::models::WidgetConfig
    ))
    .expect("schema serializes");
    schema["definitions"]["WidgetElement"]["oneOf"]
        .as_array()
        .expect("oneOf")
        .clone()
}

#[cfg(feature = "schema")]
fn variant<'a>(
    variants: &'a [serde_json::Value],
    wire: &str,
) -> &'a serde_json::Map<String, serde_json::Value> {
    variants
        .iter()
        .find(|v| v["properties"]["type"]["enum"][0] == wire)
        .and_then(serde_json::Value::as_object)
        .unwrap_or_else(|| panic!("no schema variant `{wire}`"))
}

#[cfg(feature = "schema")]
#[test]
fn native_decoders_are_generated_and_current() {
    use tauri_plugin_widgets::codegen::{emit_widget_element_swift, emit_wire_fields_kotlin};
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR"));
    let swift = std::fs::read_to_string(
        root.join("swift/Sources/TauriWidgets/Generated/WidgetElement.swift"),
    )
    .unwrap_or_default();
    assert_eq!(swift, emit_widget_element_swift(), "run `pnpm codegen`");
    let kt = std::fs::read_to_string(root.join("android/core/src/main/java/render/WireFields.kt"))
        .unwrap_or_default();
    assert_eq!(kt, emit_wire_fields_kotlin(), "run `pnpm codegen`");
}

/// The JSX authoring table covers every element, and every schema field of each is
/// bindable, a style field (when the element takes them), or structural.
#[cfg(feature = "schema")]
#[test]
fn jsx_table_is_exhaustive_against_the_schema() {
    use tauri_plugin_widgets::codegen::jsx::{
        JsxChildren, JsxStyle, JSX_ELEMENTS, STRUCTURAL_FIELDS,
    };
    let mut got: Vec<&str> = JSX_ELEMENTS.iter().map(|s| s.wire).collect();
    let mut want: Vec<&str> = ELEMENT_TYPES.to_vec();
    want.sort_unstable();
    got.sort_unstable();
    assert_eq!(got, want);

    let variants = schema_variants();
    let style: Vec<String> = variant(&variants, "vstack")["properties"]
        .as_object()
        .unwrap()
        .keys()
        .filter(|k| {
            ![
                "type",
                "children",
                "spacing",
                "alignment",
                "justify",
                "bind",
                "when",
            ]
            .contains(&k.as_str())
        })
        .cloned()
        .collect();
    for spec in JSX_ELEMENTS {
        let props = variant(&variants, spec.wire)["properties"]
            .as_object()
            .unwrap();
        for b in spec.bind {
            assert!(
                props.contains_key(*b),
                "`{}.{b}` is bindable but not in the schema",
                spec.wire
            );
            assert!(
                !STRUCTURAL_FIELDS.contains(b) && !style.contains(&b.to_string()),
                "`{}.{b}`",
                spec.wire
            );
        }
        // Without `bind` in the schema (spacer) nothing is bindable.
        let bindable = props.contains_key("bind");
        assert!(
            bindable || (spec.style == JsxStyle::None && spec.bind.is_empty()),
            "`{}`: no `bind` in the schema",
            spec.wire
        );
        for field in props.keys().filter(|_| bindable) {
            let ok = spec.bind.contains(&field.as_str())
                || STRUCTURAL_FIELDS.contains(&field.as_str())
                || style.contains(field);
            assert!(
                ok,
                "`{}.{field}`: neither bindable, style nor structural",
                spec.wire
            );
        }
        if let JsxChildren::Text(f) = spec.children {
            assert!(
                spec.bind.contains(&f),
                "`{}`: the text field is bindable",
                spec.wire
            );
        }
        assert_eq!(
            props.contains_key("children"),
            spec.children == JsxChildren::Elements,
            "`{}.children`",
            spec.wire
        );
    }
}

#[cfg(feature = "schema")]
#[test]
fn jsx_element_files_are_generated_and_current() {
    let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("guest-js/jsx/elements");
    let files = tauri_plugin_widgets::codegen::jsx::emit_jsx_elements();
    for (name, body) in &files {
        let disk = std::fs::read_to_string(dir.join(name)).unwrap_or_default();
        assert!(
            disk == *body,
            "guest-js/jsx/elements/{name} is stale: run `pnpm codegen`"
        );
    }
    let mut on_disk: Vec<String> = std::fs::read_dir(&dir)
        .map(|d| {
            d.filter_map(|e| e.ok()?.file_name().into_string().ok())
                .collect()
        })
        .unwrap_or_default();
    on_disk.sort();
    let mut emitted: Vec<String> = files.into_iter().map(|(n, _)| n).collect();
    emitted.sort();
    assert_eq!(on_disk, emitted, "extra files in guest-js/jsx/elements");
}

/// Given the controls / quick-action models (ADR 0010), when `SURFACE_SPECS` is compared with
/// their JSON Schema, then every interface lists exactly the schema's properties, optional
/// exactly where the schema does not require them; and the generated
/// `guest-js/generated/surface-types.ts` and `schemas/controls-manifest.v1.json` are current.
#[cfg(feature = "schema")]
#[test]
fn surface_types_follow_the_models() {
    use tauri_plugin_widgets::codegen::surfaces::{emit_surface_types_ts, SURFACE_SPECS};
    use tauri_plugin_widgets::models::{
        ComplicationConfig, ControlConfig, ControlsManifest, IconSource, QuickAction, SurfaceTap,
    };
    let schemas = [
        (
            "ControlConfig",
            serde_json::to_value(schemars::schema_for!(ControlConfig)).unwrap(),
        ),
        (
            "QuickAction",
            serde_json::to_value(schemars::schema_for!(QuickAction)).unwrap(),
        ),
        (
            "ControlsManifest",
            serde_json::to_value(schemars::schema_for!(ControlsManifest)).unwrap(),
        ),
        (
            "IconSource",
            serde_json::to_value(schemars::schema_for!(IconSource)).unwrap(),
        ),
        (
            "SurfaceTap",
            serde_json::to_value(schemars::schema_for!(SurfaceTap)).unwrap(),
        ),
        (
            "ComplicationConfig",
            serde_json::to_value(schemars::schema_for!(ComplicationConfig)).unwrap(),
        ),
    ];
    assert_eq!(SURFACE_SPECS.len(), schemas.len());
    for ((name, schema), (spec, fields)) in schemas.iter().zip(SURFACE_SPECS) {
        assert_eq!(name, spec);
        let required: std::collections::BTreeSet<&str> = schema["required"]
            .as_array()
            .map(|r| r.iter().filter_map(|v| v.as_str()).collect())
            .unwrap_or_default();
        let mut want: Vec<(String, bool)> = schema["properties"]
            .as_object()
            .unwrap()
            .keys()
            .map(|k| (k.clone(), !required.contains(k.as_str())))
            .collect();
        let mut got: Vec<(String, bool)> = fields
            .iter()
            .map(|(f, _, o, _)| (f.to_string(), *o))
            .collect();
        want.sort();
        got.sort();
        assert_eq!(got, want, "{name}");
    }
    let root = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR"));
    let on_disk = std::fs::read_to_string(root.join("guest-js/generated/surface-types.ts"))
        .expect("guest-js/generated/surface-types.ts (run `pnpm codegen`)");
    assert_eq!(on_disk, emit_surface_types_ts(), "run `pnpm codegen`");
    let schema: serde_json::Value = serde_json::from_str(
        &std::fs::read_to_string(root.join("schemas/controls-manifest.v1.json"))
            .expect("schemas/controls-manifest.v1.json (run `pnpm codegen`)"),
    )
    .unwrap();
    assert_eq!(schema, schemas[2].1, "run `pnpm codegen`");
}

/// Given the generated surface types, re-exported by `guest-js/index.ts` with `export *`,
/// when the index also names its own types, then no name is shared: TypeScript lets the
/// explicit export win silently, so a clash hides the generated type (review: `ImageSource`).
#[cfg(feature = "schema")]
#[test]
fn surface_type_names_do_not_clash_with_the_index_exports() {
    use tauri_plugin_widgets::codegen::surfaces::emit_surface_types_ts;
    let root = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR"));
    let index = std::fs::read_to_string(root.join("guest-js/index.ts")).unwrap();
    let explicit: Vec<String> = index
        .lines()
        .filter(|l| l.starts_with("export {"))
        .flat_map(|l| l.split(['{', '}', ',']).map(str::trim).collect::<Vec<_>>())
        .filter_map(|p| {
            p.strip_prefix("type ")
                .map(|n| n.split_whitespace().next().unwrap().to_string())
        })
        .collect();
    assert!(
        explicit.iter().any(|n| n == "ImageOptions"),
        "the index parse found {explicit:?}"
    );
    let ts = emit_surface_types_ts();
    for name in &explicit {
        assert!(
            !ts.contains(&format!("export interface {name} "))
                && !ts.contains(&format!("export type {name} ")),
            "surface-types.ts exports `{name}`, which guest-js/index.ts also exports"
        );
    }
}

/// Given `SURFACE_SPECS`, when the Swift field names are emitted, then every `ControlConfig`
/// field is a constant of `TauriControlField` (`TauriControlField.title == "title"`) and
/// `swift/Sources/TauriWidgets/Generated/Surfaces.swift` is current.
#[test]
fn surface_fields_reach_swift() {
    use tauri_plugin_widgets::codegen::surfaces::{emit_surfaces_swift, SURFACE_SPECS};
    let swift = emit_surfaces_swift();
    for (name, fields) in &SURFACE_SPECS[..1] {
        let enum_name = format!("public enum Tauri{}Field {{", name.replace("Config", ""));
        assert!(swift.contains(&enum_name), "{enum_name}");
        for (field, ..) in *fields {
            let needle = format!("public static let `{field}` = \"{field}\"");
            assert!(swift.contains(&needle), "{name}.{field}");
        }
    }
    let root = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR"));
    let on_disk =
        std::fs::read_to_string(root.join("swift/Sources/TauriWidgets/Generated/Surfaces.swift"))
            .expect("Surfaces.swift (run `pnpm codegen`)");
    assert_eq!(on_disk, swift, "run `pnpm codegen`");
}

/// Given `SURFACE_SPECS`, when the Kotlin field constants are emitted, then every
/// `ControlConfig` / `QuickAction` field has one and `android/.../render/Surfaces.kt` is current.
#[cfg(feature = "schema")]
#[test]
fn kotlin_surface_fields_are_generated_and_current() {
    use tauri_plugin_widgets::codegen::surfaces::{emit_surfaces_kotlin, SURFACE_SPECS};
    let kt = emit_surfaces_kotlin();
    for (name, fields) in &SURFACE_SPECS[..2] {
        assert!(kt.contains(&format!("object {name}Field {{")), "{name}");
        for (field, ..) in *fields {
            assert!(kt.contains(&format!(" = \"{field}\"\n")), "{name}.{field}");
        }
    }
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR"));
    let on_disk =
        std::fs::read_to_string(root.join("android/core/src/main/java/render/Surfaces.kt"))
            .unwrap_or_default();
    assert_eq!(on_disk, kt, "run `pnpm codegen`");
}
