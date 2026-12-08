//! Corpus: IR -> Adaptive Card 1.5 (`src/adaptive_card`). Golden cards under
//! `tests/snapshots/adaptive` (`UPDATE_SNAPSHOTS=1` records the v2 ones), the `tests/cases`
//! sweep, and per-field mapping vectors.

use serde_json::{json, Value};
use std::fs;
use std::path::PathBuf;
use tauri_plugin_widgets::adaptive_card::{
    ac_data_key, ac_template_key, board_card, literal, to_adaptive_card, to_adaptive_card_for_size,
    validate_card_structure, with_now,
};
use tauri_plugin_widgets::models::{parse_color, text, WidgetConfig, WidgetElement};

fn fixtures_dir() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures")
}

fn snapshots_dir() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/snapshots/adaptive")
}

fn load_config(rel: &str) -> WidgetConfig {
    let path = fixtures_dir().join(rel);
    let raw = fs::read_to_string(&path).unwrap_or_else(|e| panic!("read {}: {e}", path.display()));
    // Fixtures may contain explicit nulls — strip via Value first.
    let v: Value = serde_json::from_str(&raw).expect("json");
    serde_json::from_value(v).unwrap_or_else(|e| panic!("parse {rel}: {e}"))
}

/// First body element of the card for one element, transpiled at a pinned "now".
fn body0(now: u64, v: Value) -> Value {
    let el: WidgetElement = serde_json::from_value(v).unwrap();
    with_now(now, || to_adaptive_card(&el)).card["body"][0].clone()
}

/// A real card passes the structure check and each broken invariant of AC 1.5 (object,
/// `type`, `version`, `body` array, unique ids) is caught. Store keys are per widget.
#[test]
fn transpiled_card_passes_structure_check_and_broken_ones_fail() {
    assert_eq!(ac_template_key("w"), "ac:template:w");
    assert_eq!(ac_data_key("w"), "ac:data:w");
    let ok = to_adaptive_card(&text("x").into()).card;
    assert!(validate_card_structure(&ok).is_ok());
    for bad in [
        json!([]),
        json!({"type": "X", "version": "1.5", "body": []}),
        json!({"type": "AdaptiveCard", "version": "1.4", "body": []}),
        json!({"type": "AdaptiveCard", "version": "1.5"}),
        json!({"type": "AdaptiveCard", "version": "1.5", "body": {}}),
        json!({"type": "AdaptiveCard", "version": "1.5", "body": [{"id": "gap:6"}, {"id": "gap:6"}]}),
    ] {
        assert!(validate_card_structure(&bad).is_err(), "{bad}");
    }
}

/// Nodes AC has no element for: zstack flattens, canvas / chart rasterize into an
/// Image data URI (`rasterize`), and the card stays valid either way.
#[test]
fn non_ac_nodes_flatten_or_rasterize() {
    let cfg: WidgetConfig = serde_json::from_value(json!({
        "version": 1,
        "small": {"type": "vstack", "children": [
            {"type": "text", "content": "hi"},
            {"type": "canvas", "width": 10, "height": 10, "elements": []},
            {"type": "zstack", "children": [{"type": "text", "content": "a"}]}
        ]}
    }))
    .unwrap();
    let result = to_adaptive_card_for_size(&cfg, "small").unwrap();
    let body = serde_json::to_string(&result.card["body"]).unwrap();
    assert!(body.contains("Container") || body.contains("Image") || body.contains("TextBlock"));
    validate_card_structure(&result.card).unwrap();

    #[cfg(feature = "rasterize")]
    {
        let cfg: WidgetConfig = serde_json::from_value(json!({
            "version": 1,
            "small": {"type": "chart", "chartType": "bar", "chartData": [
                {"label": "a", "value": 1}, {"label": "b", "value": 2}
            ]}
        }))
        .unwrap();
        let result = to_adaptive_card_for_size(&cfg, "small").unwrap();
        assert!(result.skipped.is_empty(), "{:?}", result.skipped);
        assert_eq!(result.card["body"][0]["type"], "Image");
        let url = result.card["body"][0]["url"].as_str().unwrap();
        assert!(url.starts_with("data:image/png;base64,"));
    }
}

