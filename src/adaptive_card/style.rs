//! Shared token helpers: container style, size/weight/color buckets, flex widths.

use crate::models::{
    ButtonElement, CanvasElement, ChartElement, ColorValue, ContainerElement, DateElement,
    DividerElement, ElementStyle, FontWeight, GaugeElement, GridElement, HStackElement,
    ImageElement, LabelElement, LinkElement, ListElement, PaddingValue, ProgressElement,
    ShapeElement, TextAlignment, TextElement, TimerElement, ToggleElement, VStackElement,
    WidgetElement, ZStackElement,
};
use serde_json::{json, Value};

/// Column width of a row child. A numeric AC weight is a share of the whole row (the JS
/// renderer: `flex-basis` = weight / sum of weights), so it squeezes `auto` siblings
/// ("$12.50" -> "$1…"); weights are emitted only when the flex siblings differ (`weighted`),
/// otherwise a flex child is "stretch" (only the free space).
pub(super) fn flex_width(c: &WidgetElement, weighted: bool) -> Value {
    match flex_of(c).filter(|f| *f > 0.0) {
        None => json!("auto"),
        Some(f) if weighted => json!((f * 100.0).round() as u64),
        Some(_) => json!("stretch"),
    }
}

/// Whether the flex children of a row differ in weight (then [`flex_width`] keeps weights).
pub(super) fn flex_weighted(children: &[WidgetElement]) -> bool {
    let mut flex = children.iter().filter_map(flex_of).filter(|f| *f > 0.0);
    flex.next()
        .is_some_and(|first| flex.any(|f| (f - first).abs() > f64::EPSILON))
}

fn flex_of(e: &WidgetElement) -> Option<f64> {
    style_of(e)?.flex
}

/// `layoutPriority` of a child (stack column widths).
pub(super) fn priority_of(e: &WidgetElement) -> Option<f64> {
    style_of(e)?.layout_priority
}

/// Takes all the width a row offers, as on Apple / desktop: a linear progress, a
/// `frame.maxWidth: infinity`, or a stack holding one. Its row column then gets "stretch"
/// instead of "auto" (an auto column shrank empty progress columns to nothing).
pub(super) fn fills_width(e: &WidgetElement) -> bool {
    let infinite = style_of(e)
        .and_then(|s| s.frame.as_ref())
        .is_some_and(|f| matches!(f.max_width, Some(crate::models::FrameDimension::Infinity)));
    infinite
        || match e {
            WidgetElement::Progress(p) => {
                !matches!(p.bar_style, Some(crate::models::ProgressStyle::Circular))
            }
            // A raster stretched to its column: an "auto" column would take the picture's
            // full width and squeeze the text beside it ("Revenu e").
            WidgetElement::Canvas(_) => !fixed_canvas(e),
            WidgetElement::Chart(_) => true,
            WidgetElement::VStack(VStackElement { children, .. })
            | WidgetElement::HStack(HStackElement { children, .. }) => {
                children.iter().any(fills_width)
            }
            _ => false,
        }
}

/// Widest canvas drawn at its own size on the Board (~270 px medium card): a wider one
/// takes the rest of its row instead, leaving room for the text beside it.
const FIXED_CANVAS_MAX_PX: f64 = 96.0;

/// A small canvas drawn at its own `width` × `height` (an icon, a lamp): no `flex`, no
/// `maxWidth: infinity`, at most [`FIXED_CANVAS_MAX_PX`] wide.
pub(super) fn fixed_canvas(e: &WidgetElement) -> bool {
    matches!(e, WidgetElement::Canvas(c)
        if c.width > 0.0 && c.width <= FIXED_CANVAS_MAX_PX && c.height > 0.0)
        && flex_of(e).is_none()
        && !style_of(e)
            .and_then(|s| s.frame.as_ref())
            .is_some_and(|f| matches!(f.max_width, Some(crate::models::FrameDimension::Infinity)))
}

