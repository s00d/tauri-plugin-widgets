//! Stories of the host config pipeline: parse -> normalize per platform -> capability
//! warnings -> Adaptive Card transpile, plus the icon fallback used by non-Apple hosts.

use serde_json::json;
use tauri_plugin_widgets::adaptive_card::{to_adaptive_card_for_size, validate_card_structure};
use tauri_plugin_widgets::capabilities::{validate_config, CapabilityWarning, WidgetPlatform};
use tauri_plugin_widgets::icons::{
    icon_svg, resolve_sf_symbol, sf_symbol_emoji, sf_symbol_material,
};
use tauri_plugin_widgets::models::{
    text, vstack, BackgroundValue, ColorValue, FontWeight, TextStyle, WidgetConfig, WidgetElement,
};
use tauri_plugin_widgets::normalize::normalize;

fn cfg(v: serde_json::Value) -> WidgetConfig {
    serde_json::from_value(v).unwrap()
}

fn adaptive(c: Option<ColorValue>) -> (String, String) {
    match c {
        Some(ColorValue::Adaptive { light, dark }) => (light, dark),
        other => panic!("expected adaptive, got {other:?}"),
    }
}

fn small_text(c: &WidgetConfig) -> tauri_plugin_widgets::models::TextElement {
    let WidgetElement::Text(t) = c.small.clone().unwrap() else {
        panic!("expected text")
    };
    t
}

fn found(ws: &[CapabilityWarning]) -> Vec<(String, String, &'static str)> {
    ws.iter()
        .map(|w| (w.path.clone(), w.element.clone(), w.support.as_str()))
        .collect()
}

/// Given one config with a styled title, a remote image and a live timer,
/// When it is parsed, normalized per platform, validated and transpiled,
/// Then Apple needs the image prefetched, Windows degrades the timer (and the warnings
/// agree), spacing is explicit, and the normalized config is still a valid AC 1.5 card.
#[test]
fn parse_normalize_validate_transpile() {
    let raw = cfg(json!({
        "small": {"type": "vstack", "children": [
            {"type": "text", "content": "Now", "textStyle": "title", "color": "label"},
            {"type": "image", "url": "https://x/a.png"},
            {"type": "timer", "targetDate": "2030-01-01T00:00:00Z"}
        ]}
    }));
    let ios = normalize(&raw, WidgetPlatform::Ios);
    assert!(ios
        .degraded
        .contains(&"image.url:prefetch-required".to_string()));
    let win = normalize(&raw, WidgetPlatform::Windows);
    assert!(
        win.degraded.contains(&"timer:degraded".to_string()),
        "{:?}",
        win.degraded
    );
    assert!(!win.degraded.iter().any(|d| d.contains("prefetch")));
    let WidgetElement::VStack(v) = win.config.small.clone().unwrap() else {
        panic!("expected vstack")
    };
    assert_eq!(v.spacing, Some(0.0));
    let warns = validate_config(&win.config, WidgetPlatform::Windows);
    assert!(warns.iter().any(|w| w.element == "timer.live"), "{warns:?}");
    let card = to_adaptive_card_for_size(&win.config, "small")
        .unwrap()
        .card;
    validate_card_structure(&card).unwrap();
    assert!(card.to_string().contains("Now"), "{card}");
}