#[test]
fn weather_small_matches_golden_or_writes_hint() {
    let cfg = load_config("presets/weather.json");
    let result = to_adaptive_card_for_size(&cfg, "small").unwrap();
    let golden_path = snapshots_dir().join("weather.small.json");
    if !golden_path.exists() {
        fs::create_dir_all(snapshots_dir()).unwrap();
        let pretty = serde_json::to_string_pretty(&result.card).unwrap();
        fs::write(&golden_path, pretty).unwrap();
        // First run creates golden — still assert structure.
        validate_card_structure(&result.card).unwrap();
        return;
    }
    let expected: Value = serde_json::from_str(&fs::read_to_string(&golden_path).unwrap()).unwrap();
    assert_eq!(
        result.card, expected,
        "adaptive card drift — update tests/snapshots/adaptive/weather.small.json if intentional"
    );
}

/// Given every committed `tests/snapshots/adaptive` card but the `v2-*` ones (checked by
/// `v2_cases_match_snapshots`), when its `tests/cases` case is transpiled as
/// `gen-adaptive-snapshots` does (pinned clock, case theme), then the card equals the file:
/// a mapping change cannot leave a snapshot stale. Nothing is rasterized in them, with or
/// without the `rasterize` feature.
#[test]
fn every_adaptive_snapshot_equals_the_generator_output() {
    use tauri_plugin_widgets::adaptive_card::snapshot_card;
    let root = PathBuf::from(env!("CARGO_MANIFEST_DIR"));
    let mut drift = Vec::new();
    for entry in fs::read_dir(snapshots_dir()).unwrap() {
        let path = entry.unwrap().path();
        let name = path.file_stem().unwrap().to_string_lossy().to_string();
        if name.starts_with("v2-") {
            continue;
        }
        let case_path = root.join(format!("tests/cases/{name}.json"));
        let Ok(raw) = fs::read_to_string(&case_path) else {
            drift.push(format!("{name}: no tests/cases/{name}.json"));
            continue;
        };
        let case: Value = serde_json::from_str(&raw).unwrap();
        let cfg = load_config(&format!("{}.json", case["fixture"].as_str().unwrap()));
        let size = case["size"].as_str().unwrap_or("small");
        let card = snapshot_card(&cfg, size, case["theme"] == "light")
            .unwrap_or_else(|| panic!("{name}: no card"))
            .card;
        let expected: Value = serde_json::from_str(&fs::read_to_string(&path).unwrap()).unwrap();
        if card != expected {
            drift.push(name);
        }
    }
    assert!(
        drift.is_empty(),
        "stale adaptive snapshots (cargo run --bin gen-adaptive-snapshots): {drift:?}"
    );
}

/// The Windows golden cards (`ADAPTIVE_OUT=… gen-adaptive-snapshots`, rasterize on) carry the
/// canvas / chart / gauge as real PNGs: the PreviewHost draws exactly what the Board gets.
/// Once the generator wrote the structural (unrasterized) card there too, and every Windows
/// golden with a canvas, chart or gauge was recorded empty.
#[test]
#[cfg(feature = "rasterize")]
fn shot_cards_carry_rasterized_elements() {
    let out = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join("adaptive-shots");
    let _ = fs::remove_dir_all(&out);
    for case in ["canvas.small", "chart-mix.medium", "gauge-square.small"] {
        let status = std::process::Command::new(env!("CARGO_BIN_EXE_gen-adaptive-snapshots"))
            .env("ADAPTIVE_OUT", &out)
            .env("CASE", case)
            .stdout(std::process::Stdio::null())
            .status()
            .expect("run gen-adaptive-snapshots");
        assert!(status.success(), "{case}: {status}");
        let card: Value =
            serde_json::from_str(&fs::read_to_string(out.join(format!("{case}.json"))).unwrap())
                .unwrap();
        let mut strings = Vec::new();
        card_strings(&card, &mut strings);
        // A drawn element, not a 1x1 colour fill (those are short).
        assert!(
            strings
                .iter()
                .any(|s| s.starts_with("data:image/png;base64,") && s.len() > 160),
            "{case}: no rasterized image in the shot card"
        );
    }
}

/// Replace rasterized PNG data URIs (font-dependent bytes) so snapshots hold across
/// machines. A 1x1 colour PNG (background, track) is plain bytes and stays: the windows-js
/// goldens draw it.
#[cfg(feature = "rasterize")]
fn redact_png(v: &mut Value) {
    match v {
        Value::String(s) if s.starts_with("data:image/png;base64,") && s.len() > 160 => {
            *s = "data:image/png;base64,<png>".into();
        }
        Value::Array(a) => a.iter_mut().for_each(redact_png),
        Value::Object(o) => o.values_mut().for_each(redact_png),
        _ => {}
    }
}

