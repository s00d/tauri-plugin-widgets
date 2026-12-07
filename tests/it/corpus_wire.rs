//! Corpus: wire format of the IR models and styles (`src/models`). Every fixture under
//! `tests/fixtures` round-trips; builders, defaults and spellings are pinned.

use proptest::prelude::*;
use std::path::{Path, PathBuf};
use tauri_plugin_widgets::models::{
    hstack, text, vstack, BorderConfig, ChartType, ColorValue, ElementStyle, FontWeight,
    FrameDimension, PaddingValue, ShapeType, TextAlignment, TextElement, TimerCounting,
    WidgetConfig, WidgetElement, WidgetWindowConfig,
};

/// Build -> serialize -> parse back: builders nest layouts, ergonomic setters land as
/// camelCase fields, `None` is omitted (never `null`), parsing fills defaults (version,
/// grid columns, window flags) and `layouts_mut` visits entry layouts too.
#[test]
fn build_serialize_parse_and_walk_layouts() {
    let mut c = WidgetConfig::small(text("s"));
    c.medium = Some(text("m").into());
    c.large = Some(hstack(vec![text("l").into()]).into());
    assert!(c.small.is_some() && c.medium.is_some());
    match c.large {
        Some(WidgetElement::HStack(h)) => assert_eq!(h.children.len(), 1),
        other => panic!("{other:?}"),
    }
    let cfg = WidgetConfig::small(vstack(vec![text("72°")
        .font_size(36.0)
        .font_weight(FontWeight::Bold)
        .color("#fff")
        .into()]));
    let v = serde_json::to_value(&cfg).unwrap();
    assert_eq!(v["small"]["type"], "vstack");
    let child = &v["small"]["children"][0];
    assert_eq!(child["type"], "text");
    assert_eq!(child["content"], "72°");
    assert_eq!(child["fontSize"], 36.0);
    assert_eq!(child["fontWeight"], "bold");
    assert_eq!(child["color"], "#fff");

    // Unset options are omitted and stay unset after the round trip.
    let cfg = WidgetConfig::small(TextElement {
        content: "hi".into(),
        font_size: Some(12.0),
        ..Default::default()
    });
    let json = serde_json::to_string(&cfg).unwrap();
    assert!(!json.contains("null"), "JSON must not contain null: {json}");
    assert!(!json.contains("\"medium\""));
    assert!(!json.contains("\"fontWeight\""));
    let back: WidgetConfig = serde_json::from_str(&json).unwrap();
    assert!(back.medium.is_none());
    match back.small.unwrap() {
        WidgetElement::Text(TextElement {
            font_weight,
            content,
            ..
        }) => {
            assert!(font_weight.is_none());
            assert_eq!(content, "hi");
        }
        other => panic!("expected text, got {other:?}"),
    }

    // Parse defaults.
    let parsed: WidgetConfig = serde_json::from_str(r#"{"small":{"type":"grid"}}"#).unwrap();
    assert_eq!(parsed.version, 1);
    match parsed.small {
        Some(WidgetElement::Grid(g)) => assert_eq!(g.columns, 2),
        other => panic!("{other:?}"),
    }
    let w: WidgetWindowConfig =
        serde_json::from_str(r#"{"label":"a","width":1,"height":1}"#).unwrap();
    assert!(w.skip_taskbar);
    assert!(!w.always_on_top);

    // Layout walk includes timeline entries.
    let mut c: WidgetConfig = serde_json::from_value(serde_json::json!({
        "small": {"type": "spacer"},
        "entries": [{"at": 1, "medium": {"type": "spacer"}, "large": {"type": "spacer"}}]
    }))
    .unwrap();
    assert_eq!(c.layouts_mut().count(), 3);
}

fn walk_json_files(dir: &Path, out: &mut Vec<PathBuf>) {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        if path.is_dir() {
            walk_json_files(&path, out);
        } else if path.extension().and_then(|e| e.to_str()) == Some("json") {
            out.push(path);
        }
    }
}

/// Round-trip every fixture through `WidgetConfig`: catches wire drift after struct-variant
/// refactors (tag + flattened fields must stay identical), and nothing serializes `null`.
#[test]
fn wire_format_unchanged() {
    let root = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures");
    let mut files = Vec::new();
    walk_json_files(&root, &mut files);
    // Store files and codec vectors (one with a BOM), not configs: `corpus_codec` reads them.
    files.retain(|p| !p.starts_with(root.join("codec")));
    assert!(
        !files.is_empty(),
        "expected fixtures under {}",
        root.display()
    );
    for path in files {
        let raw = std::fs::read_to_string(&path).unwrap();
        let cfg: WidgetConfig = serde_json::from_str(&raw)
            .unwrap_or_else(|e| panic!("deserialize {}: {e}", path.display()));
        let encoded = serde_json::to_value(&cfg).unwrap();
        let again: WidgetConfig = serde_json::from_value(encoded.clone()).unwrap();
        assert_eq!(
            encoded,
            serde_json::to_value(&again).unwrap(),
            "wire drift in {}",
            path.display()
        );
        let out = serde_json::to_string(&cfg).unwrap();
        assert!(
            !out.contains("null"),
            "{} serialized with null: {out}",
            path.display()
        );
    }
}

/// Wire spellings and defaults of the style vocabulary: uniform padding is a bare number,
/// an empty style is `{}`, border width defaults to 1, chart / shape defaults, camelCase
/// enums, `infinity` is the only frame keyword.
#[test]
fn style_wire_spellings_and_defaults() {
    assert_eq!(
        serde_json::to_string(&PaddingValue::Uniform(8.0)).unwrap(),
        "8.0"
    );
    assert_eq!(
        serde_json::to_string(&ElementStyle::default()).unwrap(),
        "{}"
    );
    let b: BorderConfig = serde_json::from_str(r##"{"color":"#ffffff"}"##).unwrap();
    assert!((b.width - 1.0).abs() < f64::EPSILON);
    assert_eq!(b.color, "#ffffff");
    assert!(matches!(ChartType::default(), ChartType::Bar));
    assert!(matches!(ShapeType::default(), ShapeType::Circle));
    let w: FontWeight = serde_json::from_str(r#""semibold""#).unwrap();
    assert!(matches!(w, FontWeight::Semibold));
    let a: TextAlignment = serde_json::from_str(r#""trailing""#).unwrap();
    assert!(matches!(a, TextAlignment::Trailing));
    let t: TimerCounting = serde_json::from_str(r#""down""#).unwrap();
    assert!(matches!(t, TimerCounting::Down));
    let d: FrameDimension = serde_json::from_str(r#""infinity""#).unwrap();
    assert!(matches!(d, FrameDimension::Infinity));
    assert!(serde_json::from_str::<FrameDimension>(r#""auto""#).is_err());
}

proptest! {
    #![proptest_config(ProptestConfig { failure_persistence: None, ..ProptestConfig::default() })]

    /// Any solid / adaptive colour and any uniform / per-edge padding survives
    /// serialize -> deserialize with the same variant and values.
    #[test]
    fn color_and_padding_roundtrip(
        a in "[#a-zA-Z0-9]{0,8}",
        b in "[#a-zA-Z0-9]{0,8}",
        u in -4_000_000i32..4_000_000,
        edges in proptest::array::uniform4(proptest::option::of(0u32..40_000)),
    ) {
        // Quarter steps: exact in f64 and in JSON (serde_json's default float parser
        // is not round-trip exact for arbitrary f64).
        let u = f64::from(u) / 4.0;
        let edges = edges.map(|e| e.map(|q| f64::from(q) / 4.0));
        for c in [ColorValue::Solid(a.clone()), ColorValue::Adaptive { light: a.clone(), dark: b.clone() }] {
            let back: ColorValue = serde_json::from_str(&serde_json::to_string(&c).unwrap()).unwrap();
            match (&c, &back) {
                (ColorValue::Solid(x), ColorValue::Solid(y)) => prop_assert_eq!(x, y),
                (ColorValue::Adaptive { light: l1, dark: d1 }, ColorValue::Adaptive { light: l2, dark: d2 }) => {
                    prop_assert_eq!((l1, d1), (l2, d2))
                }
                _ => prop_assert!(false, "{:?} -> {:?}", c, back),
            }
        }
        let back: PaddingValue = serde_json::from_str(&serde_json::to_string(&PaddingValue::Uniform(u)).unwrap()).unwrap();
        prop_assert!(matches!(back, PaddingValue::Uniform(v) if v == u));
        let [top, bottom, leading, trailing] = edges;
        let p = PaddingValue::Edges { top, bottom, leading, trailing };
        let back: PaddingValue = serde_json::from_str(&serde_json::to_string(&p).unwrap()).unwrap();
        match back {
            PaddingValue::Edges { top: t, bottom: b, leading: l, trailing: tr } => {
                prop_assert_eq!((t, b, l, tr), (top, bottom, leading, trailing))
            }
            // All-`None` edges serialize to `{}`, which is still an edges object.
            other => prop_assert!(false, "{:?}", other),
        }
    }
}