/// Shared style of any element (`None` for `spacer`).
pub(super) fn style_of(e: &WidgetElement) -> Option<&ElementStyle> {
    match e {
        WidgetElement::VStack(VStackElement { style, .. })
        | WidgetElement::HStack(HStackElement { style, .. })
        | WidgetElement::ZStack(ZStackElement { style, .. })
        | WidgetElement::Grid(GridElement { style, .. })
        | WidgetElement::Container(ContainerElement { style, .. })
        | WidgetElement::Text(TextElement { style, .. })
        | WidgetElement::Image(ImageElement { style, .. })
        | WidgetElement::Progress(ProgressElement { style, .. })
        | WidgetElement::Gauge(GaugeElement { style, .. })
        | WidgetElement::Button(ButtonElement { style, .. })
        | WidgetElement::Toggle(ToggleElement { style, .. })
        | WidgetElement::Divider(DividerElement { style, .. })
        | WidgetElement::Date(DateElement { style, .. })
        | WidgetElement::Chart(ChartElement { style, .. })
        | WidgetElement::List(ListElement { style, .. })
        | WidgetElement::Link(LinkElement { style, .. })
        | WidgetElement::Shape(ShapeElement { style, .. })
        | WidgetElement::Timer(TimerElement { style, .. })
        | WidgetElement::Canvas(CanvasElement { style, .. })
        | WidgetElement::Label(LabelElement { style, .. })
        | WidgetElement::Repeat(crate::models::RepeatElement { style, .. })
        | WidgetElement::Use(crate::models::UseElement { style, .. }) => Some(style),
        WidgetElement::Spacer(_) | WidgetElement::Unknown(_) => None,
    }
}

/// `"12px"` for AC pixel sizes.
pub(super) fn px(v: f64) -> String {
    format!("{}px", v.max(0.0).round() as i64)
}

/// Empty block of a fixed height (vertical margin / gap emulation).
fn v_gap(h: f64) -> Value {
    json!({"type": "Container", "spacing": "None", "minHeight": px(h), "items": []})
}

/// Style every element gets after its own conversion: `frame.minHeight` (AC `minHeight`)
/// and `margin` (fixed-height blocks above / below, fixed-width columns beside).
/// `offsetX/Y`, `rotation`, `scale`, `accentable`, `frame.minWidth` have no AC form.
pub(super) fn apply_common(mut v: Value, style: &ElementStyle) -> Value {
    if let Some(min_h) = style
        .frame
        .as_ref()
        .and_then(|f| f.min_height)
        .filter(|h| *h > 0.0)
    {
        if !matches!(v["type"].as_str(), Some("Container" | "ColumnSet")) {
            v = json!({"type": "Container", "spacing": "None", "items": [v]});
        }
        v["minHeight"] = json!(px(min_h));
    }
    if let Some(m) = &style.margin {
        let (t, b, l, r) = match *m {
            PaddingValue::Uniform(u) => (u, u, u, u),
            PaddingValue::Edges {
                top,
                bottom,
                leading,
                trailing,
            } => (
                top.unwrap_or(0.0),
                bottom.unwrap_or(0.0),
                leading.unwrap_or(0.0),
                trailing.unwrap_or(0.0),
            ),
        };
        if t > 0.0 || b > 0.0 {
            let mut items = Vec::new();
            if t > 0.0 {
                items.push(v_gap(t));
            }
            items.push(v);
            if b > 0.0 {
                items.push(v_gap(b));
            }
            v = json!({"type": "Container", "spacing": "None", "items": items});
        }
        if l > 0.0 || r > 0.0 {
            let mut cols = Vec::new();
            if l > 0.0 {
                cols.push(json!({"type": "Column", "width": px(l), "items": []}));
            }
            cols.push(
                json!({"type": "Column", "width": "stretch", "spacing": "None", "items": [v]}),
            );
            if r > 0.0 {
                cols.push(
                    json!({"type": "Column", "width": px(r), "spacing": "None", "items": []}),
                );
            }
            v = json!({"type": "ColumnSet", "spacing": "None", "columns": cols});
        }
    }
    v
}

fn push_id_token(obj: &mut Value, token: &str) {
    match obj.get("id").and_then(|v| v.as_str()) {
        Some(id) if !id.is_empty() => {
            if id.split(';').any(|p| p == token) {
                return;
            }
            obj["id"] = json!(format!("{id};{token}"));
        }
        _ => {
            obj["id"] = json!(token);
        }
    }
}

pub(super) fn apply_gap_id(obj: &mut Value, spacing: Option<f64>) {
    let Some(s) = spacing else {
        return;
    };
    if s <= 0.0 {
        return;
    }
    // Adaptive Cards layout spacing (pt buckets) — keep gap id for debug tooling.
    let ac = if s < 4.0 {
        "Small"
    } else if s < 10.0 {
        "Default"
    } else if s < 16.0 {
        "Medium"
    } else {
        "Large"
    };
    obj["spacing"] = json!(ac);
    push_id_token(obj, &format!("gap:{}", s.round() as i64));
}