/// v2 IR fields -> AC 1.5 (`UPDATE_SNAPSHOTS=1` records). Needs `rasterize`: charts,
/// shapes, tracks and gradients become (redacted) Image data URIs.
#[test]
#[cfg(feature = "rasterize")]
fn v2_cases_match_snapshots() {
    let update = std::env::var("UPDATE_SNAPSHOTS").is_ok_and(|v| v == "1");
    let cases = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/cases");
    let mut drift = Vec::new();
    for name in [
        "v2-text.medium",
        "v2-layout.medium",
        "v2-controls.medium",
        "v2-chart.medium",
        "v2-shapes.medium",
        "v2-progress.small",
    ] {
        let case: Value =
            serde_json::from_str(&fs::read_to_string(cases.join(format!("{name}.json"))).unwrap())
                .unwrap();
        let cfg = load_config(&format!("{}.json", case["fixture"].as_str().unwrap()));
        let size = case["size"].as_str().unwrap();
        // 2027-01-15: fixtures use past times, so the result does not move with the clock.
        let light = case["theme"] == "light";
        let result = with_now(1_800_000_000_000, || {
            tauri_plugin_widgets::adaptive_card::with_light_theme(light, || {
                to_adaptive_card_for_size(&cfg, size)
            })
        })
        .unwrap();
        validate_card_structure(&result.card).unwrap();
        assert!(result.skipped.is_empty(), "{name}: {:?}", result.skipped);
        let mut card = result.card;
        redact_png(&mut card);
        let path = snapshots_dir().join(format!("{name}.json"));
        let pretty = serde_json::to_string_pretty(&card).unwrap();
        if update || !path.exists() {
            fs::write(&path, pretty).unwrap();
            continue;
        }
        let expected: Value = serde_json::from_str(&fs::read_to_string(&path).unwrap()).unwrap();
        if expected != card {
            drift.push(name);
        }
    }
    assert!(
        drift.is_empty(),
        "adaptive drift (UPDATE_SNAPSHOTS=1 to accept): {drift:?}"
    );
}

