//! IR → Adaptive Card 1.5 transpiler for Windows Widgets Board.
//!
//! Pure Rust — runs on any host. Elements Adaptive Cards cannot express natively
//! (`canvas`, `chart`, `gauge`, `shape`, `zstack`, gradients) are rasterized to
//! PNG data URIs when the `rasterize` feature is enabled; otherwise they may be
//! skipped / flattened and recorded in [`TranspileResult::skipped`].
//!
//! Element conversion is split across the six render groups (`layout`, `text`,
//! `media`, `data`, `interactive`, `spacing`) plus shared token helpers in
//! `style`, mirroring the Android/Swift renderers.

mod data;
mod interactive;
mod layout;
mod media;
mod spacing;
mod style;
mod text;

use crate::models::{WidgetConfig, WidgetElement};
use crate::receipt::SkippedElement;
use serde_json::{json, Value};
use std::cell::Cell;

pub(crate) use style::sf_symbol_glyph_public;

// Already `const`; clippy on the Android target misreads the expanded macro, and an
// `allow` on a macro call is ignored, so it sits on this module.
#[allow(clippy::missing_const_for_thread_local)]
mod now_cell {
    use std::cell::Cell;
    thread_local! {
        /// Clock pinned for one transpile (`board_card`, tests); `None` = system time.
        pub(super) static NOW_MS: Cell<Option<u64>> = const { Cell::new(None) };
        /// Host theme of one transpile (light / dark background pairs); dark by default.
        pub(super) static LIGHT: Cell<bool> = const { Cell::new(false) };
        /// A transpiled value moves with the clock (running timer / time range).
        pub(super) static LIVE: Cell<bool> = const { Cell::new(false) };
        /// Earliest time a transpiled text stops being true (a timer's minute count).
        pub(super) static CHANGE: Cell<Option<u64>> = const { Cell::new(None) };
    }
}
use now_cell::{CHANGE, LIGHT, LIVE, NOW_MS};

/// A transpiled value is true until `at` (Unix ms): the card must be rebuilt then.
pub(crate) fn mark_change(at: u64) {
    CHANGE.with(|c| c.set(Some(c.get().map_or(at, |x| x.min(at)))));
}

/// How often the host rebuilds a Board card whose timer / time range is running: the
/// Board has no clock, so its text moves once a minute.
pub const BOARD_TICK_MS: u64 = 60_000;

/// The value just transpiled changes with time (see [`BOARD_TICK_MS`]).
pub(crate) fn mark_live() {
    LIVE.with(|c| c.set(true));
}

/// "Now" for time-driven values (timer text, `startAt`/`endAt` progress). The card is
/// static: the host rebuilds it on its timers.
pub(crate) fn now_ms() -> u64 {
    NOW_MS.with(Cell::get).unwrap_or_else(|| {
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_millis() as u64)
            .unwrap_or(0)
    })
}

/// Run `f` with the transpile clock pinned to `ms` (Unix ms), so time-driven values
/// (timer text, `startAt` / `endAt` progress) do not move with the system clock.
pub fn with_now<T>(ms: u64, f: impl FnOnce() -> T) -> T {
    let prev = NOW_MS.with(|c| c.replace(Some(ms)));
    let out = f();
    NOW_MS.with(|c| c.set(prev));
    out
}

/// Clock of the committed `tests/snapshots/adaptive` cards: 2026-08-01T12:00Z, the
/// `FIXED_NOW_MS` of the desktop visual cases, so a timer / relative date reads the same on
/// every run.
#[doc(hidden)]
pub const SNAPSHOT_NOW_MS: u64 = 1_785_585_600_000;

/// The card of a `tests/cases` snapshot: `size` of `config` at [`SNAPSHOT_NOW_MS`] in the
/// case's theme, nothing rasterized whatever the features (`gen-adaptive-snapshots` writes
/// it, `corpus_adaptive_card` checks it).
#[doc(hidden)]
pub fn snapshot_card(config: &WidgetConfig, size: &str, light: bool) -> Option<TranspileResult> {
    crate::rasterize::without_raster(|| {
        with_now(SNAPSHOT_NOW_MS, || {
            with_light_theme(light, || to_adaptive_card_for_size(config, size))
        })
    })
}

