//! SF Symbol → cross-platform icon resolve (Material ligature + emoji fallback).
//!
//! Not SF Symbols outside Apple — similar glyphs only. Unknown names never fall
//! back to a random first letter (that looked broken); use a neutral bullet.

use std::sync::OnceLock;

/// Resolved icon for non-Apple hosts.
#[derive(Debug, Clone, Copy)]
pub struct IconRef {
    /// Material Symbols ligature / icon name (e.g. `favorite`).
    pub material: &'static str,
    /// Emoji / unicode glyph fallback when a font is unavailable.
    pub emoji: &'static str,
}

/// Resolve an SF Symbol-ish name to a Material + emoji pair.
pub fn resolve_sf_symbol(name: &str) -> IconRef {
    let n = normalize(name);
    if let Some(r) = table().get(n.as_str()).copied() {
        return r;
    }
    // Heuristic: cloud.sun.fill → cloud_sun / favorite-style material names.
    let material = heuristic_material(&n);
    IconRef {
        material: intern_material(material),
        emoji: "•",
    }
}

/// Emoji/glyph used by Adaptive Cards TextBlock and Desktop when no PNG bake.
pub fn sf_symbol_emoji(name: &str) -> &'static str {
    resolve_sf_symbol(name).emoji
}

/// Material Symbols ligature name.
pub fn sf_symbol_material(name: &str) -> &'static str {
    resolve_sf_symbol(name).material
}

/// The Material Symbols Outlined subset every non-Apple renderer draws icons with (Apache-2.0,
/// `android/src/main/assets/MATERIAL_SYMBOLS_LICENSE.txt`; `scripts/sh/material-symbols-subset.sh`).
/// Static instances at wght 400 / opsz 24; the em box (960 units) is the icon's square with
/// the baseline at its bottom.
pub const MATERIAL_FONT: &[u8] =
    include_bytes!("../android/src/main/assets/material_symbols_outlined.ttf");
/// The filled instance (FILL 1), for SF `….fill` names.
pub const MATERIAL_FONT_FILL: &[u8] =
    include_bytes!("../android/src/main/assets/material_symbols_outlined_fill.ttf");
/// Family name of [`MATERIAL_FONT`].
pub const MATERIAL_FAMILY: &str = "Material Symbols Outlined";
/// Family name of [`MATERIAL_FONT_FILL`] (renamed by the subset script, so font databases
/// tell the two instances apart).
pub const MATERIAL_FAMILY_FILL: &str = "Material Symbols Outlined Fill";
/// `name hex` per line: the codepoints of the subset.
pub const MATERIAL_CODEPOINTS: &str =
    include_str!("../android/src/main/assets/material_symbols.codepoints");

/// SF `….fill` (a `fill` segment) draws the filled instance, like the SF Symbol variant.
pub fn is_filled_symbol(name: &str) -> bool {
    normalize(name).split('.').any(|s| s == "fill")
}

/// `widget-src/generated/material-symbols.ts` (`pnpm codegen`): the desktop / island renderer's
/// copy of the table's glyphs and the two fonts (base64, for `@font-face` `data:` URLs).
pub fn emit_material_ts() -> String {
    use base64::Engine as _;
    let b64 = |b: &[u8]| base64::engine::general_purpose::STANDARD.encode(b);
    let mut rows: Vec<String> = ENTRIES
        .iter()
        .filter_map(|(sf, _, _)| {
            let (ch, family) = material_glyph(sf)?;
            Some(format!(
                "  {sf:?}: [0x{:x}, {}],",
                ch as u32,
                u8::from(family == MATERIAL_FAMILY_FILL)
            ))
        })
        .collect();
    rows.sort();
    format!(
        "// AUTO-GENERATED from src/icons.rs and android/src/main/assets by `pnpm codegen`. Do not edit.\n\
         // Material Symbols Outlined subset, Apache-2.0 (android/src/main/assets/MATERIAL_SYMBOLS_LICENSE.txt).\n\n\
         export const MATERIAL_FAMILY = {MATERIAL_FAMILY:?};\n\
         export const MATERIAL_FAMILY_FILL = {MATERIAL_FAMILY_FILL:?};\n\n\
         /** SF Symbol name → [codepoint, 1 = filled instance]. */\n\
         export const MATERIAL_GLYPHS: Record<string, [number, number]> = {{\n{}\n}};\n\n\
         export const MATERIAL_FONT_B64 = \"{}\";\n\
         export const MATERIAL_FONT_FILL_B64 = \"{}\";\n",
        rows.join("\n"),
        b64(MATERIAL_FONT),
        b64(MATERIAL_FONT_FILL),
    )
}