#[test]
fn v2_mapping_details() {
    let card = |v: Value| body0(1_500, v);
    // hstack spaceBetween: stretch filler columns between the children.
    let h = card(
        json!({"type": "hstack", "justify": "spaceBetween", "children": [
        {"type": "text", "content": "a"}, {"type": "text", "content": "b"}]}),
    );
    let widths: Vec<_> = h["columns"]
        .as_array()
        .unwrap()
        .iter()
        .map(|c| c["width"].clone())
        .collect();
    assert_eq!(widths, vec![json!("auto"), json!("stretch"), json!("auto")]);
    // text + spacer + text: the leading text takes the whole gap, the spacer column is
    // empty. Two stretch columns split it in half ("3 new followers today" wrapped onto
    // three lines in User Profile on the Board).
    let g = card(json!({"type": "hstack", "children": [
        {"type": "text", "content": "a"}, {"type": "spacer"}, {"type": "text", "content": "b"}]}));
    let widths: Vec<_> = g["columns"]
        .as_array()
        .unwrap()
        .iter()
        .map(|c| c["width"].clone())
        .collect();
    assert_eq!(
        widths,
        vec![json!("stretch"), json!("auto"), json!("auto")],
        "{g}"
    );
    // A leading spacer still pushes the rest to the end.
    let e = card(json!({"type": "hstack", "children": [
        {"type": "spacer"}, {"type": "text", "content": "b"}]}));
    assert_eq!(e["columns"][0]["width"], "stretch", "{e}");
    // A spacer in a vstack takes only the height left over (none in a full Board card): a
    // blank text line pushed Traffic Light's bottom row half out of the medium card.
    let s = card(json!({"type": "vstack", "children": [
        {"type": "text", "content": "a"}, {"type": "spacer"}, {"type": "text", "content": "b"}]}));
    assert_eq!(
        s["items"][1],
        json!({"type": "Container", "spacing": "None", "height": "stretch", "items": []}),
        "{s}"
    );
    // vstack end: leading filler + bottom alignment.
    let v = card(
        json!({"type": "vstack", "justify": "end", "children": [{"type": "text", "content": "a"}]}),
    );
    assert_eq!(v["verticalContentAlignment"], "Bottom");
    assert_eq!(v["items"][0]["height"], "stretch");
    // layoutPriority: the top-priority child keeps its size, others stretch.
    let p = card(json!({"type": "hstack", "children": [
        {"type": "text", "content": "keep", "layoutPriority": 1}, {"type": "text", "content": "shrink"}]}));
    assert_eq!(p["columns"][0]["width"], "auto");
    assert_eq!(p["columns"][1]["width"], "stretch");
    // A chart / canvas beside text takes the rest of the row, not its raster's width
    // (an "auto" chart column squeezed "Revenue" to "Revenu e").
    for pic in [
        json!({"type": "chart", "chartType": "line", "chartData": [{"label": "a", "value": 1}, {"label": "b", "value": 2}]}),
        json!({"type": "canvas", "width": 120, "height": 40, "elements": []}),
    ] {
        let r = card(json!({"type": "hstack", "children": [
            {"type": "text", "content": "Revenue"}, pic.clone()]}));
        assert_eq!(r["columns"][0]["width"], "auto", "{pic}");
        assert_eq!(r["columns"][1]["width"], "stretch", "{pic}");
    }
    // A small canvas (lamp, icon) is a picture of its own size in an "auto" column: a
    // stretched one took half the card (Traffic Light, text cut off on the Board).
    let r = card(json!({"type": "hstack", "children": [
        {"type": "canvas", "width": 48, "height": 48, "elements": []},
        {"type": "text", "content": "Revenue"}]}));
    assert_eq!(r["columns"][0]["width"], "auto");
    // Without `rasterize` a canvas is no picture at all.
    #[cfg(feature = "rasterize")]
    {
        let img = &r["columns"][0]["items"][0];
        assert_eq!(
            [&img["size"], &img["width"], &img["height"]],
            [&json!("Auto"), &json!("48px"), &json!("48px")]
        );
    }
    // A circular gauge is a fixed 40 px picture (sized for the Board card), not one that
    // takes its raster's width: three of them squeezed the text column beside them
    // (Battery "Est. Remainin g").
    // Without `rasterize` a gauge is no picture either.
    #[cfg(feature = "rasterize")]
    {
        let g = card(json!({"type": "hstack", "children": [
            {"type": "gauge", "value": 0.5, "currentValueLabel": "50%", "gaugeStyle": "circular"},
            {"type": "text", "content": "Est. Remaining", "flex": 1}]}));
        let img = &g["columns"][0]["items"][0];
        assert_eq!(
            (&img["type"], &img["width"], &img["height"]),
            (&json!("Image"), &json!("40px"), &json!("40px")),
            "{g}"
        );
    }
    // flex: a weighted column takes its % of the whole row and squeezes `auto` siblings
    // ("$12.50" -> "$1…"), so flex is "stretch" unless the flex siblings differ.
    let widths = |v: Value| -> Vec<Value> {
        card(v)["columns"]
            .as_array()
            .unwrap()
            .iter()
            .map(|c| c["width"].clone())
            .collect()
    };
    let t = |flex: Option<f64>| match flex {
        Some(f) => json!({"type": "text", "content": "x", "flex": f}),
        None => json!({"type": "text", "content": "$12.50"}),
    };
    for (children, want) in [
        (
            vec![t(Some(1.0)), t(None)],
            vec![json!("stretch"), json!("auto")],
        ),
        (
            vec![t(Some(2.0)), t(Some(2.0)), t(None)],
            vec![json!("stretch"), json!("stretch"), json!("auto")],
        ),
        (
            vec![t(Some(1.0)), t(Some(2.0))],
            vec![json!(100), json!(200)],
        ),
        (
            vec![t(Some(0.0)), t(None)],
            vec![json!("auto"), json!("auto")],
        ),
    ] {
        let v = json!({"type": "hstack", "children": children});
        assert_eq!(widths(v.clone()), want, "{v}");
    }
    // background: the exact colour as an image, no `emphasis` style (its light palette made
    // Default text dark on the dark Board).
    for bg in [
        json!("#336699"),
        json!({"light": "#fafafa", "dark": "#101010"}),
    ] {
        let c = card(json!({"type": "vstack", "background": bg, "children": []}));
        assert_eq!(c.get("style"), None, "{c}");
    }
    // text: lineLimit -> maxLines; styled -> RichTextBlock TextRun.
    let t = card(json!({"type": "text", "content": "x", "lineLimit": 3}));
    assert_eq!(
        (t["maxLines"].clone(), t["wrap"].clone()),
        (json!(3), json!(true))
    );
    let r = card(json!({"type": "text", "content": "x", "italic": true, "strikethrough": true}));
    assert_eq!(r["type"], "RichTextBlock");
    assert_eq!(r["inlines"][0]["italic"], true);
    assert_eq!(r["inlines"][0]["strikethrough"], true);
    // monospacedDigit: a monospace font only when the text is all digits.
    for (content, mono) in [
        ("12:05", true),
        ("12,345.67", true),
        ("Total 5", false),
        ("12 apples", false),
        ("...", false),
    ] {
        let m = card(json!({"type": "text", "content": content, "monospacedDigit": true}));
        assert_eq!(
            m.get("fontType") == Some(&json!("Monospace")),
            mono,
            "{content}: {m}"
        );
    }
    // button: variant / disabled.
    let b = card(
        json!({"type": "button", "label": "Go", "variant": "prominent", "disabled": true, "action": "go"}),
    );
    assert_eq!(b["actions"][0]["style"], "positive");
    assert_eq!(b["actions"][0]["isEnabled"], false);
    // progress startAt/endAt at now = 1500 -> half.
    let pr = card(json!({"type": "progress", "value": 0, "startAt": 1000, "endAt": 2000}));
    assert_eq!(pr["items"][0]["columns"][0]["width"], 50);
    // margin + minHeight wrappers.
    let mg = card(
        json!({"type": "text", "content": "x", "margin": {"top": 4, "leading": 8}, "frame": {"minHeight": 30}}),
    );
    assert_eq!(mg["type"], "ColumnSet");
    assert_eq!(mg["columns"][0]["width"], "8px");
    let inner = &mg["columns"][1]["items"][0];
    assert_eq!(inner["items"][0]["minHeight"], "4px");
    assert_eq!(inner["items"][1]["minHeight"], "30px");
    // image: palette primary color, fallback glyph, circle clip, content mode.
    let i = card(
        json!({"type": "image", "url": "https://x/y.png", "clipShape": "circle", "contentMode": "center"}),
    );
    assert_eq!(
        (i["style"].clone(), i["size"].clone()),
        (json!("Person"), json!("Auto"))
    );
    let f = card(json!({"type": "image", "fallbackSystemName": "photo"}));
    assert_ne!(f["text"], "•");
    // asset: no bundle on the Board — url / data draw instead, nothing -> placeholder.
    let a = card(json!({"type": "image", "asset": "logo", "url": "https://x/logo.png"}));
    assert_eq!(
        (a["type"].clone(), a["url"].clone()),
        (json!("Image"), json!("https://x/logo.png"))
    );
    let a = card(json!({"type": "image", "asset": "logo", "data": "AAAA"}));
    assert_eq!(a["url"], "data:image/png;base64,AAAA");
    let a = card(json!({"type": "image", "asset": "logo"}));
    assert_eq!(a["text"], "•");
}

