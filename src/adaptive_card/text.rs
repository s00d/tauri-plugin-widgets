//! Text group: text / date / timer / label.

use crate::models::{
    DateElement, DateStyle, LabelElement, TextElement, TimerCounting, TimerElement,
};
use serde_json::{json, Value};

use super::style::{
    ac_color, align, approx_hex_semantic, color_hex, sf_symbol_glyph, size_bucket, weight_token,
};

pub(super) fn text(t: &TextElement) -> Value {
    let TextElement {
        content,
        font_size,
        font_weight,
        color,
        alignment,
        line_limit,
        underline,
        strikethrough,
        italic,
        monospaced_digit,
        ..
    } = t;
    let flag = |b: &Option<bool>| b.unwrap_or(false);
    let rich = flag(underline) || flag(strikethrough) || flag(italic);
    // AC has no tabular-figures switch: a monospace font only when the text is all digits.
    let mono = flag(monospaced_digit) && is_numeric(content);
    let mut obj = if rich {
        // TextBlock has no italic / underline / strikethrough: one styled TextRun.
        // RichTextBlock always wraps (no maxLines), so lineLimit is dropped here.
        let mut run = json!({
            "type": "TextRun",
            "text": content,
            "size": size_bucket(*font_size),
            "weight": weight_token(font_weight.as_ref()),
        });
        for (key, on) in [
            ("italic", italic),
            ("underline", underline),
            ("strikethrough", strikethrough),
        ] {
            if flag(on) {
                run[key] = json!(true);
            }
        }
        if let Some(c) = ac_color(color.as_ref()).or_else(|| approx_hex_semantic(color.as_ref())) {
            run["color"] = json!(c);
        }
        if mono {
            run["fontType"] = json!("Monospace");
        }
        json!({"type": "RichTextBlock", "inlines": [run]})
    } else {
        let wrap = !matches!(line_limit, Some(n) if *n <= 1);
        let mut obj = json!({
            "type": "TextBlock",
            "text": content,
            "wrap": wrap,
            "size": size_bucket(*font_size),
            "weight": weight_token(font_weight.as_ref()),
        });
        if let Some(n) = line_limit.filter(|n| *n > 1) {
            obj["maxLines"] = json!(n);
        }
        if let Some(c) = ac_color(color.as_ref()).or_else(|| approx_hex_semantic(color.as_ref())) {
            obj["color"] = json!(c);
        }
        if mono {
            obj["fontType"] = json!("Monospace");
        }
        obj
    };
    // Preserve exact hex for composite (muted slates stay slate, not AC "Light").
    if let Some(hex) = color_hex(color.as_ref()) {
        obj["id"] = json!(format!("fg:{hex}"));
    }
    if let Some(a) = align(alignment.as_ref()) {
        obj["horizontalAlignment"] = json!(a);
    }
    obj
}

/// Digits plus number punctuation only (`12,345.67`, `-3 %`, `12:05`).
fn is_numeric(s: &str) -> bool {
    s.chars().any(|c| c.is_ascii_digit())
        && s.chars()
            .all(|c| c.is_ascii_digit() || " .,:+-\u{2212}%$\u{20ac}\u{a3}/".contains(c))
}

/// `time` / `date` / no style: the card's own `{{TIME()}}` / `{{DATE()}}` (the Board formats
/// them in the user's locale and zone; they take whole-second UTC ISO only). `relative`,
/// `offset`, `timer`: whole-minute text at [`super::now_ms`], rebuilt when it moves (the
/// Board has no clock). An unparsable date is shown as it is.
pub(super) fn date(d: &DateElement) -> Value {
    let DateElement {
        date,
        date_style,
        font_size,
        color,
        ..
    } = d;
    let text = match parse_iso_ms(date) {
        None => date.clone(),
        Some(at) => {
            let iso = crate::models::iso8601_utc(at.max(0) as u64);
            let now = super::now_ms() as i64;
            match date_style {
                Some(DateStyle::Time) => format!("{{{{TIME({iso})}}}}"),
                Some(DateStyle::Date) => format!("{{{{DATE({iso}, SHORT)}}}}"),
                None => format!("{{{{DATE({iso}, SHORT)}}}} {{{{TIME({iso})}}}}"),
                Some(DateStyle::Timer) => {
                    let diff = (at - now).abs();
                    // Whole minutes from `at`: grows after it, drops before it.
                    let rest = diff % MINUTE;
                    let next = if at <= now {
                        MINUTE - rest
                    } else {
                        rest.max(1)
                    };
                    super::mark_change((now + next) as u64);
                    coarse_minutes(diff / MINUTE)
                }
                Some(DateStyle::Relative | DateStyle::Offset) => relative(at, now),
            }
        }
    };
    let mut obj = json!({
        "type": "TextBlock",
        "text": text,
        "wrap": true,
        "size": size_bucket(*font_size),
    });
    if let Some(c) = ac_color(color.as_ref()).or_else(|| approx_hex_semantic(color.as_ref())) {
        obj["color"] = json!(c);
    }
    obj
}