/// Run `f` transpiling for a light (`true`) or dark host theme: a `{light, dark}` background
/// takes that colour. The Board card holds both (`$when` on `$host.hostTheme`).
pub fn with_light_theme<T>(light: bool, f: impl FnOnce() -> T) -> T {
    let prev = LIGHT.with(|c| c.replace(light));
    let out = f();
    LIGHT.with(|c| c.set(prev));
    out
}

pub(crate) fn light_theme() -> bool {
    LIGHT.with(Cell::get)
}

/// Fraction `0…1` of `start..end` (Unix ms) elapsed at [`now_ms`]; `None` without a valid range.
pub(crate) fn time_fraction(start: Option<u64>, end: Option<u64>) -> Option<f64> {
    let (s, e) = (start?, end?);
    if e <= s {
        return None;
    }
    let f = (now_ms() as f64 - s as f64) / (e - s) as f64;
    if f > 0.0 && f < 1.0 {
        mark_live();
    }
    Some(f.clamp(0.0, 1.0))
}

/// Result of transpiling one IR root (plus skipped diagnostics).
#[derive(Debug, Clone)]
pub struct TranspileResult {
    pub card: Value,
    pub skipped: Vec<SkippedElement>,
}

/// Build an Adaptive Card 1.5 document from a root element.
pub fn to_adaptive_card(root: &WidgetElement) -> TranspileResult {
    let mut skipped = Vec::new();
    let body = el(root, &mut skipped);
    let mut card = json!({
        "type": "AdaptiveCard",
        "$schema": "http://adaptivecards.io/schemas/adaptive-card.json",
        "version": "1.5",
        "body": [body],
    });
    unique_ids(&mut card, &mut std::collections::HashMap::new());
    literals(&mut card);
    unstack_stretch(&mut card);
    no_empty_text(&mut card);
    TranspileResult { card, skipped }
}

/// The Widgets Board takes `"text": ""` as a missing required property ("Required property
/// \"text\" is missing from TextBlock"): an empty TextBlock / TextRun gets a no-break space,
/// which keeps its line height (a blank calendar cell) and draws nothing.
fn no_empty_text(v: &mut Value) {
    match v {
        Value::Object(m) => {
            if matches!(
                m.get("type").and_then(Value::as_str),
                Some("TextBlock" | "TextRun")
            ) && m
                .get("text")
                .and_then(Value::as_str)
                .is_none_or(str::is_empty)
            {
                m.insert("text".into(), json!("\u{a0}"));
            }
            m.values_mut().for_each(no_empty_text);
        }
        Value::Array(a) => a.iter_mut().for_each(no_empty_text),
        _ => {}
    }
}

/// The Widgets Board draws a card blank, all of it, when one `Column` stacks two
/// `size: "Stretch"` images (Windows 11 VM: three Traffic Light lamps in a column; one per
/// column renders). Those images are shown at their own size (`Auto`) instead.
fn unstack_stretch(v: &mut Value) {
    /// The `Stretch` images of a column's items, nested columns left to their own pass.
    fn images<'a>(v: &'a mut Value, out: &mut Vec<&'a mut Value>) {
        match v {
            Value::Object(m) if m.get("type").and_then(Value::as_str) == Some("Column") => {}
            Value::Object(m)
                if m.get("type").and_then(Value::as_str) == Some("Image")
                    && m.get("size").and_then(Value::as_str) == Some("Stretch") =>
            {
                out.push(v)
            }
            Value::Object(m) => m.values_mut().for_each(|x| images(x, out)),
            Value::Array(a) => a.iter_mut().for_each(|x| images(x, out)),
            _ => {}
        }
    }
    match v {
        Value::Object(m) => {
            if m.get("type").and_then(Value::as_str) == Some("Column") {
                if let Some(items) = m.get_mut("items") {
                    let mut found = Vec::new();
                    images(items, &mut found);
                    if found.len() > 1 {
                        found.into_iter().for_each(|i| i["size"] = json!("Auto"));
                    }
                }
            }
            m.values_mut().for_each(unstack_stretch);
        }
        Value::Array(a) => a.iter_mut().for_each(unstack_stretch),
        _ => {}
    }
}

/// `s` as a literal for the Board's template engine (adaptivecards-templating), which
/// evaluates `${…}` in every string and parses a string holding `${` as a backtick template
/// (a bare backtick there fails the whole card). Such a string gets `\${` and `` \` ``;
/// any other string is not parsed and stays as it is. A round trip through the real engine
/// (2.3.1) returns `s` unchanged.
pub fn literal(s: &str) -> std::borrow::Cow<'_, str> {
    if !s.contains("${") {
        return s.into();
    }
    s.replace('`', "\\`").replace("${", "\\${").into()
}

