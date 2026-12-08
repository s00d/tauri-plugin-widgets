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
/// Then Windows lists exactly the degraded / unsupported paths (`source` is full: the host
/// fetches for the Board), iOS (full renderer,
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
    // Every platform reads `asset` (bundle and / or image store): no warning anywhere.
    for p in [
        WidgetPlatform::Ios,
        WidgetPlatform::Macos,
        WidgetPlatform::Android,
        WidgetPlatform::Desktop,
        WidgetPlatform::Windows,
    ] {
        assert!(validate_config(&c, p).is_empty(), "{p:?}");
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

    // A table name draws its Material glyph (filled instance for `.fill`), the em box the square.
    let svg = icon_svg("heart.fill", 20.0, "#ff0000");
    assert!(svg.contains(r#"width="20""#), "{svg}");
    assert!(
        svg.contains(r#"font-size="20""#) && svg.contains(r#"y="20""#),
        "{svg}"
    );
    assert!(
        svg.contains(r#"font-family="Material Symbols Outlined Fill""#),
        "{svg}"
    );
    assert!(svg.contains("&#xe87e;"), "favorite's codepoint: {svg}");
    assert!(svg.contains("#ff0000"));
    assert!(icon_svg("heart", 20.0, "#000").contains(r#"font-family="Material Symbols Outlined""#));
    // An unknown name keeps the emoji fallback at 0.72 of the box.
    let svg = icon_svg("totally.unknown.glyph", 20.0, "#000");
    assert!(
        svg.contains("•")
            && (svg.contains(r#"font-size="14.4"#) || svg.contains(r#"font-size="14.399"#)),
        "{svg}"
    );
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

/// Given every row of the shared table (`src/icons.rs`, the one Android mirrors), when its
/// glyph is looked up and rasterized, then the bundled subset has it and it draws ink; `.fill`
/// draws the filled instance (more ink), like Android.
#[test]
fn every_table_icon_is_a_material_glyph() {
    use tauri_plugin_widgets::icons::material_glyph;
    let src = include_str!("../../src/icons.rs");
    let names: Vec<&str> = src
        .lines()
        .filter_map(|l| l.trim().strip_prefix("(\"")?.split('"').next())
        .collect();
    assert!(names.len() > 100, "{}", names.len());
    let missing: Vec<&&str> = names
        .iter()
        .filter(|n| material_glyph(n).is_none())
        .collect();
    assert!(missing.is_empty(), "{missing:?}");
    assert!(material_glyph("totally.unknown.glyph").is_none());

    #[cfg(feature = "rasterize")]
    {
        let ink = |name: &str| {
            let png =
                tauri_plugin_widgets::rasterize::svg_to_png(&icon_svg(name, 48.0, "#000"), 1.0)
                    .unwrap();
            let pix = resvg::tiny_skia::Pixmap::decode_png(&png).unwrap();
            pix.pixels().iter().filter(|p| p.alpha() > 128).count()
        };
        for n in &names {
            assert!(ink(n) > 20, "{n} drew no glyph");
        }
        assert!(ink("star.fill") > ink("star") * 5 / 4);
    }
}

/// Given a config with bad values (ADR 0001): a newer element, a known element with a bad
/// field, a fractional `at`, a whole-float `at` and `limit`, a string `requires.resolve`,
/// When the store gate parses it, validates it and writes it back,
/// Then nothing is rejected: bad values take their defaults, whole floats are integers,
/// the elements are stored exactly as sent and each one is a warning, not an error.
#[test]
fn bad_values_are_defaults_and_warnings() {
    let newer =
        json!({"type": "hologram", "glow": 1, "children": [{"type": "text", "content": "x"}]});
    let bad_text = json!({"type": "text", "content": "c", "fontWeight": "heaviest"});
    let repeat = json!({"type": "repeat", "each": "data.l", "limit": 3.0,
        "template": {"type": "text", "content": "{{item}}"}});
    let c = cfg(json!({
        "version": 2.0,
        "small": {"type": "vstack", "children": [newer, bad_text, repeat]},
        "entries": [{"at": 950.5}, {"at": 500.0, "small": {"type": "text", "content": "e"}}],
        "requires": {"resolve": "9"},
        "source": {"url": 5},
    }));
    assert_eq!(c.version, 2);
    assert_eq!(c.entries.iter().map(|e| e.at).collect::<Vec<_>>(), [500]);
    assert!(c.requires.as_ref().is_some_and(|r| r.resolve.is_none()));
    assert!(c.source.is_none());
    let stored = serde_json::to_value(&c).unwrap();
    assert_eq!(stored["small"]["children"][0], newer);
    assert_eq!(stored["small"]["children"][1], bad_text);
    assert_eq!(stored["small"]["children"][2]["limit"], 3);

    let w = validate_config(&c, WidgetPlatform::Ios);
    let unknown = |p: &str| (p.to_string(), "unknown".to_string(), "unsupported");
    assert_eq!(
        found(&w),
        [unknown("small/vstack[0]"), unknown("small/vstack[1]")]
    );
    assert!(w[0].note.contains("`hologram`") && w[1].note.contains("`text`"));
    // An `at` past 2^53 - 1 is no whole number of the contract.
    let far = cfg(json!({"entries": [{"at": 9_007_199_254_740_992u64}]}));
    assert!(far.entries.is_empty());
}

/// Given a known `text` element with a misspelled field (`fontSizee`), a newer element
/// type, and then a clean config,
/// When the app sets each through `setWidgetConfig`,
/// Then the stored config lacks the misspelled field and the outcome names it in `ignored`
/// (a JSON pointer, ADR 0012 decision 6); the unknown element is stored as sent and is not
/// reported; a clean config reports nothing.
#[test]
fn unknown_fields_of_known_elements_are_reported() {
    let app = crate::common::App::clean();
    let set = |config: serde_json::Value| {
        app.ok(
            "set_widget_config",
            json!({"widgetId": "typo", "skipReload": true, "config": config}),
        )
    };
    let out = set(json!({"small": {"type": "text", "content": "x", "fontSizee": 3}}));
    assert_eq!(out["written"], json!(true), "{out}");
    assert_eq!(out["ignored"], json!(["/small/fontSizee"]), "{out}");
    let stored = app.ok("get_widget_config", json!({"widgetId": "typo"}));
    assert_eq!(stored["small"]["content"], json!("x"), "{stored}");
    assert!(stored["small"].get("fontSizee").is_none(), "{stored}");

    // Nested: the pointer runs through `children` by index; a dropped default (`null`) is
    // not reported.
    let out = set(json!({"small": {"type": "vstack", "children": [
        {"type": "text", "content": "a"},
        {"type": "text", "content": "b", "a/b": 1, "nope": null}
    ]}}));
    assert_eq!(out["ignored"], json!(["/small/children/1/a~1b"]), "{out}");

    let newer = json!({"type": "hologram", "glow": 1});
    let out = set(json!({"small": newer}));
    assert!(out.get("ignored").is_none(), "{out}");
    let stored = app.ok("get_widget_config", json!({"widgetId": "typo"}));
    assert_eq!(stored["small"], newer);

    let out = set(json!({"small": {"type": "text", "content": "y"}}));
    assert!(out.get("ignored").is_none(), "{out}");
}

/// Given one widget written through the commands and another through the Rust API,
/// When each gets the same data twice, then the same config twice, and the first one the
/// same instance list twice,
/// Then both paths store the same and emit the same events (ADR 0012 structure 5/6, one
/// write core): the first write stores, pushes and reloads; the unchanged second one
/// stores nothing and reloads nothing, the push still goes to open windows; the config
/// outcomes are equal; an unchanged instance list reloads nothing.
#[test]
fn command_and_rust_api_share_one_write_path() {
    use crate::common::{App, Event, DEFAULT_GROUP};
    let app = App::clean();
    let names = |evs: Vec<Event>| evs.into_iter().map(|e| e.name).collect::<Vec<_>>();
    app.drain_events();
    let data = json!({"n": 1});

    let mut by_cmd = Vec::new();
    for _ in 0..2 {
        let r = app.ok("set_widget_data", json!({"widgetId": "cmd", "data": data}));
        assert_eq!(r, json!(true));
        by_cmd.push(names(app.drain_events()));
    }
    let mut by_rust = Vec::new();
    let mut changed = Vec::new();
    for _ in 0..2 {
        changed.push(
            app.widget()
                .set_widget_data("rust", &data, None, None)
                .unwrap(),
        );
        by_rust.push(names(app.drain_events()));
    }
    assert_eq!(changed, [true, false]);
    assert_eq!(by_cmd, by_rust);
    assert!(by_cmd[0].contains(&"widget-reload"), "{by_cmd:?}");
    assert_eq!(by_cmd[1], ["widget-data-push"], "{by_cmd:?}");
    assert_eq!(
        app.ok("get_items", json!({"key": "data:cmd"})),
        app.ok("get_items", json!({"key": "data:rust"}))
    );

    let config = json!({"small": {"type": "text", "content": "same"}});
    let typed: WidgetConfig = serde_json::from_value(config.clone()).unwrap();
    for _ in 0..2 {
        let cmd = app.ok(
            "set_widget_config",
            json!({"widgetId": "cmd", "config": config, "skipReload": true}),
        );
        let cmd_events = names(app.drain_events());
        let rust = app
            .widget()
            .set_widget_config(&typed, DEFAULT_GROUP, "rust", true)
            .unwrap();
        assert_eq!(serde_json::to_value(rust).unwrap(), cmd);
        assert_eq!(cmd_events, names(app.drain_events()));
    }

    let list = json!([{"id": "a", "title": "A"}]);
    for i in 0..2 {
        app.ok(
            "set_widget_instances",
            json!({"widgetId": "cmd", "instances": list}),
        );
        let reloaded = names(app.drain_events()).contains(&"widget-reload");
        assert_eq!(reloaded, i == 0, "instances write {i}");
    }
}

/// Given a live timer with `alignment` (the Analog Clock centres its time), when the config
/// goes through the plugin's model, then the alignment reaches the renderers (it was dropped:
/// Android drew the time at the start).
#[test]
fn timer_alignment_survives_the_model() {
    let c = cfg(
        json!({ "small": { "type": "timer", "targetDate": "2030-01-01T00:00:00Z", "alignment": "center" } }),
    );
    let out = serde_json::to_value(&c).unwrap();
    assert_eq!(out["small"]["alignment"], "center", "{out}");
}

/// Given a port whose store keeps another form of the config than the one sent (Android
/// keeps Kotlin's preprocessed JSON; here the store files are rewritten that way, as the
/// widget extension writes them),
/// When the app sets the same config again, and once more after `set_items` overwrote it,
/// Then the first is not applied (no store write, no reload) and the second is (Rust compared with the stored form,
/// so on Android every identical config was applied again: a live clock re-sent ~100 KB
/// every tick and slowed the activity updates queued behind it).
#[test]
fn identical_config_is_a_no_op_when_the_store_keeps_another_form() {
    use crate::common::{sandbox, store_files, App};
    let app = App::clean();
    let config = json!({"small": {"type": "text", "content": "same"}});
    let set = || {
        app.ok(
            "set_widget_config",
            json!({"widgetId": "pre", "config": config}),
        )
    };
    assert_eq!(set()["written"], true);
    // Host writes reach the files from a writer thread (macOS); a reload waits for them.
    app.ok("reload_all_timelines", json!({}));

    // Stored values are envelopes (ADR 0015); the test reads them as the plugin does.
    let plain = |s: &str| {
        tauri_plugin_widgets::codec::text(s, tauri_plugin_widgets::codec::MAX_STORED_VALUE_BYTES)
            .unwrap()
            .into_owned()
    };
    let nonce_of = |m: &serde_json::Map<String, serde_json::Value>| {
        m.get("__meta_nonce__")
            .and_then(serde_json::Value::as_str)
            .and_then(|n| plain(n).parse::<u64>().ok())
            .unwrap_or(0)
    };
    let files = store_files(sandbox());
    let mut map = files
        .iter()
        .filter_map(|f| std::fs::read_to_string(f).ok())
        .filter_map(|s| serde_json::from_str::<serde_json::Map<String, serde_json::Value>>(&s).ok())
        .filter(|m| m.contains_key("config:pre"))
        .max_by_key(|m| nonce_of(m))
        .expect("the config reached a store file");
    let stored = plain(map["config:pre"].as_str().unwrap());
    // Another form: pretty and plain, as a 0.8.0 store or another writer leaves it.
    let other_form: serde_json::Value = serde_json::from_str(&stored).unwrap();
    let other_form = serde_json::to_string_pretty(&other_form).unwrap();
    let nonce = nonce_of(&map);
    map.insert("config:pre".into(), json!(other_form));
    map.insert("__meta_nonce__".into(), json!((nonce + 100).to_string()));
    // Only the files that hold the key (Linux keeps one file per group).
    for f in files
        .iter()
        .filter(|f| std::fs::read_to_string(f).is_ok_and(|s| s.contains("\"config:pre\"")))
    {
        std::fs::write(f, serde_json::to_string(&map).unwrap()).unwrap();
    }
    app.drain_events();

    let again = set();
    assert_eq!(again["written"], false, "{again}");
    assert!(
        !app.drain_events().iter().any(|e| e.name == "widget-reload"),
        "an identical config reloads nothing"
    );
    assert_eq!(
        app.ok("get_items", json!({"key": "config:pre"})),
        json!(other_form)
    );
    // Another write of the key through the plugin: the config is applied again.
    app.ok("set_items", json!({"key": "config:pre", "value": "{}"}));
    assert_eq!(set()["written"], true);
}

/// Given a canvas line whose tip comes from the entry (`bind` on a draw command, contract v5),
/// when the config goes through the typed model (`setWidgetConfig` stores it re-serialized),
/// then `bind` survives on every draw kind, so the resolvers can move the hands.
#[test]
fn draw_command_bind_survives_the_typed_model() {
    let bind = json!({"x2": "entry.l72.hx", "y2": "entry.l72.hy"});
    let kinds = [
        json!({"draw": "line", "x1": 1, "y1": 1, "x2": 1, "y2": 1, "bind": bind}),
        json!({"draw": "circle", "cx": 1, "cy": 1, "r": 1, "bind": {"r": "entry.r"}}),
        json!({"draw": "rect", "x": 0, "y": 0, "width": 1, "height": 1, "bind": {"width": "entry.w"}}),
        json!({"draw": "arc", "cx": 1, "cy": 1, "r": 1, "startAngle": 0, "endAngle": 90, "bind": {"endAngle": "entry.a"}}),
        json!({"draw": "text", "x": 0, "y": 0, "content": "a", "bind": {"x": "entry.x"}}),
        json!({"draw": "path", "d": "M0 0", "bind": {"d": "entry.d"}}),
    ];
    for cmd in kinds {
        let typed: tauri_plugin_widgets::models::CanvasDrawCommand =
            serde_json::from_value(cmd.clone()).unwrap();
        let back = serde_json::to_value(&typed).unwrap();
        assert_eq!(back["bind"], cmd["bind"], "{cmd}");
    }
}