/// Timer text at a pinned "now" (2001-01-01T00:00:00Z): ISO targets with offsets,
/// fractions and date-only parse, whole minutes that stay true until the Board redraws
/// (a countdown rounds up, its last minute is `<1 min`; `showHours` changes nothing), the
/// countdown stops at zero / shows `completedText`, counts up, starts at `startDate`;
/// an unparsable date is shown as written.
#[test]
fn timer_text_vectors() {
    const NOW: u64 = 978_307_200_000;
    let t = |v: Value| -> String {
        let mut v = v;
        v["type"] = json!("timer");
        let card = body0(NOW, v);
        card["text"]
            .as_str()
            .unwrap_or_else(|| panic!("{card}"))
            .to_string()
    };
    let target = "2001-01-01T00:01:05Z";
    for (v, want) in [
        (json!({"targetDate": target}), "2 min"),
        (json!({"targetDate": target, "showHours": true}), "2 min"),
        (json!({"targetDate": "2001-01-01T01:02:05Z"}), "1 h 03 min"),
        (
            json!({"targetDate": "2001-01-01T02:01:05.5+02:00"}),
            "2 min",
        ),
        (
            json!({"targetDate": "2000-12-31T23:30:00-0130"}),
            "1 h 00 min",
        ),
        (json!({"targetDate": "2001-01-02"}), "24 h 00 min"),
        (
            json!({"targetDate": "2000-12-31T23:59:00Z", "completedText": "Done"}),
            "Done",
        ),
        (json!({"targetDate": "2000-12-31T23:59:00Z"}), "0:00"),
        (
            json!({"targetDate": "2000-12-31T23:59:00Z", "counting": "up"}),
            "1 min",
        ),
        (
            json!({"targetDate": target, "startDate": "2001-01-01T00:01:00Z"}),
            "<1 min",
        ),
        (json!({"targetDate": "soon"}), "soon"),
        (json!({"targetDate": "nope"}), "nope"),
        (json!({"targetDate": "2001-13-01"}), "2001-13-01"),
    ] {
        assert_eq!(t(v.clone()), want, "{v}");
    }
}