/// A background as an image (AC has no colour for a container, only styles whose host
/// palettes also recolour the text): a gradient PNG, or a 1x1 PNG of the exact colour
/// stretched (`cover`; the Board draws `repeat` one tile per pixel: a core-minute per
/// close on a Large card). `{light, dark}` takes the transpile theme's one. Without
/// `rasterize` the background is dropped (its colour stays in `id`).
pub(super) fn apply_container_style(obj: &mut Value, style: &ElementStyle) {
    let Some(bg) = &style.background else {
        return;
    };
    let image = match bg {
        crate::models::BackgroundValue::Gradient(g) => {
            crate::rasterize::gradient_to_png_data_uri(g)
                .ok()
                .map(|uri| json!({ "url": uri, "fillMode": "cover" }))
        }
        _ => background_hex(bg)
            .and_then(|hex| crate::rasterize::solid_png_data_uri(&hex))
            .map(|uri| json!({ "url": uri, "fillMode": "cover" })),
    };
    if let Some(image) = image {
        obj["backgroundImage"] = image;
    }
    if let Some(hex) = background_hex(bg) {
        push_id_token(obj, &format!("card:{hex}"));
    }
}

pub(super) fn apply_container_style_to_wrapper(obj: &mut Value, style: &ElementStyle) {
    // Rasterized zstack Image cannot take Container style; still stamp color id for composites.
    if let Some(bg) = &style.background {
        if let Some(hex) = background_hex(bg) {
            push_id_token(obj, &format!("card:{hex}"));
        }
    }
}

fn background_hex(bg: &crate::models::BackgroundValue) -> Option<String> {
    match bg {
        crate::models::BackgroundValue::Solid(s) => {
            let s = s.trim();
            if s.starts_with('#') {
                Some(s.to_ascii_lowercase())
            } else {
                None
            }
        }
        crate::models::BackgroundValue::Adaptive { light, dark } => {
            let s = if super::light_theme() { light } else { dark }.trim();
            if s.starts_with('#') {
                Some(s.to_ascii_lowercase())
            } else {
                None
            }
        }
        crate::models::BackgroundValue::Gradient(g) => g
            .stops
            .first()
            .map(|s| &s.color)
            .or(g.colors.first())
            .map(|c| c.trim().to_ascii_lowercase())
            .filter(|c| c.starts_with('#')),
    }
}

pub(super) fn size_bucket(font_size: Option<f64>) -> &'static str {
    match font_size {
        Some(s) if s <= 12.0 => "Small",
        Some(s) if s <= 16.0 => "Default",
        Some(s) if s <= 22.0 => "Medium",
        Some(s) if s <= 32.0 => "Large",
        Some(_) => "ExtraLarge",
        None => "Default",
    }
}

pub(super) fn img_size_bucket(size: Option<f64>) -> &'static str {
    match size {
        Some(s) if s <= 24.0 => "Small",
        Some(s) if s <= 48.0 => "Medium",
        Some(_) => "Large",
        None => "Medium",
    }
}

pub(super) fn weight_token(w: Option<&FontWeight>) -> &'static str {
    match w {
        Some(FontWeight::Bold)
        | Some(FontWeight::Semibold)
        | Some(FontWeight::Heavy)
        | Some(FontWeight::Black) => "Bolder",
        Some(FontWeight::Light) | Some(FontWeight::Thin) | Some(FontWeight::Ultralight) => {
            "Lighter"
        }
        _ => "Default",
    }
}

pub(super) fn align(a: Option<&TextAlignment>) -> Option<&'static str> {
    match a {
        Some(TextAlignment::Leading) => Some("Left"),
        Some(TextAlignment::Center) => Some("Center"),
        Some(TextAlignment::Trailing) => Some("Right"),
        None => None,
    }
}

/// The colour of `c` for the transpile theme (a `{light, dark}` pair takes that side).
fn themed(c: &ColorValue) -> &str {
    match c {
        ColorValue::Solid(s) => s,
        ColorValue::Adaptive { light, dark } => {
            if super::light_theme() {
                light
            } else {
                dark
            }
        }
    }
}

/// Map IR colors (the shared grammar, [`crate::models::parse_color`]) to Adaptive Card
/// host-themed tokens; hex and the fixed hues → `None` (the caller approximates).
/// "Light" is the host's white text: on a light host grey / secondary text is Default.
pub(super) fn ac_color(color: Option<&ColorValue>) -> Option<&'static str> {
    match crate::models::parse_color(themed(color?))?.as_str() {
        "accent" => Some("Accent"),
        // "Dark" text on dark Widgets Board / goldens is invisible — use Default.
        "label" => Some("Default"),
        "secondaryLabel" | "tertiaryLabel" if super::light_theme() => Some("Default"),
        "secondaryLabel" | "tertiaryLabel" => Some("Light"),
        _ => None,
    }
}