/// Every string of a freshly transpiled card through [`literal`]: all of them carry app
/// text or data, none is a template expression (`$when` is added after this).
fn literals(v: &mut Value) {
    match v {
        Value::String(s) => {
            if let std::borrow::Cow::Owned(escaped) = literal(s) {
                *s = escaped;
            }
        }
        Value::Array(items) => items.iter_mut().for_each(literals),
        Value::Object(map) => map.values_mut().for_each(literals),
        _ => {}
    }
}

/// Style hints ride in `id` (`gap:10;fg:#fff`), so siblings with the same hints got the same
/// id, and Adaptive Cards renderers reject the card ("Collision detected for id"). Repeats
/// get a `;#n` token: readers split on `;` and match known prefixes, so it is ignored.
fn unique_ids(v: &mut Value, seen: &mut std::collections::HashMap<String, u32>) {
    match v {
        Value::Object(map) => {
            if let Some(Value::String(id)) = map.get_mut("id") {
                let n = seen.entry(id.clone()).or_insert(0);
                *n += 1;
                if *n > 1 {
                    *id = format!("{id};#{n}");
                }
            }
            for child in map.values_mut() {
                unique_ids(child, seen);
            }
        }
        Value::Array(items) => items.iter_mut().for_each(|c| unique_ids(c, seen)),
        _ => {}
    }
}

fn collect_ids<'a>(v: &'a Value, out: &mut Vec<&'a str>) {
    match v {
        Value::Object(map) => {
            if let Some(id) = map.get("id").and_then(|v| v.as_str()) {
                out.push(id);
            }
            map.values().for_each(|c| collect_ids(c, out));
        }
        Value::Array(items) => items.iter().for_each(|c| collect_ids(c, out)),
        _ => {}
    }
}

/// The layout a card draws for `size` (`tests/fixtures/sizes/`): `extraLarge` and
/// `extraLargePortrait` fall back to the `large` chain; the other sizes reach them last.
pub fn pick_layout<'a>(config: &'a WidgetConfig, size: &str) -> Option<&'a WidgetElement> {
    let (s, m, l, xl, xlp) = (
        config.small.as_ref(),
        config.medium.as_ref(),
        config.large.as_ref(),
        config.extra_large.as_ref(),
        config.extra_large_portrait.as_ref(),
    );
    match size {
        "extraLarge" => xl.or(l).or(s).or(m).or(xlp),
        "extraLargePortrait" => xlp.or(l).or(s).or(m).or(xl),
        "large" => l.or(s).or(m).or(xl).or(xlp),
        "medium" => m.or(s).or(l).or(xl).or(xlp),
        _ => s.or(m).or(l).or(xl).or(xlp),
    }
}

/// Pick a size branch from [`WidgetConfig`] and transpile.
pub fn to_adaptive_card_for_size(config: &WidgetConfig, size: &str) -> Option<TranspileResult> {
    Some(to_adaptive_card(pick_layout(config, size)?))
}

/// Structural check (no full JSON Schema dependency).
pub fn validate_card_structure(card: &Value) -> Result<(), String> {
    let obj = card
        .as_object()
        .ok_or_else(|| "card must be an object".to_string())?;
    if obj.get("type").and_then(|v| v.as_str()) != Some("AdaptiveCard") {
        return Err("type must be AdaptiveCard".into());
    }
    if obj.get("version").and_then(|v| v.as_str()) != Some("1.5") {
        return Err("version must be 1.5".into());
    }
    if !matches!(obj.get("body"), Some(Value::Array(_))) {
        return Err("body must be an array".into());
    }
    // Element ids must be unique: renderers reject the whole card otherwise.
    let mut ids = Vec::new();
    collect_ids(card, &mut ids);
    ids.sort_unstable();
    match ids.windows(2).find(|w| w[0] == w[1]) {
        Some(w) => Err(format!("duplicate id {:?}", w[0])),
        None => Ok(()),
    }
}