/// Given semantic colour names on text, style background / border and inside timeline
/// entries,
/// When the config is normalized,
/// Then each name becomes its (light, dark) pair, a border (one slot) takes the dark one,
/// and a hex value is left alone.
#[test]
fn semantic_colors_expand_through_every_layout() {
    for (name, light, dark) in [
        ("label", "#000000", "#FFFFFF"),
        ("secondaryLabel", "#3C3C43", "#EBEBF5"),
        ("systemBackground", "#FFFFFF", "#000000"),
        ("secondarySystemBackground", "#F2F2F7", "#1C1C1E"),
        ("accent", "#007AFF", "#0A84FF"),
        ("separator", "#C6C6C8", "#545458"),
    ] {
        let mut el = text("Hi");
        el.color = Some(ColorValue::Solid(name.into()));
        let out = normalize(&WidgetConfig::small(el), WidgetPlatform::Desktop);
        assert_eq!(
            adaptive(small_text(&out.config).color),
            (light.into(), dark.into()),
            "{name}"
        );
    }
    let mut el = text("Hi");
    el.color = Some(ColorValue::Solid("#123456".into()));
    let out = normalize(&WidgetConfig::small(el), WidgetPlatform::Desktop);
    assert!(matches!(small_text(&out.config).color, Some(ColorValue::Solid(c)) if c == "#123456"));

    let out = normalize(
        &cfg(
            json!({"small": {"type": "vstack", "background": "systemBackground",
            "border": {"color": "separator", "width": 1}}}),
        ),
        WidgetPlatform::Desktop,
    );
    let WidgetElement::VStack(v) = out.config.small.unwrap() else {
        panic!("expected vstack")
    };
    match v.style.background {
        Some(BackgroundValue::Adaptive { light, dark }) => {
            assert_eq!((light.as_str(), dark.as_str()), ("#FFFFFF", "#000000"))
        }
        other => panic!("{other:?}"),
    }
    assert_eq!(v.style.border.unwrap().color, "#545458");

    let out = normalize(
        &cfg(
            json!({"entries": [{"at": 1, "small": {"type": "text", "content": "x", "color": "label"}}]}),
        ),
        WidgetPlatform::Desktop,
    );
    let WidgetElement::Text(t) = out.config.entries[0].small.clone().unwrap() else {
        panic!("expected text")
    };
    assert!(matches!(t.color, Some(ColorValue::Adaptive { .. })));
}

/// Given a `textStyle: title` text and a stack without spacing,
/// When normalized,
/// Then the style becomes fontSize 28 + regular weight (the style dropped) and spacing 0.
#[test]
fn text_style_and_stack_spacing_become_explicit() {
    let mut el = text("Hi");
    el.text_style = Some(TextStyle::Title);
    el.font_size = None;
    let t = small_text(&normalize(&WidgetConfig::small(el), WidgetPlatform::Desktop).config);
    assert!(t.text_style.is_none());
    assert_eq!(t.font_size, Some(28.0));
    assert!(matches!(t.font_weight, Some(FontWeight::Regular)));

    let c = WidgetConfig::small(vstack(vec![text("a").into(), text("b").into()]));
    let WidgetElement::VStack(v) = normalize(&c, WidgetPlatform::Ios).config.small.unwrap() else {
        panic!("expected vstack")
    };
    assert_eq!(v.spacing, Some(0.0));
}

/// Given an image with only a `url`,
/// When it is normalized for Apple and Android, then again with `data` filled,
/// Then only Apple (no fetch in the widget) needs a prefetch, and only until `data` is set;
/// a symbol image never does.
#[test]
fn image_url_prefetch_degradation_by_platform_and_data() {
    let url_only = cfg(json!({"small": {"type": "image", "url": "https://x/a.png"}}));
    assert_eq!(
        normalize(&url_only, WidgetPlatform::Ios).degraded,
        ["image.url:prefetch-required"]
    );
    assert!(normalize(&url_only, WidgetPlatform::Android)
        .degraded
        .is_empty());
    let with_data =
        cfg(json!({"small": {"type": "image", "url": "https://x/a.png", "data": "QQ=="}}));
    assert!(normalize(&with_data, WidgetPlatform::Ios)
        .degraded
        .is_empty());
    let no_url = cfg(json!({"small": {"type": "image", "systemName": "star"}}));
    assert!(!normalize(&no_url, WidgetPlatform::Ios)
        .degraded
        .iter()
        .any(|d| d.contains("prefetch")));
}