/// `now`, `3 min ago`, `in 2 h`, `3 d ago`, `in 2 mo`, `1 y ago` (30 d months, 365 d years,
/// as the desktop renderer): the largest whole unit; the card is rebuilt
/// when it moves.
fn relative(at: i64, now: i64) -> String {
    const HOUR: i64 = 60 * MINUTE;
    const DAY: i64 = 24 * HOUR;
    let diff = (at - now).abs();
    let (n, unit, step) = match diff {
        d if d < MINUTE => (0, "", MINUTE),
        d if d < HOUR => (d / MINUTE, "min", MINUTE),
        d if d < DAY => (d / HOUR, "h", HOUR),
        d if d < 30 * DAY => (d / DAY, "d", DAY),
        d if d < 365 * DAY => (d / (30 * DAY), "mo", 30 * DAY),
        d => (d / (365 * DAY), "y", 365 * DAY),
    };
    // Past: the count grows at the next whole step since `at`. Future: it drops just after
    // `n` steps before `at` ("now" lasts until a minute after `at`).
    let next = match (at <= now, n) {
        (true, _) | (false, 0) => at + (n + 1) * step,
        (false, _) => at - n * step + 1,
    };
    super::mark_change(next.max(0) as u64);
    match (n, at <= now) {
        (0, _) => "now".into(),
        (_, true) => format!("{n} {unit} ago"),
        (_, false) => format!("in {n} {unit}"),
    }
}

/// Static timer text at [`super::now_ms`] in whole minutes (the card is rebuilt when the
/// count moves): `down` = minutes left to `targetDate`, rounded up (`completedText` /
/// `0:00` once passed, held at the full range before `startDate`); `up` = whole minutes
/// since `startDate` (else `targetDate`). `showHours` has no effect here.
pub(super) fn timer(t: &TimerElement) -> Value {
    let TimerElement {
        target_date,
        counting,
        font_size,
        font_weight,
        color,
        start_date,
        completed_text,
        ..
    } = t;
    // The Board has no clock: the text is whole minutes, true until the card is rebuilt
    // (`mark_change` names when the count moves), never seconds that go stale.
    let now = super::now_ms() as i64;
    let start = start_date.as_deref().and_then(parse_iso_ms);
    let change = |at: i64| super::mark_change(at.max(0) as u64);
    let text = match parse_iso_ms(target_date) {
        None => target_date.clone(),
        Some(target) => {
            if matches!(counting, Some(TimerCounting::Up)) {
                let from = start.unwrap_or(target);
                let n = (now - from).max(0) / MINUTE;
                change(from + (n + 1) * MINUTE);
                coarse_minutes(n)
            } else {
                let left = target - start.map_or(now, |s| now.max(s));
                if left <= 0 {
                    completed_text.clone().unwrap_or_else(|| "0:00".into())
                } else {
                    // Ceiling: "3 min" while 2–3 min are left, then "2 min" at that moment.
                    let n = (left + MINUTE - 1) / MINUTE;
                    change(match start {
                        Some(s) if now < s => s,
                        _ => target - (n - 1) * MINUTE,
                    });
                    // The last minute (`n == 1`) is "<1 min".
                    coarse_minutes(if n == 1 { 0 } else { n })
                }
            }
        }
    };
    let mut obj = json!({
        "type": "TextBlock",
        "text": text,
        "wrap": true,
        "size": size_bucket(*font_size),
    });
    if font_weight.is_some() {
        obj["weight"] = json!(weight_token(font_weight.as_ref()));
    }
    if let Some(c) = ac_color(color.as_ref()).or_else(|| approx_hex_semantic(color.as_ref())) {
        obj["color"] = json!(c);
    }
    obj
}