/// Storage keys written next to the config map for the C# provider.
/// Widgets Board card for "now": the active entry and `{{…}}` resolved with `data`
/// (`config.data` < `setWidgetData`), then the medium branch transpiled. Returns the card
/// and when it must be rebuilt: the next scheduled entry, or [`BOARD_TICK_MS`] later while
/// a timer / time range runs. The board cannot fetch `source` by itself; the host fills
/// `data` while the app runs.
pub fn board_card(
    config: &WidgetConfig,
    host_data: Option<&Value>,
    now_ms: u64,
    locale: &str,
    instance: Option<&str>,
) -> Option<(TranspileResult, Option<u64>)> {
    board_card_with_state(config, host_data, None, now_ms, locale, instance)
}

/// [`board_card`] with the placement's stored `state` over the config's defaults. A tap's
/// `set` stays as written (`{{state.…}}` unfilled): the provider fills it at the tap
/// ([`crate::board::tap`]); its `action` / `payload` fill now.
pub fn board_card_with_state(
    config: &WidgetConfig,
    host_data: Option<&Value>,
    stored_state: Option<&Value>,
    now_ms: u64,
    locale: &str,
    instance: Option<&str>,
) -> Option<(TranspileResult, Option<u64>)> {
    let raw = serde_json::to_value(config).ok()?;
    let data = crate::resolve::merge_data([raw.get("data"), host_data]);
    let state = crate::resolve::merge_data([raw.get("state"), stored_state]);
    // One card for every board size, so `env.family` stays unknown.
    let env = serde_json::json!({"platform": "desktop"});
    let ctx = crate::resolve::ResolveContext {
        now_ms,
        locale,
        instance,
        data: data.as_ref(),
        state: state.as_ref(),
        env: Some(&env),
        is_preview: false,
    };
    let resolved = fill_tap_but_set(&crate::resolve::resolve(&raw, &ctx), state.as_ref());
    let resolved: WidgetConfig = serde_json::from_value(resolved).ok()?;
    let prev = LIVE.with(|c| c.replace(false));
    let prev_change = CHANGE.with(|c| c.replace(None));
    let card = with_now(now_ms, || all_sizes_card(&resolved));
    let live = LIVE.with(|c| c.replace(prev));
    let change = CHANGE.with(|c| c.replace(prev_change));
    let tick = live.then(|| now_ms.saturating_add(BOARD_TICK_MS));
    let next = [crate::resolve::next_change_ms(&raw, now_ms), tick, change]
        .into_iter()
        .flatten()
        .min();
    Some((card?, next))
}

/// [`crate::resolve::fill_tap`] everywhere but the values of `set`.
fn fill_tap_but_set(v: &Value, state: Option<&Value>) -> Value {
    match v {
        Value::Object(m) => Value::Object(
            m.iter()
                .map(|(k, x)| {
                    let x = if k == "set" {
                        x.clone()
                    } else {
                        fill_tap_but_set(x, state)
                    };
                    (k.clone(), x)
                })
                .collect(),
        ),
        Value::Array(a) => Value::Array(a.iter().map(|x| fill_tap_but_set(x, state)).collect()),
        other => crate::resolve::fill_tap(other, state),
    }
}

/// One card for every board size and host theme: each distinct body carries
/// `"$when": "${$host.widgetSize == \"small\" || …}"`, expanded by the Widgets Board
/// template engine. Sizes that fall back to the same branch share one body; a config
/// with a single branch yields a plain card. Only when the theme changes the card (a
/// `{light, dark}` background) are there bodies per `$host.hostTheme` (dark when unset).
fn all_sizes_card(config: &WidgetConfig) -> Option<TranspileResult> {
    let light = with_light_theme(true, || size_groups(config))?;
    let dark = with_light_theme(false, || size_groups(config))?;
    let themed = light
        .iter()
        .map(|g| &g.1.card)
        .ne(dark.iter().map(|g| &g.1.card));
    let mut branches: Vec<(Vec<String>, TranspileResult)> = Vec::new();
    for (theme, groups) in [("==", light), ("!=", dark)] {
        if !themed && theme == "!=" {
            break;
        }
        let single = groups.len() == 1;
        for (sizes, r) in groups {
            let mut when = Vec::new();
            if !single {
                let sizes = sizes
                    .iter()
                    .map(|s| format!("$host.widgetSize == \"{s}\""))
                    .collect::<Vec<_>>()
                    .join(" || ");
                when.push(if themed { format!("({sizes})") } else { sizes });
            }
            if themed {
                when.push(format!("$host.hostTheme {theme} \"light\""));
            }
            branches.push((when, r));
        }
    }
    if branches.len() == 1 {
        return branches.pop().map(|(_, r)| r);
    }
    let mut skipped = Vec::new();
    let mut body = Vec::new();
    for (when, r) in branches {
        let when = when.join(" && ");
        for mut el in r.card["body"].as_array().cloned().unwrap_or_default() {
            if let Some(o) = el.as_object_mut() {
                o.insert("$when".into(), Value::String(format!("${{{when}}}")));
            }
            body.push(el);
        }
        skipped.extend(r.skipped);
    }
    let card = json!({
        "type": "AdaptiveCard",
        "$schema": "http://adaptivecards.io/schemas/adaptive-card.json",
        "version": "1.5",
        "body": body,
    });
    Some(TranspileResult { card, skipped })
}