/// Exact colour for composite hints: the hex as written (lower case; `#rrggbbaa` when it
/// carries alpha or is `transparent`), another name (`systemRed`, …) as the theme's hex.
/// `None` for an invalid string and for the host-themed names of [`ac_color`].
pub(super) fn color_hex(color: Option<&ColorValue>) -> Option<String> {
    let raw = themed(color?);
    let canonical = crate::models::parse_color(raw)?;
    if canonical.starts_with('#') {
        return Some(if matches!(raw.len(), 4 | 7) {
            raw.to_ascii_lowercase()
        } else {
            canonical
        });
    }
    if ac_color(color).is_some() {
        return None;
    }
    let (light, dark) = crate::models::named_color_pair(&canonical)?;
    Some(if super::light_theme() { light } else { dark }.to_ascii_lowercase())
}

/// Approximate hex → AC semantic (for labels / progress style hints).
pub(super) fn approx_hex_semantic(color: Option<&ColorValue>) -> Option<&'static str> {
    let hex = color_hex(color)?;
    let (r, g, b) = parse_hex_rgb(&hex)?;
    let max = r.max(g).max(b) as f32;
    let min = r.min(g).min(b) as f32;
    let luma = 0.299 * r as f32 + 0.587 * g as f32 + 0.114 * b as f32;
    let sat = max - min;
    // Near-black / slate / gray (e.g. #94a3b8), not Accent: the host's white ("Light") on a
    // dark host, its dark Default on a light one unless the grey is pale.
    if luma < 60.0 || sat < 50.0 {
        let pale = luma > 160.0;
        return Some(if super::light_theme() && !pale {
            "Default"
        } else {
            "Light"
        });
    }
    if luma > 200.0 && sat < 30.0 {
        return Some("Light");
    }
    let (rf, gf, bf) = (r as f32, g as f32, b as f32);
    if rf > gf + 30.0 && rf > bf + 30.0 {
        return Some("Attention");
    }
    if gf > rf + 20.0 && gf > bf + 20.0 {
        return Some("Good");
    }
    if bf > rf + 20.0 && bf > gf + 10.0 {
        return Some("Accent");
    }
    if rf > 180.0 && gf > 120.0 && bf < 100.0 {
        return Some("Warning");
    }
    Some("Default")
}

/// RGB of a grammar hex (alpha ignored).
fn parse_hex_rgb(hex: &str) -> Option<(u8, u8, u8)> {
    let h = crate::models::parse_color(hex)?;
    let byte = |i: usize| u8::from_str_radix(h.get(i..i + 2)?, 16).ok();
    Some((byte(1)?, byte(3)?, byte(5)?))
}

/// Media / SF-ish glyphs often missing in SVG fonts → ASCII stand-ins.
pub(super) fn sanitize_button_label(label: &str) -> String {
    let t = label.trim();
    match t {
        "⏮" | "⏮️" => "Prev".into(),
        "⏭" | "⏭️" => "Next".into(),
        "⏸" | "⏸️" => "Pause".into(),
        "▶" | "▶️" | "⏯" => "Play".into(),
        "⏹" | "⏹️" => "Stop".into(),
        "⌫" => "BS".into(),
        "±" => "+/-".into(),
        "÷" => "/".into(),
        "×" => "x".into(),
        "−" => "-".into(),
        _ => {
            let mut s = t.to_string();
            for (from, to) in [
                ("⏮", "Prev"),
                ("⏭", "Next"),
                ("⏸", "Pause"),
                ("▶", "Play"),
                ("⌫", "BS"),
                ("±", "+/-"),
                ("÷", "/"),
                ("×", "x"),
                ("−", "-"),
            ] {
                if s.contains(from) {
                    s = s.replace(from, to);
                }
            }
            s
        }
    }
}

pub(super) fn sf_symbol_glyph(name: &str) -> &'static str {
    crate::icons::sf_symbol_emoji(name)
}

/// Shared SF Symbol → emoji/glyph map for Adaptive Cards and rasterized zstacks.
pub(crate) fn sf_symbol_glyph_public(name: &str) -> &'static str {
    crate::icons::sf_symbol_emoji(name)
}