const MINUTE: i64 = 60_000;

/// `n` whole minutes: `<1 min`, `5 min`, `2 h 05 min`.
fn coarse_minutes(n: i64) -> String {
    match n {
        ..=0 => "<1 min".into(),
        1..=59 => format!("{n} min"),
        _ => format!("{} h {:02} min", n / 60, n % 60),
    }
}

/// ISO-8601 `YYYY-MM-DD[THH:MM[:SS[.fff]]][Z|±HH[:]MM]` → Unix ms (no zone = UTC).
fn parse_iso_ms(s: &str) -> Option<i64> {
    let s = s.trim();
    let num = |r: std::ops::Range<usize>, src: &str| -> Option<i64> {
        let part = src.get(r)?;
        part.bytes()
            .all(|b| b.is_ascii_digit())
            .then(|| part.parse().ok())?
    };
    if s.get(4..5)? != "-" || s.get(7..8)? != "-" {
        return None;
    }
    let (y, mo, d) = (num(0..4, s)?, num(5..7, s)?, num(8..10, s)?);
    let mut rest = &s[10..];
    let (mut hh, mut mm, mut ss, mut frac) = (0, 0, 0, 0);
    if let Some(r) = rest.strip_prefix(['T', 't', ' ']) {
        if r.get(2..3)? != ":" {
            return None;
        }
        hh = num(0..2, r)?;
        mm = num(3..5, r)?;
        rest = &r[5..];
        if let Some(r) = rest.strip_prefix(':') {
            ss = num(0..2, r)?;
            rest = &r[2..];
        }
        if let Some(r) = rest.strip_prefix(['.', ',']) {
            let digits = r.bytes().take_while(u8::is_ascii_digit).count();
            let ms3 = format!("{:0<3}", &r[..digits.min(3)]);
            frac = ms3.parse().ok()?;
            rest = &r[digits..];
        }
    }
    let offset_min = match rest {
        "" | "Z" | "z" => 0,
        tz => {
            let sign = match tz.as_bytes()[0] {
                b'+' => 1,
                b'-' => -1,
                _ => return None,
            };
            let digits: String = tz[1..].chars().filter(|c| *c != ':').collect();
            let oh = num(0..2, &digits)?;
            let om = if digits.len() > 2 {
                num(2..4, &digits)?
            } else {
                0
            };
            sign * (oh * 60 + om)
        }
    };
    if !(1..=12).contains(&mo) || !(1..=31).contains(&d) {
        return None;
    }
    // Howard Hinnant's days_from_civil.
    let y = if mo <= 2 { y - 1 } else { y };
    let era = y.div_euclid(400);
    let yoe = y - era * 400;
    let doy = (153 * (mo + if mo > 2 { -3 } else { 9 }) + 2) / 5 + d - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    let days = era * 146_097 + doe - 719_468;
    Some(((days * 86_400 + hh * 3600 + mm * 60 + ss - offset_min * 60) * 1000) + frac)
}

pub(super) fn label(l: &LabelElement) -> Value {
    let LabelElement {
        text,
        system_name,
        color,
        ..
    } = l;
    let prefix = if system_name.is_empty() {
        String::new()
    } else {
        format!("{} ", sf_symbol_glyph(system_name))
    };
    let mut obj = json!({
        "type": "TextBlock",
        "text": format!("{prefix}{text}"),
        "wrap": true,
        "weight": "Bolder",
        "size": "Small",
    });
    if let Some(c) = ac_color(color.as_ref()).or_else(|| approx_hex_semantic(color.as_ref())) {
        obj["color"] = json!(c);
    } else {
        obj["color"] = json!("Light");
    }
    obj
}