/// The Material glyph of an SF name in the shared table, with its font family; `None` for a
/// name outside the table (the caller draws the emoji fallback).
pub fn material_glyph(name: &str) -> Option<(char, &'static str)> {
    let material = table().get(normalize(name).as_str())?.material;
    let hex = MATERIAL_CODEPOINTS
        .lines()
        .find_map(|l| l.strip_prefix(material)?.strip_prefix(' '))?;
    let ch = char::from_u32(u32::from_str_radix(hex.trim(), 16).ok()?)?;
    Some((
        ch,
        if is_filled_symbol(name) {
            MATERIAL_FAMILY_FILL
        } else {
            MATERIAL_FAMILY
        },
    ))
}

fn normalize(name: &str) -> String {
    name.trim().to_ascii_lowercase()
}

fn heuristic_material(n: &str) -> String {
    let base = n
        .trim_end_matches(".fill")
        .trim_end_matches(".circle")
        .trim_end_matches(".square")
        .replace(['.', '-'], "_");
    if base.is_empty() {
        "circle".into()
    } else {
        base
    }
}

fn intern_material(s: String) -> &'static str {
    // Leak rare heuristic strings so IconRef stays 'static (widgets are long-lived).
    Box::leak(s.into_boxed_str())
}

static LOOKUP: OnceLock<std::collections::HashMap<&'static str, IconRef>> = OnceLock::new();

fn table() -> &'static std::collections::HashMap<&'static str, IconRef> {
    LOOKUP.get_or_init(|| {
        let mut m = std::collections::HashMap::new();
        for (sf, material, emoji) in ENTRIES {
            m.insert(*sf, IconRef { material, emoji });
        }
        m
    })
}