/// Sizes that transpile to the same card, with that card. The Widgets Board has no
/// extra-large size, so `extraLarge` is not one of them.
fn size_groups(config: &WidgetConfig) -> Option<Vec<(Vec<&'static str>, TranspileResult)>> {
    let mut groups: Vec<(Vec<&'static str>, TranspileResult)> = Vec::new();
    for size in ["small", "medium", "large"] {
        let r = to_adaptive_card_for_size(config, size)?;
        match groups.iter_mut().find(|(_, g)| g.card == r.card) {
            Some((sizes, _)) => sizes.push(size),
            None => groups.push((vec![size], r)),
        }
    }
    Some(groups)
}

pub fn ac_template_key(widget_id: &str) -> String {
    format!("ac:template:{widget_id}")
}

pub fn ac_data_key(widget_id: &str) -> String {
    format!("ac:data:{widget_id}")
}

/// Group the card of `widget_id` was written under: the provider puts it in the envelopes
/// of that card's taps (one store file holds every group on Windows).
pub fn ac_group_key(widget_id: &str) -> String {
    format!("ac:group:{widget_id}")
}

/// Dispatch one IR element to its render group.
fn el(e: &WidgetElement, skipped: &mut Vec<SkippedElement>) -> Value {
    let v = el_inner(e, skipped);
    match style::style_of(e) {
        Some(s) => style::apply_common(v, s),
        None => v,
    }
}

fn el_inner(e: &WidgetElement, skipped: &mut Vec<SkippedElement>) -> Value {
    match e {
        // layout
        WidgetElement::VStack(v) => layout::vstack(v, skipped),
        WidgetElement::HStack(h) => layout::hstack(h, skipped),
        WidgetElement::Container(c) => layout::container(c, skipped),
        WidgetElement::Grid(g) => layout::grid(g, skipped),
        WidgetElement::ZStack(z) => layout::zstack(e, z, skipped),

        // text
        WidgetElement::Text(t) => text::text(t),
        WidgetElement::Date(d) => text::date(d),
        WidgetElement::Timer(t) => text::timer(t),
        WidgetElement::Label(l) => text::label(l),
        // Resolved before transpiling (board_card); unresolved ones draw nothing.
        WidgetElement::Repeat(_) | WidgetElement::Use(_) => {
            skipped.push(SkippedElement {
                type_name: e.type_name().into(),
                reason: "unresolved (run resolve first)".into(),
            });
            serde_json::json!({"type": "Container", "items": []})
        }

        // media
        WidgetElement::Image(i) => media::image(i),
        WidgetElement::Shape(_) => media::shape(e, skipped),
        WidgetElement::Canvas(_) => media::canvas(e, skipped),

        // data
        WidgetElement::Progress(p) => data::progress(e, p, skipped),
        WidgetElement::Gauge(_) => data::gauge(e, skipped),
        WidgetElement::Chart(_) => data::chart(e, skipped),
        WidgetElement::List(l) => data::list(l),

        // interactive
        WidgetElement::Button(b) => interactive::button(b),
        WidgetElement::Toggle(t) => interactive::toggle(t),
        WidgetElement::Link(l) => interactive::link(l, skipped),

        // spacing
        WidgetElement::Spacer(_) => spacing::spacer(),
        WidgetElement::Divider(d) => spacing::divider(d),

        // Not a valid known element (ADR 0001): stored as sent, nothing to draw here.
        WidgetElement::Unknown(_) => {
            skipped.push(SkippedElement {
                type_name: e.type_name().into(),
                reason: "unknown element or invalid field".into(),
            });
            serde_json::json!({"type": "Container", "items": []})
        }
    }
}