/// Given a date element at a pinned now (2026-12-06 07:30 UTC),
/// when it is transpiled for the Board,
/// then `time` / `date` / no style become the card's own `{{TIME()}}` / `{{DATE()}}`
/// (the Board formats them in the user's locale and zone; the ISO is normalized to the
/// whole-second UTC form those functions take), `relative` / `offset` / `timer` are the
/// whole-minute text at now (the Board has no clock), and an unparsable date stays as it
/// is. The User Profile preset showed `2026-12-06T07:26:15.960Z` on the Board.
#[test]
fn date_text_vectors() {
    const NOW: u64 = 1_796_542_200_000;
    let d = |date: &str, style: Option<&str>| -> String {
        let mut v = json!({"type": "date", "date": date});
        if let Some(s) = style {
            v["dateStyle"] = json!(s);
        }
        let card = body0(NOW, v);
        card["text"]
            .as_str()
            .unwrap_or_else(|| panic!("{card}"))
            .to_string()
    };
    let iso = "2026-12-06T07:26:15.960Z";
    for (date, style, want) in [
        (iso, Some("time"), "{{TIME(2026-12-06T07:26:15Z)}}"),
        (iso, Some("date"), "{{DATE(2026-12-06T07:26:15Z, SHORT)}}"),
        (
            "2026-12-06T09:26:15+02:00",
            None,
            "{{DATE(2026-12-06T07:26:15Z, SHORT)}} {{TIME(2026-12-06T07:26:15Z)}}",
        ),
        (iso, Some("relative"), "3 min ago"),
        (iso, Some("offset"), "3 min ago"),
        ("2026-12-06T07:29:30Z", Some("relative"), "now"),
        ("2026-12-06T09:45:00Z", Some("relative"), "in 2 h"),
        ("2026-12-03T07:00:00Z", Some("relative"), "3 d ago"),
        ("2028-12-06T07:30:00Z", Some("relative"), "in 2 y"),
        (iso, Some("timer"), "3 min"),
        ("2026-12-06T09:00:00Z", Some("timer"), "1 h 30 min"),
        ("someday", Some("time"), "someday"),
    ] {
        assert_eq!(d(date, style), want, "{date} {style:?}");
    }
    // The card is drawn again when the text moves: 07:30:15.960 ("4 min ago"), just after 07:45 ("in 1 h"),
    // 07:30:30 for a timer counting down to 07:31:30 (2 min, then 1 min).
    const MIN: u64 = 60_000;
    for (date, style, next) in [
        (iso, "relative", NOW + 15_960),
        ("2026-12-06T09:45:00Z", "relative", NOW + 15 * MIN + 1),
        ("2026-12-06T07:31:30Z", "timer", NOW + 30_000),
        ("2026-12-06T07:28:30Z", "timer", NOW + 30_000),
    ] {
        let cfg: WidgetConfig = serde_json::from_value(json!({
            "small": {"type": "date", "date": date, "dateStyle": style}
        }))
        .unwrap();
        let (_, at) = board_card(&cfg, None, NOW, "en", None).unwrap();
        assert_eq!(at, Some(next), "{date} {style}");
    }
}

/// Every string in `v` except the card's own `$when` (written by the transpiler).
fn card_strings<'a>(v: &'a Value, out: &mut Vec<&'a str>) {
    match v {
        Value::String(s) => out.push(s),
        Value::Array(items) => items.iter().for_each(|c| card_strings(c, out)),
        Value::Object(map) => map
            .iter()
            .filter(|(k, _)| k.as_str() != "$when")
            .for_each(|(_, c)| card_strings(c, out)),
        _ => {}
    }
}