/// Curated SF → Material Symbols + emoji. Expand as presets need.
const ENTRIES: &[(&str, &str, &str)] = &[
    ("star", "star", "⭐"),
    ("star.fill", "star", "⭐"),
    ("heart", "favorite", "❤"),
    ("heart.fill", "favorite", "❤"),
    ("person", "person", "👤"),
    ("person.fill", "person", "👤"),
    ("person.2.fill", "group", "👥"),
    ("person.badge.plus", "person_add", "👤"),
    ("gear", "settings", "⚙"),
    ("gearshape", "settings", "⚙"),
    ("gearshape.fill", "settings", "⚙"),
    ("checkmark", "check", "✓"),
    ("checkmark.circle", "check_circle", "✓"),
    ("checkmark.circle.fill", "check_circle", "✓"),
    ("xmark", "close", "✕"),
    ("xmark.circle", "cancel", "✕"),
    ("plus", "add", "+"),
    ("plus.circle", "add_circle", "+"),
    ("minus", "remove", "−"),
    ("minus.circle", "do_not_disturb_on", "−"),
    ("bell", "notifications", "🔔"),
    ("bell.fill", "notifications", "🔔"),
    ("house", "home", "⌂"),
    ("house.fill", "home", "⌂"),
    ("magnifyingglass", "search", "🔍"),
    ("calendar", "calendar_today", "📅"),
    ("calendar.badge.clock", "event", "📅"),
    ("calendar.circle", "calendar_today", "📅"),
    ("clock", "schedule", "⏱"),
    ("clock.fill", "schedule", "⏱"),
    ("globe", "public", "🌐"),
    ("cloud.fill", "cloud", "☁"),
    ("cloud.sun.fill", "partly_cloudy_day", "⛅"),
    ("cloud.rain.fill", "rainy", "☔"),
    ("cloud.bolt.fill", "thunderstorm", "⚡"),
    ("cloud.bolt.rain.fill", "thunderstorm", "⛈"),
    ("sun.max.circle.fill", "wb_sunny", "☀"),
    ("diamond.fill", "diamond", "◆"),
    ("timer", "timer", "⏲"),
    ("square.grid.2x2", "apps", "▦"),
    ("lightbulb", "lightbulb", "💡"),
    ("lightbulb.fill", "lightbulb", "💡"),
    ("sun.max", "wb_sunny", "☀"),
    ("sun.max.fill", "wb_sunny", "☀"),
    ("moon.fill", "dark_mode", "☾"),
    ("moon.stars.fill", "clear_night", "☾"),
    ("bolt", "bolt", "⚡"),
    ("bolt.fill", "bolt", "⚡"),
    ("location.fill", "location_on", "⌂"),
    ("flame.fill", "local_fire_department", "🔥"),
    ("drop.fill", "water_drop", "●"),
    ("leaf.fill", "eco", "✿"),
    ("eye.fill", "visibility", "◉"),
    ("bubble.left.fill", "chat_bubble", "◑"),
    ("music.note", "music_note", "♪"),
    ("music.note.list", "queue_music", "♪"),
    ("hourglass", "hourglass_empty", "⏳"),
    ("hourglass.bottomhalf.filled", "hourglass_bottom", "⏳"),
    ("figure.run", "directions_run", "➤"),
    ("paintpalette.fill", "palette", "⚘"),
    ("quote.opening", "format_quote", "“"),
    ("bitcoinsign.circle.fill", "currency_bitcoin", "₿"),
    ("battery.100", "battery_full", "▮"),
    ("iphone", "phone_iphone", "▯"),
    ("ipad", "tablet_mac", "▭"),
    ("applewatch", "watch", "⌚"),
    ("airpodspro", "headphones", "○"),
    ("desktopcomputer", "desktop_windows", "▣"),
    ("internaldrive", "hard_drive", "■"),
    ("network", "lan", "≡"),
    ("envelope.fill", "mail", "✉"),
    ("envelope", "mail", "✉"),
    ("phone.fill", "call", "☎"),
    ("phone", "call", "☎"),
    ("message.fill", "message", "💬"),
    ("trash", "delete", "🗑"),
    ("trash.fill", "delete", "🗑"),
    ("folder", "folder", "📁"),
    ("folder.fill", "folder", "📁"),
    ("doc", "description", "📄"),
    ("doc.fill", "description", "📄"),
    ("photo", "photo", "🖼"),
    ("photo.fill", "photo", "🖼"),
    ("camera", "photo_camera", "📷"),
    ("camera.fill", "photo_camera", "📷"),
    ("map", "map", "🗺"),
    ("map.fill", "map", "🗺"),
    ("cart", "shopping_cart", "🛒"),
    ("cart.fill", "shopping_cart", "🛒"),
    ("creditcard", "credit_card", "💳"),
    ("creditcard.fill", "credit_card", "💳"),
    ("wifi", "wifi", "📶"),
    ("antenna.radiowaves.left.and.right", "cell_tower", "📡"),
    ("lock.fill", "lock", "🔒"),
    ("lock", "lock", "🔒"),
    ("lock.open.fill", "lock_open", "🔓"),
    ("key.fill", "key", "🔑"),
    ("paperplane.fill", "send", "➤"),
    ("arrow.right", "arrow_forward", "→"),
    ("arrow.left", "arrow_back", "←"),
    ("arrow.up", "arrow_upward", "↑"),
    ("arrow.down", "arrow_downward", "↓"),
    ("chevron.right", "chevron_right", "›"),
    ("chevron.left", "chevron_left", "‹"),
    ("chevron.up", "expand_less", "ˆ"),
    ("chevron.down", "expand_more", "ˇ"),
    ("info.circle", "info", "ℹ"),
    ("info.circle.fill", "info", "ℹ"),
    ("exclamationmark.triangle", "warning", "⚠"),
    ("exclamationmark.triangle.fill", "warning", "⚠"),
    ("play.fill", "play_arrow", "▶"),
    ("pause.fill", "pause", "⏸"),
    ("stop.fill", "stop", "⏹"),
    ("forward.fill", "fast_forward", "⏩"),
    ("backward.fill", "fast_rewind", "⏪"),
];

/// Tiny SVG that draws the emoji/glyph centered (works with resvg for Windows Board).
pub fn icon_svg(name: &str, size: f64, color: &str) -> String {
    let s = size.max(12.0);
    if let Some((ch, family)) = material_glyph(name) {
        // The em box is the icon square, the baseline its bottom edge.
        let x = s / 2.0;
        return format!(
            r##"<svg xmlns="http://www.w3.org/2000/svg" width="{s}" height="{s}" viewBox="0 0 {s} {s}">
  <text x="{x}" y="{s}" text-anchor="middle" font-family="{family}" font-size="{s}" fill="{color}">&#x{:x};</text>
</svg>"##,
            ch as u32
        );
    }
    let glyph = sf_symbol_emoji(name);
    let fs = s * 0.72;
    format!(
        r##"<svg xmlns="http://www.w3.org/2000/svg" width="{s}" height="{s}" viewBox="0 0 {s} {s}">
  <text x="50%" y="54%" dominant-baseline="middle" text-anchor="middle"
        font-size="{fs}" fill="{color}">{glyph}</text>
</svg>"##
    )
}

/// Rasterize an SF-ish name to a PNG `data:` URI (`rasterize` feature).
#[cfg(feature = "rasterize")]
pub fn icon_png_data_uri(name: &str, size: f64, color: &str) -> Result<String, String> {
    crate::rasterize::svg_to_data_uri(&icon_svg(name, size, color))
}