/// Given configs using nested children, entries, config features, images and assets,
/// When `validate_config` runs per platform,
/// Then Windows lists exactly the degraded / unsupported paths, iOS (full renderer,
/// `image.url` prefetched) has none, Android flags only the SF-symbol name, `asset` is
/// full where there is an extension bundle, and an empty config warns nowhere.
#[test]
fn config_warnings_by_platform() {
    let c = cfg(json!({
        "small": {"type": "vstack", "children": [
            {"type": "zstack", "background": {"gradientType": "linear", "colors": ["#000", "#fff"]}},
            {"type": "timer", "targetDate": "2030-01-01T00:00:00Z"},
            {"type": "canvas", "width": 10, "height": 10, "elements": [{"draw": "path", "d": "M0 0"}]},
            {"type": "text", "content": "x", "privacySensitive": true, "accessibilityLabel": "X"},
            {"type": "text", "content": "y", "privacySensitive": false, "accessibilityLabel": ""}
        ]},
        "entries": [{"at": 1, "medium": {"type": "shape", "shapeType": "circle"}}],
        "source": {"url": "https://a"}
    }));
    let w = found(&validate_config(&c, WidgetPlatform::Windows));
    let want = [
        ("small/vstack[0]", "zstack", "degraded"),
        ("small/vstack[0]", "background.gradient", "degraded"),
        ("small/vstack[1]", "timer", "degraded"),
        ("small/vstack[1]", "timer.live", "degraded"),
        ("small/vstack[2]", "canvas", "degraded"),
        ("small/vstack[2]", "canvas.path", "degraded"),
        ("small/vstack[3]", "style.privacySensitive", "unsupported"),
        ("small/vstack[3]", "style.accessibilityLabel", "unsupported"),
        ("entries", "config.entries", "degraded"),
        ("entries[0].medium", "shape", "degraded"),
        ("source", "config.source", "unsupported"),
    ];
    for (p, e, s) in want {
        assert!(
            w.contains(&(p.into(), e.into(), s)),
            "missing {p} {e} {s} in {w:?}"
        );
    }
    assert_eq!(w.len(), want.len(), "{w:?}");

    let c = cfg(json!({
        "small": {"type": "image", "url": "https://example.com/a.png", "size": 32},
        "medium": {"type": "image", "url": "https://x/a.png", "systemName": "star"},
        "large": {"type": "image", "url": "", "systemName": ""},
        "strings": {"en": {"a": "b"}}
    }));
    assert!(validate_config(&c, WidgetPlatform::Ios).is_empty());
    assert_eq!(
        found(&validate_config(&c, WidgetPlatform::Android)),
        vec![("medium".into(), "image.systemName".into(), "degraded")]
    );

    let c = cfg(json!({"small": {"type": "image", "asset": "logo", "data": "AAAA"}}));
    for p in [
        WidgetPlatform::Ios,
        WidgetPlatform::Macos,
        WidgetPlatform::Android,
    ] {
        assert!(validate_config(&c, p).is_empty(), "{p:?}");
    }
    for p in [WidgetPlatform::Desktop, WidgetPlatform::Windows] {
        assert_eq!(
            found(&validate_config(&c, p)),
            vec![("small".into(), "image.asset".into(), "degraded")]
        );
    }

    assert!(validate_config(&WidgetConfig::default(), WidgetPlatform::Windows).is_empty());
}

/// Given SF Symbol names (known, unknown, heuristic),
/// When a non-Apple host looks them up and draws them,
/// Then a known name hits the table (Material + emoji), an unknown one gets a Material
/// name from its words and a generic glyph, the SVG box is the size (min 12) with the
/// glyph at 0.72 of it, and `rasterize` turns it into a PNG data URI.
#[test]
fn icon_lookup_then_svg_then_png() {
    let r = resolve_sf_symbol("heart.fill");
    assert_eq!(r.material, "favorite");
    assert_ne!(r.emoji, "h");
    assert_eq!(sf_symbol_material("heart.fill"), "favorite");
    assert!(!sf_symbol_emoji("heart.fill").is_empty());
    assert_ne!(sf_symbol_emoji("heart.fill"), "xyzzy");

    let r = resolve_sf_symbol("totally.unknown.glyph");
    assert_eq!(r.emoji, "•");
    assert!(!r.material.is_empty());
    assert_eq!(sf_symbol_material("paper.plane-x.fill"), "paper_plane_x");
    assert_eq!(sf_symbol_material(".fill"), "circle");

    let svg = icon_svg("heart.fill", 20.0, "#ff0000");
    assert!(svg.contains(r#"width="20""#), "{svg}");
    assert!(
        svg.contains(r#"font-size="14.399999999999999""#) || svg.contains(r#"font-size="14.4""#),
        "{svg}"
    );
    assert!(svg.contains("#ff0000"));
    assert!(svg.contains(sf_symbol_emoji("heart.fill")));
    assert!(icon_svg("x", 4.0, "#000").contains(r#"width="12""#));

    #[cfg(feature = "rasterize")]
    {
        let uri =
            tauri_plugin_widgets::icons::icon_png_data_uri("heart.fill", 24.0, "#000").unwrap();
        assert!(
            uri.starts_with("data:image/png;base64,") && uri.len() > 100,
            "{uri}"
        );
    }
}