/// AC: the Board expands the card with adaptivecards-templating, which evaluates `${…}` in
/// every string and fails the whole card on a backtick inside one. Resolved app data must
/// come out as written, so a string holding `${` carries `\${` and `` \` `` (the form a round
/// trip through the real engine 2.3.1 returns unchanged); strings without `${` are left
/// alone (the engine does not touch them).
#[test]
fn resolved_text_with_template_markers_is_escaped_for_the_board() {
    let cfg: WidgetConfig = serde_json::from_value(json!({
        "data": {"name": "${1+1} `x`", "url": "app://${x}", "plain": "a `b` \\ c"},
        "small": {"type": "vstack", "children": [
            {"type": "text", "content": "Hi {{data.name}}"},
            {"type": "text", "content": "{{data.plain}}"},
            {"type": "button", "label": "{{data.name}}", "url": "{{data.url}}"},
            {"type": "list", "items": [{"text": "{{data.name}}"}]}
        ]}
    }))
    .unwrap();
    let (r, _) = board_card(&cfg, None, 0, "en", None).unwrap();
    let mut strings = Vec::new();
    card_strings(&r.card, &mut strings);
    for want in [
        r"Hi \${1+1} \`x\`",
        r"\${1+1} \`x\`",
        r"app://\${x}",
        "a `b` \\ c",
    ] {
        assert!(strings.contains(&want), "{want:?} not in {}", r.card);
    }
    for s in &strings {
        let bare = s.replace("\\${", "").replace("\\`", "");
        assert!(!bare.contains("${"), "unescaped ${{ in {s:?}");
        assert!(
            !(s.contains("${") && bare.contains('`')),
            "unescaped ` in {s:?}"
        );
    }
    // Vectors checked against adaptivecards-templating 2.3.1 (expand(literal(s)) == s).
    for (s, want) in [
        ("plain", "plain"),
        ("a `b` \\ $ {x}", "a `b` \\ $ {x}"),
        ("${x}", r"\${x}"),
        ("$${x}", r"$\${x}"),
        (r"\${x}", r"\\${x}"),
        ("`${`", r"\`\${\`"),
        ("C:\\t ${", r"C:\t \${"),
    ] {
        assert_eq!(literal(s), want, "{s:?}");
    }
}

/// Fixture sweep: the weather preset is one Container in a valid card, and every
/// `tests/cases` fixture transpiles to a structurally valid card.
#[test]
fn fixtures_transpile_to_valid_cards() {
    let cfg = load_config("presets/weather.json");
    let result = to_adaptive_card_for_size(&cfg, "small").expect("small layout");
    validate_card_structure(&result.card).unwrap();
    assert_eq!(result.card["body"].as_array().unwrap().len(), 1);
    assert_eq!(result.card["body"][0]["type"], "Container");

    let cases_dir = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/cases");
    let mut checked = 0;
    for entry in fs::read_dir(&cases_dir).unwrap().flatten() {
        let path = entry.path();
        if path.extension().and_then(|e| e.to_str()) != Some("json") {
            continue;
        }
        let case: Value = serde_json::from_str(&fs::read_to_string(&path).unwrap()).unwrap();
        let fixture = case["fixture"].as_str().unwrap_or("");
        let size = case["size"].as_str().unwrap_or("small");
        if !fixtures_dir().join(format!("{fixture}.json")).exists() {
            continue;
        }
        let cfg = load_config(&format!("{fixture}.json"));
        let Some(result) = to_adaptive_card_for_size(&cfg, size) else {
            continue;
        };
        validate_card_structure(&result.card).unwrap_or_else(|e| panic!("{}: {e}", path.display()));
        checked += 1;
    }
    assert!(checked > 10, "only {checked} cases transpiled");
}

/// Every `backgroundImage` of a card, recursively.
fn background_images<'a>(v: &'a Value, out: &mut Vec<&'a Value>) {
    match v {
        Value::Object(m) => {
            if let Some(bg) = m.get("backgroundImage") {
                out.push(bg);
            }
            m.values().for_each(|x| background_images(x, out));
        }
        Value::Array(a) => a.iter().for_each(|x| background_images(x, out)),
        _ => {}
    }
}

/// Given the Fitness preset at every size (a solid card background and progress bars),
/// when it is transpiled,
/// then no solid-colour `backgroundImage` is tiled (`repeat*`): the Widgets Board drew a
/// 1x1 PNG repeated over a 300x462 Large card as one tile per pixel and, on every Board
/// close, burnt a full core for a minute or more (Windows 11 VM; the desktop session could
/// not even start a process meanwhile). `cover` stretches the one pixel: same colour, one draw.
#[test]
fn solid_backgrounds_are_stretched_not_tiled() {
    let cfg = load_config("presets/fitness.json");
    let mut seen = 0;
    for size in ["small", "medium", "large"] {
        let Some(result) = to_adaptive_card_for_size(&cfg, size) else {
            continue;
        };
        let mut bgs = Vec::new();
        background_images(&result.card, &mut bgs);
        for bg in bgs {
            seen += 1;
            let mode = bg["fillMode"].as_str().unwrap_or("cover");
            assert!(
                !mode.starts_with("repeat"),
                "{size}: tiled background {mode}"
            );
        }
    }
    assert!(seen > 0, "fitness has solid backgrounds");
}

/// Given an empty text (a blank calendar cell, a button whose label comes from state),
/// when it is transpiled,
/// then its TextBlock still has a text: the Board reports `Required property "text" is
/// missing from TextBlock` for `""` (Windows 11 VM, Calendar and Social presets). A
/// no-break space keeps the cell's line height and draws nothing.
#[test]
fn empty_text_is_a_no_break_space_not_missing() {
    for v in [
        json!({"type": "text", "content": ""}),
        json!({"type": "text", "content": "", "fontWeight": "bold", "italic": true}),
    ] {
        let mut texts = Vec::new();
        fn walk<'a>(v: &'a Value, out: &mut Vec<&'a Value>) {
            match v {
                Value::Object(m) => {
                    if matches!(
                        m.get("type").and_then(Value::as_str),
                        Some("TextBlock" | "TextRun")
                    ) {
                        out.push(&v["text"]);
                    }
                    m.values().for_each(|x| walk(x, out));
                }
                Value::Array(a) => a.iter().for_each(|x| walk(x, out)),
                _ => {}
            }
        }
        let el: WidgetElement = serde_json::from_value(v.clone()).unwrap();
        let card = to_adaptive_card(&el).card;
        walk(&card, &mut texts);
        assert!(!texts.is_empty(), "{v}");
        for t in texts {
            assert_eq!(t, "\u{a0}", "{v}");
        }
    }
}

/// Given a zstack badge (a shape with a letter on it) transpiled with nothing rasterized
/// (the snapshot cards, or a raster failure),
/// when the shape becomes its placeholder,
/// then the placeholder takes no room (`isVisible: false`), so the letter is not pushed a
/// line down by an invisible no-break space (upcoming-payments badge, Windows snapshots).
#[test]
fn unrasterized_placeholder_takes_no_room() {
    let el: WidgetElement = serde_json::from_value(json!({"type": "zstack", "children": [
        {"type": "shape", "shapeType": "circle", "size": 24, "fill": "#22c55e"},
        {"type": "text", "content": "N"}
    ]}))
    .unwrap();
    let card = tauri_plugin_widgets::rasterize::without_raster(|| to_adaptive_card(&el).card);
    let mut placeholders = Vec::new();
    fn walk<'a>(v: &'a Value, out: &mut Vec<&'a Value>) {
        match v {
            Value::Object(m) => {
                if m.get("type").and_then(Value::as_str) == Some("TextBlock")
                    && m.get("text")
                        .and_then(Value::as_str)
                        .is_some_and(|t| t.trim_matches('\u{a0}').is_empty())
                {
                    out.push(v);
                }
                m.values().for_each(|x| walk(x, out));
            }
            Value::Array(a) => a.iter().for_each(|x| walk(x, out)),
            _ => {}
        }
    }
    walk(&card, &mut placeholders);
    assert!(!placeholders.is_empty(), "{card}");
    for p in placeholders {
        assert_eq!(p["isVisible"], json!(false), "{p}");
    }
}

/// Given the shared color corpus (`tests/fixtures/decode/colors.json`, the grammar of the
/// Swift, Kotlin and TS decoders),
/// when each string colours a text element and the card is transpiled,
/// then an invalid one (`Label`, `danger`, `" #fff"`, `#12345`, …) leaves the text as if it
/// had no colour, and a valid hex one (alpha included: `#f008`, `#00ff0080`) carries its
/// exact `#rrggbbaa` value in the `fg:` hint.
#[test]
fn color_corpus_maps_like_every_decoder() {
    let raw = fs::read_to_string(fixtures_dir().join("decode/colors.json")).unwrap();
    let corpus: Value = serde_json::from_str(&raw).unwrap();
    let plain = body0(0, json!({"type": "text", "content": "x"}));
    // `fg:#…` of a card text -> canonical `#rrggbbaa`.
    let fg = |card: &Value| -> Option<String> {
        let id = card["id"]
            .as_str()?
            .strip_prefix("fg:#")?
            .to_ascii_lowercase();
        let long: String = if matches!(id.len(), 3 | 4) {
            id.chars().flat_map(|c| [c, c]).collect()
        } else {
            id
        };
        Some(format!(
            "#{long}{}",
            if long.len() == 6 { "ff" } else { "" }
        ))
    };
    for case in corpus["cases"].as_array().unwrap() {
        let (input, expected) = (case[0].as_str().unwrap(), case[1].as_str());
        assert_eq!(parse_color(input).as_deref(), expected, "{input:?}");
        let card = body0(0, json!({"type": "text", "content": "x", "color": input}));
        match expected {
            None => assert_eq!(card, plain, "invalid {input:?} must count as unset"),
            Some(e) if e.starts_with('#') => {
                assert_eq!(fg(&card).as_deref(), Some(e), "hex {input:?}: {card}")
            }
            Some(_) => {}
        }
    }
}
