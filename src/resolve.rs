//! Render-time resolution of a widget config: scheduled entries, `{{…}}` placeholders.
//!
//! Every renderer (WidgetKit, Glance, desktop webview, Adaptive Cards) runs the same steps
//! on the stored JSON right before drawing, with what only the device knows (time, locale,
//! placement, fetched data). This module is the reference; the Swift, Kotlin and TypeScript
//! ports are checked against the same fixtures in `tests/fixtures/resolve/`.
//!
//! 1. **Entries** — the last entry with `at <= now` replaces the base `small` / `medium` /
//!    `large` / `extraLarge` / `extraLargePortrait` / `accessory` it carries.
//! 2. **Placeholders** — in every string of the layouts:
//!    `{{t.key}}` (localized `strings`), `{{data.a.b}}` / `{{data.list.0}}` (data),
//!    `{{locale}}`, `{{instance}}`. A missing `t.key` renders the key, missing data renders
//!    an empty string. `{{{{` is not an escape; placeholders do not nest.
//!    `bind: {"value": "data.progress"}` on any element sets that field to the data value
//!    with its JSON type (for numbers, booleans, arrays); a missing value keeps the literal.
//! 3. **Contract v2** (array elements and family roots):
//!    - `when: {path, eq|ne|gt|gte|lt|lte|exists|in}` or `{all|any: [...]}` / `{not: ...}`;
//!      false removes the element. A bare `path` tests truthiness. `when` is stripped.
//!    - `{"type":"repeat","each":"data.list","as":"item","limit":5,"template":{...}}` splices
//!      one copy of `template` per item (at most 50), with `{{item.x}}` and `{{index}}`.
//!    - `{"type":"use","template":"row","args":{...}}` expands `templates.row`; an exact
//!      `"{{expr}}"` arg keeps its JSON type, other keys on `use` override the template root.
//!      Nesting stops at depth 8. Loop variables and `arg` shadow the built-in roots.
//!    - `requires: {resolve: n}` with `n` above [`CONTRACT_VERSION`](crate::resolve::CONTRACT_VERSION) renders `fallback`.
//! 3a. **Contract v3**: root `state` beside `data` (`{{state.k}}`, `when`, `bind`,
//!    `repeat.each`), read from [`ResolveContext::state`](crate::resolve::ResolveContext::state) (the config's `state` defaults
//!    merged with the stored state). Resolve only reads it; `set` on button / toggle / link
//!    is kept for the renderer, which writes the state on tap.
//!    **Tap fields** ([`TAP_FIELDS`]: `set`, `action`, `payload`) keep their `{{state.…}}`
//!    placeholders; the tap fills them with [`fill_tap`] from the state right before it, so
//!    a tap before the redraw of the previous one still builds on its result. Everything
//!    else in those fields (`{{item.…}}`, `{{data.…}}`, …) resolves when drawn.
//! 3b. **Contract v4**: read-only root `env` ([`ResolveContext::env`](crate::resolve::ResolveContext::env)): what the renderer
//!    knows about the surface (`env.isStale`, `env.isFullscreen`, `env.family`,
//!    `env.platform`). Read like `data`; a missing key is falsey. `set` never writes it.
//! 3c. **Preview layer**: with [`ResolveContext::is_preview`](crate::resolve::ResolveContext::is_preview) (picker / gallery / pin dialog /
//!    CLI `preview`) the config's `preview` object is merged over [`ResolveContext::data`](crate::resolve::ResolveContext::data) as
//!    the top data layer; without the flag `preview` is ignored.
//! 3d. **Contract v5**: root `entry`: the `values` object of the active entry (the one
//!    [`active_layouts`] applies), else the config's top-level `values` before the first entry.
//!    The active entry's `values` replace the top-level ones whole (no merge); an entry may
//!    carry only `values`, so it switches the values and the base layouts stay. Read like
//!    `data` (typed in `bind` / `when` / `repeat.each`); loop and template variables shadow it.
//! 4. The result keeps only `version` and the [`FAMILIES`] layouts, so the existing
//!    decoders read it unchanged.

use serde_json::{Map, Value};

/// What a renderer knows at draw time.
#[derive(Debug, Clone, Default)]
pub struct ResolveContext<'a> {
    /// Current time, Unix epoch milliseconds.
    pub now_ms: u64,
    /// Device locale (BCP-47 `pt-BR` or ICU `pt_BR`).
    pub locale: &'a str,
    /// Placement id: Android `appWidgetId`, the Apple Edit Widget choice, a window label.
    pub instance: Option<&'a str>,
    /// Data layers already merged with [`merge_data`].
    pub data: Option<&'a Value>,
    /// Local state already merged with [`merge_data`]: config `state`, then the stored
    /// `state:{widgetId}`, then `state:{widgetId}#{instance}`.
    pub state: Option<&'a Value>,
    /// What the renderer knows about the surface (contract v4): `isStale`, `isFullscreen`,
    /// `family`, `platform`. Filled by the renderer, never by the app.
    pub env: Option<&'a Value>,
    /// The system asks for a preview (WidgetKit `context.isPreview`, Android
    /// `providePreview` / pin dialog, CLI `preview`): `config.preview` becomes the top data
    /// layer. Never set for a placed widget.
    pub is_preview: bool,
}

/// Layout families resolved and kept in the output (`accessory`: Apple Lock Screen); also
/// the values of `env.family`.
pub const FAMILIES: [&str; 6] = [
    "small",
    "medium",
    "large",
    "extraLarge",
    "extraLargePortrait",
    "accessory",
];

/// Values of `env.family`: the layout families plus `control` (a Control Center control /
/// Quick Settings tile, ADR 0010) and `complication` (a Wear OS complication, ADR 0014).
pub const ENV_FAMILIES: [&str; 8] = [
    "small",
    "medium",
    "large",
    "extraLarge",
    "extraLargePortrait",
    "accessory",
    "control",
    "complication",
];

/// Values of `env.platform`, one per renderer.
pub const PLATFORMS: [&str; 6] = ["ios", "macos", "android", "desktop", "watchos", "wearos"];

/// Values of `env.accessoryKind`: the Apple accessory family drawing the `accessory` slot.
pub const ACCESSORY_KINDS: [&str; 4] = ["circular", "rectangular", "inline", "corner"];

/// Keys of root `env` (contract v4): name, TypeScript value type, doc. The TS `Env` type
/// is generated from this table (`codegen`); a renderer fills what it knows.
pub const ENV_KEYS: [(&str, &str, &str); 7] = [
    ("isStale", "boolean", "An activity past its `staleAt`."),
    ("isFullscreen", "boolean", "StandBy / a full-screen activity."),
    (
        "showsBackground",
        "boolean",
        "Apple widget: `false` where the system removes the background (StandBy, CarPlay, tinted).",
    ),
    (
        "renderingMode",
        "\"fullColor\" | \"accented\" | \"vibrant\"",
        "Apple widget: `vibrant` in StandBy at night / on the Lock Screen, `accented` when tinted.",
    ),
    (
        "family",
        "EnvFamily",
        "The widget size on a home screen (`extraLarge`: WidgetKit `.systemExtraLarge`; `extraLargePortrait`: the iPhone `.systemExtraLargePortrait`), `accessory` on the Lock Screen and Apple Watch; activities: `medium` on the Lock Screen, `small` on Apple Watch / CarPlay.",
    ),
    (
        "accessoryKind",
        "EnvAccessoryKind",
        "Apple Lock Screen / Apple Watch widget (`family` `accessory`): which accessory family draws it (`corner`: watchOS only).",
    ),
    ("platform", "EnvPlatform", "The renderer."),
];

/// The active entry: the last one with `at <= now` (of equal `at`s, the last in order).
fn active_entry(config: &Value, now_ms: u64) -> Option<&Value> {
    entries(config)
        .filter(|(at, _)| *at <= now_ms)
        .max_by_key(|(at, _)| *at)
        .map(|(_, e)| e)
}

/// What `{{entry.…}}` reads (contract v5): the active entry's `values`, else (no entry
/// active) the config's top-level `values`. Whole, never merged.
pub fn entry_values(config: &Value, now_ms: u64) -> Option<&Value> {
    match active_entry(config, now_ms) {
        Some(e) => e.get("values"),
        None => config.get("values"),
    }
    .filter(|v| !v.is_null())
}

/// Base layouts with the active entry applied.
pub fn active_layouts(config: &Value, now_ms: u64) -> Map<String, Value> {
    let mut out = Map::new();
    for f in FAMILIES {
        if let Some(v) = config.get(f).filter(|v| !v.is_null()) {
            out.insert(f.into(), v.clone());
        }
    }
    if let Some(entry) = active_entry(config, now_ms) {
        for f in FAMILIES {
            if let Some(v) = entry.get(f).filter(|v| !v.is_null()) {
                out.insert(f.into(), v.clone());
            }
        }
    }
    out
}

/// The next time the active entry changes (first `at` after `now`), for scheduling a
/// redraw.
pub fn next_change_ms(config: &Value, now_ms: u64) -> Option<u64> {
    entries(config)
        .map(|(at, _)| at)
        .filter(|at| *at > now_ms)
        .min()
}

/// Entry start times after `now` in ascending order, at most `limit` (WidgetKit timeline).
pub fn upcoming_changes(config: &Value, now_ms: u64, limit: usize) -> Vec<u64> {
    let mut v: Vec<u64> = entries(config)
        .map(|(at, _)| at)
        .filter(|at| *at > now_ms)
        .collect();
    v.sort_unstable();
    v.dedup();
    v.truncate(limit);
    v
}

fn entries(config: &Value) -> impl Iterator<Item = (u64, &Value)> {
    config
        .get("entries")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .filter_map(|e| Some((whole_u64(e.get("at")?)?, e)))
}

/// Largest whole number the contract reads: 2^53 - 1, JavaScript's
/// `Number.MAX_SAFE_INTEGER` (ADR 0001).
pub const MAX_WHOLE: u64 = (1 << 53) - 1;

/// A whole number from 0 to [`MAX_WHOLE`]; a whole float (`60.0`) counts, like JavaScript,
/// so every port reads `at`, `limit`, `requires.resolve` and `refreshMinutes` alike.
pub fn whole_u64(v: &Value) -> Option<u64> {
    v.as_u64()
        .or_else(|| {
            let f = v.as_f64()?;
            (f >= 0.0 && f.fract() == 0.0 && f <= MAX_WHOLE as f64).then_some(f as u64)
        })
        .filter(|n| *n <= MAX_WHOLE)
}

/// Shallow merge of data layers, later layers win per top-level key. Non-object layers
/// replace everything before them.
pub fn merge_data<'a>(layers: impl IntoIterator<Item = Option<&'a Value>>) -> Option<Value> {
    let mut out: Option<Value> = None;
    for layer in layers.into_iter().flatten().filter(|l| !l.is_null()) {
        match (out.as_mut(), layer) {
            (Some(Value::Object(acc)), Value::Object(m)) => {
                for (k, v) in m {
                    acc.insert(k.clone(), v.clone());
                }
            }
            _ => out = Some(layer.clone()),
        }
    }
    out
}

/// Lower case, `_` → `-`, Unicode / private-use extensions (`-u-…`, `-x-…`) dropped.
fn normalize_locale(tag: &str) -> String {
    let t = tag.trim().replace('_', "-").to_ascii_lowercase();
    let cut = ["-u-", "-x-"]
        .iter()
        .filter_map(|m| t.find(m))
        .min()
        .unwrap_or(t.len());
    t[..cut].to_string()
}

/// `zh-hant-tw` → `zh-tw`: the tag without a 4-letter script subtag.
fn language_region(tag: &str) -> String {
    let parts: Vec<&str> = tag.split('-').collect();
    parts
        .iter()
        .enumerate()
        .filter(|(i, p)| !(*i == 1 && p.len() == 4 && p.chars().all(|c| c.is_ascii_alphabetic())))
        .map(|(_, p)| *p)
        .collect::<Vec<_>>()
        .join("-")
}

fn language(tag: &str) -> &str {
    tag.split('-').next().unwrap_or(tag)
}

/// Name of the `strings` table for `locale`: exact tag, then same language, then
/// `defaultLocale`, then `"en"`, then the lexicographically first table. Matching ignores
/// case and `_` vs `-`.
pub fn pick_locale_table(config: &Value, locale: &str) -> Option<String> {
    let tables = config.get("strings")?.as_object()?;
    if tables.is_empty() {
        return None;
    }
    let want = normalize_locale(locale);
    let mut keys: Vec<&String> = tables.keys().collect();
    keys.sort();
    let find = |pred: &dyn Fn(&str) -> bool| {
        keys.iter()
            .find(|k| pred(&normalize_locale(k)))
            .map(|k| (*k).clone())
    };
    if !want.is_empty() {
        if let Some(k) = find(&|k| k == want) {
            return Some(k);
        }
        let lr = language_region(&want);
        if let Some(k) = find(&|k| language_region(k) == lr) {
            return Some(k);
        }
        let lang = language(&want);
        if let Some(k) = find(&|k| k == lang) {
            return Some(k);
        }
        if let Some(k) = find(&|k| language(k) == lang) {
            return Some(k);
        }
    }
    if let Some(def) = config.get("defaultLocale").and_then(Value::as_str) {
        let def = normalize_locale(def);
        if let Some(k) = find(&|k| k == def) {
            return Some(k);
        }
    }
    find(&|k| k == "en").or_else(|| keys.first().map(|k| (*k).clone()))
}

fn lookup_path<'v>(root: &'v Value, path: &str) -> Option<&'v Value> {
    if path.is_empty() {
        return Some(root);
    }
    path.split('.').try_fold(root, |cur, seg| match cur {
        Value::Object(m) => m.get(seg),
        Value::Array(a) if !seg.is_empty() && seg.bytes().all(|b| b.is_ascii_digit()) => {
            seg.parse::<usize>().ok().and_then(|i| a.get(i))
        }
        _ => None,
    })
}

/// The text a placeholder prints for a value (numbers as JavaScript prints them).
pub(crate) fn value_text(v: &Value) -> String {
    match v {
        Value::Null => String::new(),
        Value::String(s) => s.clone(),
        Value::Number(n) => match n.as_f64() {
            // `72.0` from JavaScript arrives as a float; draw it like JS does.
            // Whole floats (`72.0` from JavaScript) print as integers, like JS, up to 1e21.
            Some(f) if n.is_f64() && f.fract() == 0.0 && f.abs() < 1e21 => {
                format!("{:.0}", f + 0.0)
            }
            // Like JS: exponent outside 1e-6 ≤ |x| < 1e21 (`4e-323`, `1.5e+21`).
            Some(f) if n.is_f64() && f != 0.0 && (f.abs() < 1e-6 || f.abs() >= 1e21) => {
                let e = format!("{f:e}");
                match e.split_once('e') {
                    Some((m, x)) if !x.starts_with('-') => format!("{m}e+{x}"),
                    _ => e,
                }
            }
            // Shortest round-trip decimal, no exponent (`0.0001`, `12345678.5`).
            Some(f) if n.is_f64() => format!("{f}"),
            _ => n.to_string(),
        },
        Value::Bool(b) => b.to_string(),
        Value::Array(_) | Value::Object(_) => {
            let mut out = String::new();
            json_text(v, &mut out);
            out
        }
    }
}

/// The one JSON text every port writes for `{{data.obj}}` / `{{data.list}}`: keys sorted by
/// UTF-16 code units (JavaScript's default sort), numbers as JavaScript prints them, strings
/// escaped like `JSON.stringify` (no `\/`), no spaces.
fn json_text(v: &Value, out: &mut String) {
    match v {
        Value::Array(a) => {
            out.push('[');
            for (i, x) in a.iter().enumerate() {
                if i > 0 {
                    out.push(',');
                }
                json_text(x, out);
            }
            out.push(']');
        }
        Value::Object(m) => {
            let mut keys: Vec<&String> = m.keys().collect();
            keys.sort_by(|a, b| a.encode_utf16().cmp(b.encode_utf16()));
            out.push('{');
            for (i, k) in keys.into_iter().enumerate() {
                if i > 0 {
                    out.push(',');
                }
                out.push_str(&Value::String(k.clone()).to_string());
                out.push(':');
                json_text(&m[k], out);
            }
            out.push('}');
        }
        Value::Null => out.push_str("null"),
        Value::String(_) => out.push_str(&v.to_string()),
        _ => out.push_str(&value_text(v)),
    }
}

/// Renderer contract version: a config with `requires.resolve` above it shows `fallback`.
pub const CONTRACT_VERSION: u64 = 5;
use crate::limits::MAX_REPEAT;
pub use crate::limits::MAX_TEMPLATE_DEPTH;

#[derive(Clone)]
struct Scope<'a> {
    strings: Option<&'a Map<String, Value>>,
    fallback_strings: Option<&'a Map<String, Value>>,
    ctx: &'a ResolveContext<'a>,
    /// Root `entry` (contract v5, [`entry_values`]).
    entry: Option<&'a Value>,
    templates: Option<&'a Map<String, Value>>,
    /// Loop / template variables, innermost last (`task`, `arg`, …).
    locals: Vec<(String, Value)>,
    /// Index of the innermost `repeat`.
    index: Option<usize>,
    depth: usize,
    /// Inside a tap field ([`TAP_FIELDS`]): `{{state.…}}` is kept for the tap ([`fill_tap`]).
    tap_field: bool,
}

/// Path under a typed root: `data` → `""`, `data.a.b` → `"a.b"`, `datax` → `None`.
fn data_root_path<'e>(expr: &'e str, root: &str) -> Option<&'e str> {
    match expr.strip_prefix(root)? {
        "" => Some(""),
        rest => rest.strip_prefix('.'),
    }
}

/// Roots whose values keep their JSON type.
const TYPED_ROOTS: [&str; 4] = ["data", "state", "env", "entry"];

/// `data…`, `state…`, `env…` or `entry…`: roots whose values keep their JSON type.
fn is_data_root(expr: &str) -> bool {
    TYPED_ROOTS
        .iter()
        .any(|r| data_root_path(expr, r).is_some())
}

fn split_head(expr: &str) -> (&str, Option<&str>) {
    match expr.split_once('.') {
        Some((h, rest)) => (h, Some(rest)),
        None => (expr, None),
    }
}

fn truthy(v: Option<&Value>) -> bool {
    match v {
        None | Some(Value::Null) | Some(Value::Bool(false)) => false,
        Some(Value::Number(n)) => n.as_f64() != Some(0.0),
        Some(Value::String(s)) => !s.is_empty(),
        Some(Value::Array(a)) => !a.is_empty(),
        Some(_) => true,
    }
}

/// JSON equality where numbers compare by value (`1 == 1.0`).
fn json_eq(a: &Value, b: &Value) -> bool {
    match (a, b) {
        (Value::Number(x), Value::Number(y)) => x.as_f64() == y.as_f64(),
        (Value::Array(x), Value::Array(y)) => {
            x.len() == y.len() && x.iter().zip(y).all(|(a, b)| json_eq(a, b))
        }
        (Value::Object(x), Value::Object(y)) => {
            x.len() == y.len()
                && x.iter()
                    .all(|(k, v)| y.get(k).is_some_and(|w| json_eq(v, w)))
        }
        _ => a == b,
    }
}

impl<'a> Scope<'a> {
    fn child(&self, name: &str, value: Value, index: Option<usize>) -> Scope<'a> {
        let mut s = self.clone();
        s.locals.push((name.to_string(), value));
        if index.is_some() {
            s.index = index;
        }
        s
    }

    fn local(&self, name: &str) -> Option<&Value> {
        self.locals
            .iter()
            .rev()
            .find(|(n, _)| n == name)
            .map(|(_, v)| v)
    }

    fn string(&self, key: &str) -> Option<&Value> {
        self.strings
            .and_then(|m| m.get(key))
            .or_else(|| self.fallback_strings.and_then(|m| m.get(key)))
    }

    /// Typed value of an expression; locals shadow the built-in roots.
    fn lookup_expr(&self, expr: &str) -> Option<Value> {
        let expr = expr.trim();
        let (head, rest) = split_head(expr);
        if let Some(l) = self.local(head) {
            return lookup_path(l, rest.unwrap_or_default()).cloned();
        }
        match expr {
            "index" => return self.index.map(Value::from),
            "locale" => return Some(Value::String(self.ctx.locale.to_string())),
            "instance" => {
                return Some(Value::String(
                    self.ctx.instance.unwrap_or_default().to_string(),
                ))
            }
            _ => {}
        }
        if let Some(key) = expr.strip_prefix("t.") {
            return self.string(key).cloned();
        }
        for (root, value) in [
            ("data", self.ctx.data),
            ("state", self.ctx.state),
            ("env", self.ctx.env),
            ("entry", self.entry),
        ] {
            if let Some(path) = data_root_path(expr, root) {
                return value.and_then(|d| lookup_path(d, path)).cloned();
            }
        }
        None
    }

    fn known_root(&self, expr: &str) -> bool {
        let (head, _) = split_head(expr);
        self.local(head).is_some()
            || matches!(expr, "locale" | "instance")
            || is_data_root(expr)
            || (expr == "index" && self.index.is_some())
    }

    fn placeholder(&self, expr: &str) -> String {
        let expr = expr.trim();
        let (head, _) = split_head(expr);
        if self.local(head).is_none() {
            if let Some(key) = expr.strip_prefix("t.") {
                return self
                    .string(key)
                    .map(value_text)
                    .unwrap_or_else(|| key.to_string());
            }
        }
        let deferred =
            self.tap_field && self.local(head).is_none() && data_root_path(expr, "state").is_some();
        if !self.known_root(expr) || deferred {
            // Unknown root: keep the text so a typo stays visible. `{{state.…}}` in a tap
            // field: kept for the tap, which fills it from the stored state ([`fill_tap`]).
            return format!("{{{{{expr}}}}}");
        }
        self.lookup_expr(expr)
            .map(|v| value_text(&v))
            .unwrap_or_default()
    }

    fn interpolate(&self, s: &str) -> String {
        let mut out = String::with_capacity(s.len());
        let mut rest = s;
        while let Some(start) = rest.find("{{") {
            let Some(len) = rest[start + 2..].find("}}") else {
                break;
            };
            out.push_str(&rest[..start]);
            out.push_str(&self.placeholder(&rest[start + 2..start + 2 + len]));
            rest = &rest[start + 2 + len + 2..];
        }
        out.push_str(rest);
        out
    }

    /// Only `{{state.…}}`; any other `{{…}}` (resolved when drawn, or a kept typo) stays.
    fn fill_state(&self, s: &str) -> String {
        let mut out = String::with_capacity(s.len());
        let mut rest = s;
        while let Some(start) = rest.find("{{") {
            let Some(len) = rest[start + 2..].find("}}") else {
                break;
            };
            let end = start + 2 + len + 2;
            let expr = &rest[start + 2..end - 2];
            out.push_str(&rest[..start]);
            if data_root_path(expr.trim(), "state").is_some() {
                out.push_str(&self.placeholder(expr));
            } else {
                out.push_str(&rest[start..end]);
            }
            rest = &rest[end..];
        }
        out.push_str(rest);
        out
    }

    /// Structured condition (see the module docs). Bad shapes are false.
    fn eval_when(&self, cond: &Value) -> bool {
        let Some(c) = cond.as_object() else {
            return false;
        };
        if let Some(all) = c.get("all").and_then(Value::as_array) {
            return all.iter().all(|x| self.eval_when(x));
        }
        if let Some(any) = c.get("any").and_then(Value::as_array) {
            return any.iter().any(|x| self.eval_when(x));
        }
        if let Some(not) = c.get("not") {
            return !self.eval_when(not);
        }
        let Some(path) = c.get("path").and_then(Value::as_str) else {
            return false;
        };
        let v = self.lookup_expr(path);
        let has = v.as_ref().is_some_and(|v| !v.is_null());
        let ops = ["eq", "ne", "gt", "gte", "lt", "lte", "exists", "in"];
        if !ops.iter().any(|op| c.contains_key(*op)) {
            return truthy(v.as_ref());
        }
        ops.iter()
            .filter_map(|op| c.get(*op).map(|x| (*op, x)))
            .all(|(op, x)| match op {
                "exists" => has == (x == &Value::Bool(true)),
                "eq" => has && json_eq(v.as_ref().unwrap(), x),
                "ne" => has && !json_eq(v.as_ref().unwrap(), x),
                "in" => {
                    has && x
                        .as_array()
                        .is_some_and(|a| a.iter().any(|y| json_eq(v.as_ref().unwrap(), y)))
                }
                _ => match (v.as_ref().and_then(Value::as_f64), x.as_f64()) {
                    (Some(a), Some(b)) => match op {
                        "gt" => a > b,
                        "gte" => a >= b,
                        "lt" => a < b,
                        _ => a <= b,
                    },
                    _ => false,
                },
            })
    }

    /// One array element → zero or more (`repeat` splices, `when` drops, `use` expands).
    fn expand(&self, el: &Value) -> Vec<Value> {
        let Some(m) = el.as_object() else {
            return vec![self.walk(el)];
        };
        if let Some(cond) = m.get("when") {
            if !self.eval_when(cond) {
                return Vec::new();
            }
        }
        match m.get("type").and_then(Value::as_str) {
            Some("repeat") => {
                let items = m
                    .get("each")
                    .and_then(Value::as_str)
                    .and_then(|e| self.lookup_expr(e));
                let (Some(Value::Array(items)), Some(template)) = (items, m.get("template")) else {
                    return Vec::new();
                };
                if !template.is_object() {
                    return Vec::new();
                }
                let name = m
                    .get("as")
                    .and_then(Value::as_str)
                    .filter(|s| !s.is_empty())
                    .unwrap_or("item");
                let limit = m
                    .get("limit")
                    .and_then(whole_u64)
                    .map_or(MAX_REPEAT, |l| (l as usize).min(MAX_REPEAT));
                items
                    .into_iter()
                    .take(limit)
                    .enumerate()
                    .flat_map(|(i, item)| self.child(name, item, Some(i)).expand(template))
                    .collect()
            }
            Some("use") => {
                let tpl = m
                    .get("template")
                    .and_then(Value::as_str)
                    .and_then(|n| self.templates?.get(n))
                    .and_then(Value::as_object);
                let Some(tpl) = tpl.filter(|_| self.depth < MAX_TEMPLATE_DEPTH) else {
                    return Vec::new();
                };
                let mut args = Map::new();
                if let Some(a) = m.get("args").and_then(Value::as_object) {
                    for (k, v) in a {
                        args.insert(k.clone(), self.arg_value(v));
                    }
                }
                // Keys on the `use` element override the template root (instance wins).
                let mut root = tpl.clone();
                for (k, v) in m {
                    if !matches!(k.as_str(), "type" | "template" | "args" | "when") {
                        root.insert(k.clone(), v.clone());
                    }
                }
                let mut inner = self.child("arg", Value::Object(args), None);
                inner.depth += 1;
                inner.expand(&Value::Object(root))
            }
            _ => vec![self.walk(el)],
        }
    }

    /// `when` with every test that is not on `state` decided now: `{"all": []}` (true) or
    /// `{"any": []}` (false), so the tap can re-check it against the state alone.
    fn freeze_when(&self, c: &Value) -> Value {
        let Some(m) = c.as_object() else {
            return c.clone();
        };
        let each = |xs: &Vec<Value>| Value::Array(xs.iter().map(|x| self.freeze_when(x)).collect());
        if let Some(all) = m.get("all").and_then(Value::as_array) {
            return serde_json::json!({ "all": each(all) });
        }
        if let Some(any) = m.get("any").and_then(Value::as_array) {
            return serde_json::json!({ "any": each(any) });
        }
        if let Some(not) = m.get("not") {
            return serde_json::json!({ "not": self.freeze_when(not) });
        }
        if let Some(p) = m.get("path").and_then(Value::as_str) {
            let p = p.trim();
            if self.local("state").is_none() && (p == "state" || p.starts_with("state.")) {
                return c.clone();
            }
        }
        if self.eval_when(c) {
            serde_json::json!({ "all": [] })
        } else {
            serde_json::json!({ "any": [] })
        }
    }

    /// An array's elements. Consecutive siblings with `when`, the same `type` and the same
    /// `label` (two or more, one with a tap field) are variants of one slot: each drawn one's
    /// tap carries them all in `set` ([`VARIANTS_KEY`]), self first, so a tap before the
    /// redraw acts as the variant the state shows now ([`fill_tap`]).
    fn expand_all(&self, items: &[Value]) -> Vec<Value> {
        let has_tap = |m: &Map<String, Value>| TAP_FIELDS.iter().any(|k| m.contains_key(*k));
        let slot = |x: &Value| {
            let m = x.as_object()?;
            let t = m.get("type");
            (m.contains_key("when") && !matches!(t.and_then(Value::as_str), Some("repeat" | "use")))
                .then(|| (t.cloned(), m.get("label").cloned()))
        };
        let mut out = Vec::new();
        let mut i = 0;
        while i < items.len() {
            let head = slot(&items[i]);
            let mut j = i;
            while j < items.len() && head.is_some() && slot(&items[j]) == head {
                j += 1;
            }
            let run: Vec<&Map<String, Value>> =
                items[i..j].iter().filter_map(Value::as_object).collect();
            if run.len() < 2 || !run.iter().any(|m| has_tap(m)) {
                out.extend(self.expand(&items[i]));
                i += 1;
                continue;
            }
            let tap = Scope {
                tap_field: true,
                ..self.clone()
            };
            let variants: Vec<Value> = run
                .iter()
                .map(|m| {
                    let mut v = Map::new();
                    v.insert("when".into(), self.freeze_when(&m["when"]));
                    for k in TAP_FIELDS {
                        if let Some(x) = m.get(k) {
                            v.insert(k.into(), tap.walk(x));
                        }
                    }
                    Value::Object(v)
                })
                .collect();
            for (n, m) in run.iter().enumerate() {
                let mut mine = vec![variants[n].clone()];
                mine.extend(
                    variants
                        .iter()
                        .enumerate()
                        .filter(|(x, _)| *x != n)
                        .map(|(_, v)| v.clone()),
                );
                for mut o in self.expand(&items[i + n]) {
                    if let (Some(om), true) = (o.as_object_mut(), has_tap(m)) {
                        om.remove("action");
                        om.remove("payload");
                        om.insert("set".into(), serde_json::json!({ VARIANTS_KEY: mine }));
                    }
                    out.push(o);
                }
            }
            i = j;
        }
        out
    }

    /// An argument that is exactly one `{{expr}}` keeps the expression's JSON type.
    fn arg_value(&self, v: &Value) -> Value {
        let Some(s) = v.as_str() else {
            return v.clone();
        };
        if let Some(inner) = s.strip_prefix("{{").and_then(|r| r.strip_suffix("}}")) {
            if !inner.contains("{{") && !inner.contains("}}") {
                return self
                    .lookup_expr(inner)
                    .unwrap_or_else(|| Value::String(String::new()));
            }
        }
        Value::String(self.interpolate(s))
    }

    fn walk(&self, v: &Value) -> Value {
        match v {
            Value::String(s) => Value::String(self.interpolate(s)),
            Value::Array(a) => Value::Array(self.expand_all(a)),
            Value::Object(m) => {
                let mut out = Map::new();
                for (k, x) in m {
                    if k != "bind" && k != "when" {
                        let v = if !self.tap_field && TAP_FIELDS.contains(&k.as_str()) {
                            Scope {
                                tap_field: true,
                                ..self.clone()
                            }
                            .walk(x)
                        } else {
                            self.walk(x)
                        };
                        out.insert(k.clone(), v);
                    }
                }
                if let Some(Value::Object(b)) = m.get("bind") {
                    for (field, expr) in b {
                        if let Some(val) = expr.as_str().and_then(|e| self.bound(e)) {
                            out.insert(field.clone(), val);
                        }
                    }
                }
                Value::Object(out)
            }
            other => other.clone(),
        }
    }

    /// Value for `bind: {field: expr}`: data / loop / arg values keep their JSON type
    /// (numbers stay numbers); other expressions render as text. A missing value keeps
    /// the literal.
    fn bound(&self, expr: &str) -> Option<Value> {
        let expr = expr.trim();
        let (head, _) = split_head(expr);
        let typed = self.local(head).is_some()
            || is_data_root(expr)
            || (expr == "index" && self.index.is_some());
        if typed {
            return self.lookup_expr(expr).filter(|v| !v.is_null());
        }
        Some(Value::String(self.placeholder(expr)))
    }

    /// A family root: `use` / `repeat` / `when` apply there too (a dropped root is omitted).
    fn walk_root(&self, v: &Value) -> Option<Value> {
        if v.get("type").and_then(Value::as_str) == Some("repeat") {
            return Some(serde_json::json!({"type": "vstack", "children": self.expand(v)}));
        }
        self.expand(v).into_iter().next()
    }
}

fn strings_table<'a>(config: &'a Value, name: Option<&str>) -> Option<&'a Map<String, Value>> {
    config.get("strings")?.get(name?)?.as_object()
}

fn scope_for<'a>(config: &'a Value, ctx: &'a ResolveContext<'a>) -> Scope<'a> {
    let table = pick_locale_table(config, ctx.locale);
    let def = pick_locale_table(config, "");
    Scope {
        strings: strings_table(config, table.as_deref()),
        fallback_strings: strings_table(config, def.as_deref()),
        ctx,
        entry: entry_values(config, ctx.now_ms),
        templates: config.get("templates").and_then(Value::as_object),
        locals: Vec::new(),
        index: None,
        depth: 0,
        tap_field: false,
    }
}

/// Fields a tap sends: their `{{state.…}}` placeholders are filled at the tap, not when drawn.
pub const TAP_FIELDS: [&str; 3] = ["set", "action", "payload"];

/// Tap time: fill the `{{state.…}}` placeholders resolve kept in a tap field from the
/// placement's merged state right before this tap, so a second tap before the widget
/// redraws builds on the first one's result. Strings inside objects and arrays are filled,
/// other placeholders and values pass through, a missing key fills empty.
pub fn fill_tap(v: &Value, state: Option<&Value>) -> Value {
    if let Some(picked) = pick_variant(v, state) {
        return fill_tap(&picked, state);
    }
    match v {
        Value::String(s) if s.contains("{{") => {
            let ctx = ResolveContext {
                state,
                ..Default::default()
            };
            Value::String(scope_for(&Value::Null, &ctx).fill_state(s))
        }
        Value::Array(a) => Value::Array(a.iter().map(|x| fill_tap(x, state)).collect()),
        Value::Object(m) => Value::Object(
            m.iter()
                .map(|(k, x)| (k.clone(), fill_tap(x, state)))
                .collect(),
        ),
        other => other.clone(),
    }
}

/// Key in a drawn `set` holding the tap variants of a `when` group.
pub const VARIANTS_KEY: &str = "__variants__";

/// A tap whose `set` holds [`VARIANTS_KEY`] takes the tap fields of the first variant whose
/// `when` holds on `state` now, or none when none does; other keys stay.
fn pick_variant(v: &Value, state: Option<&Value>) -> Option<Value> {
    let variants = v.get("set")?.get(VARIANTS_KEY)?.as_array()?;
    let ctx = ResolveContext {
        state,
        ..Default::default()
    };
    let scope = scope_for(&Value::Null, &ctx);
    let mut out = v.as_object()?.clone();
    for k in TAP_FIELDS {
        out.remove(k);
    }
    if let Some(hit) = variants
        .iter()
        .find(|x| x.is_object() && scope.eval_when(&x["when"]))
    {
        for k in TAP_FIELDS {
            if let Some(x) = hit.get(k) {
                out.insert(k.into(), x.clone());
            }
        }
    }
    Some(Value::Object(out))
}

/// Replace placeholders in one string (used for [`crate::models::DataSource`] fields).
pub fn interpolate(config: &Value, ctx: &ResolveContext<'_>, s: &str) -> String {
    scope_for(config, ctx).interpolate(s)
}

/// The config this renderer can show: `fallback` (or a built-in notice) when
/// `requires.resolve` is above [`CONTRACT_VERSION`].
fn effective_config(config: &Value) -> std::borrow::Cow<'_, Value> {
    let need = config
        .get("requires")
        .and_then(|r| r.get("resolve"))
        .and_then(whole_u64);
    if !need.is_some_and(|n| n > CONTRACT_VERSION) {
        return std::borrow::Cow::Borrowed(config);
    }
    let mut out = match config.get("fallback") {
        Some(Value::Object(fb)) => fb.clone(),
        _ => serde_json::json!({"small": {"type": "text", "content": "Update the app to show this widget"}})
            .as_object()
            .cloned()
            .unwrap_or_default(),
    };
    for k in ["version", "strings", "defaultLocale"] {
        if let Some(v) = config.get(k) {
            out.insert(k.into(), v.clone());
        }
    }
    std::borrow::Cow::Owned(Value::Object(out))
}

/// `ctx.data` with `config.preview` merged on top, when [`ResolveContext::is_preview`] is set
/// and the config has a `preview` layer.
fn preview_data(config: &Value, ctx: &ResolveContext<'_>) -> Option<Value> {
    let layer = config
        .get("preview")
        .filter(|v| ctx.is_preview && !v.is_null())?;
    merge_data([ctx.data, Some(layer)])
}

/// Full resolution: active entry, then templates / repeat / when / placeholders / bind.
/// Output has only `version` and the size families.
pub fn resolve(config: &Value, ctx: &ResolveContext<'_>) -> Value {
    let preview_data = preview_data(config, ctx);
    let preview_ctx;
    let ctx = match &preview_data {
        Some(d) => {
            preview_ctx = ResolveContext {
                data: Some(d),
                ..ctx.clone()
            };
            &preview_ctx
        }
        None => ctx,
    };
    let config = effective_config(config);
    let config = config.as_ref();
    let scope = scope_for(config, ctx);
    let layouts = active_layouts(config, ctx.now_ms);
    let mut out = Map::new();
    out.insert(
        "version".into(),
        config
            .get("version")
            .filter(|v| !v.is_null())
            .cloned()
            .unwrap_or(Value::from(1)),
    );
    for (family, v) in layouts {
        if let Some(r) = scope.walk_root(&v) {
            out.insert(family, r);
        }
    }
    Value::Object(out)
}

/// Resolve a free-form object (a Live Activity template, see
/// [`crate::models::resolve_activity`]): element roots (objects with a `type`) like a family
/// root, everything else like any value in a layout. `strings` / `templates` /
/// `defaultLocale` in it work as in a config and are not part of the output.
pub fn resolve_fields(fields: &Value, ctx: &ResolveContext<'_>) -> Value {
    let scope = scope_for(fields, ctx);
    let Some(m) = fields.as_object() else {
        return scope.walk(fields);
    };
    let mut out = Map::new();
    for (k, v) in m {
        if matches!(k.as_str(), "strings" | "templates" | "defaultLocale") {
            continue;
        }
        let r = if v.get("type").is_some() {
            scope.walk_root(v)
        } else {
            Some(scope.walk(v))
        };
        if let Some(r) = r {
            out.insert(k.clone(), r);
        }
    }
    Value::Object(out)
}

/// What a control shows (ADR 0010), from [`resolve_control`].
#[derive(Debug, Clone, PartialEq, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ControlDisplay {
    /// Resolved title.
    pub title: String,
    /// Value text: a button's label, or a toggle's `on` / `off` label.
    pub value: Option<String>,
    /// Symbol name: `systemNameOn` while a toggle is on, else `systemName`.
    pub symbol: String,
    /// Toggle state (`None` for a button).
    pub is_on: Option<bool>,
    /// Resolved tint as JSON (a color string or `{light, dark}`).
    pub tint: Option<Value>,
}

/// Fields of a control that resolution reads.
const CONTROL_FIELDS: [&str; 9] = [
    "title",
    "valueLabel",
    "systemName",
    "systemNameOn",
    "tint",
    "isOn",
    "bind",
    "strings",
    "defaultLocale",
];

/// Display of a control (`ControlConfig` JSON) at draw time: placeholders and typed `bind`
/// like a widget ([`resolve_fields`]), then the toggle state picks the value label and the
/// symbol. `ctx.data` / `ctx.state` arrive merged by the caller (the control's `data` /
/// `state` defaults, then the stored state), as for widgets; `ctx.env.family` is `control`.
pub fn resolve_control(config: &Value, ctx: &ResolveContext<'_>) -> ControlDisplay {
    let pick = |keys: &[&str]| -> Map<String, Value> {
        keys.iter()
            .filter_map(|k| Some((k.to_string(), config.get(*k)?.clone())))
            .collect()
    };
    // `strings` / `defaultLocale` at the top (the scope), the rest as one object so its
    // `bind` applies to its fields.
    let mut root = pick(&CONTROL_FIELDS[7..]);
    root.insert("control".into(), Value::Object(pick(&CONTROL_FIELDS[..7])));
    let resolved = resolve_fields(&Value::Object(root), ctx);
    let r = resolved.get("control").cloned().unwrap_or_default();
    let text = |k: &str| r.get(k).and_then(Value::as_str).map(String::from);
    let is_on = (config.get("kind").and_then(Value::as_str) == Some("toggle"))
        .then(|| r.get("isOn").and_then(Value::as_bool).unwrap_or(false));
    let value = match r.get("valueLabel") {
        Some(Value::String(s)) => Some(s.clone()),
        Some(Value::Object(m)) => m
            .get(if is_on == Some(true) { "on" } else { "off" })
            .and_then(Value::as_str)
            .map(String::from),
        _ => None,
    };
    let symbol = text("systemNameOn")
        .filter(|s| is_on == Some(true) && !s.is_empty())
        .or_else(|| text("systemName"))
        .unwrap_or_default();
    ControlDisplay {
        title: text("title").unwrap_or_default(),
        value,
        symbol,
        is_on,
        tint: r.get("tint").filter(|v| !v.is_null()).cloned(),
    }
}

/// What a Wear OS complication shows (ADR 0014), from [`resolve_complication`].
#[derive(Debug, Clone, PartialEq, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ComplicationDisplay {
    /// Main text.
    pub text: Option<String>,
    /// Secondary text.
    pub title: Option<String>,
    /// Ranged value; `None` when it is not a number.
    pub value: Option<f64>,
    /// Range start (0 unless a number).
    pub min: f64,
    /// Range end (1 unless a number).
    pub max: f64,
    /// Image source fields (`systemName`, `asset`, `url`, `data`) that are set.
    pub icon: Option<Map<String, Value>>,
    /// Tap (`action`, `payload`, `set`) as resolved.
    pub tap: Option<Value>,
}

/// Image source keys of a complication `icon`.
const ICON_FIELDS: [&str; 4] = ["systemName", "asset", "url", "data"];

/// A resolved number field: a number, or a string that parses as one.
fn number_field(v: Option<&Value>) -> Option<f64> {
    match v? {
        Value::Number(n) => n.as_f64(),
        Value::String(s) => s.trim().parse::<f64>().ok().filter(|f| f.is_finite()),
        _ => None,
    }
}

/// The complication slot of a widget config (`config.complication`), resolved like a control
/// ([`resolve_fields`]: `strings` / `defaultLocale` from the config root, `ctx.data` /
/// `ctx.state` merged by the caller). `None` when the config has no slot.
pub fn resolve_complication(
    config: &Value,
    ctx: &ResolveContext<'_>,
) -> Option<ComplicationDisplay> {
    let slot = config.get("complication").filter(|v| v.is_object())?;
    let mut root: Map<String, Value> = ["strings", "defaultLocale"]
        .iter()
        .filter_map(|k| Some((k.to_string(), config.get(*k)?.clone())))
        .collect();
    root.insert("complication".into(), slot.clone());
    let resolved = resolve_fields(&Value::Object(root), ctx);
    let r = resolved.get("complication").cloned().unwrap_or_default();
    let text = |k: &str| r.get(k).and_then(Value::as_str).map(String::from);
    let icon = r.get("icon").and_then(Value::as_object).map(|m| {
        ICON_FIELDS
            .iter()
            .filter_map(|k| Some((k.to_string(), m.get(*k).filter(|v| v.is_string())?.clone())))
            .collect::<Map<String, Value>>()
    });
    Some(ComplicationDisplay {
        text: text("text"),
        title: text("title"),
        value: number_field(r.get("value")),
        min: number_field(r.get("min")).unwrap_or(0.0),
        max: number_field(r.get("max")).unwrap_or(1.0),
        icon: icon.filter(|m| !m.is_empty()),
        tap: r.get("tap").filter(|v| v.is_object()).cloned(),
    })
}

/// `https://` anywhere; plain `http://` only to `localhost` / `127.0.0.1` (development).
/// The host is compared exactly, so `http://localhost.evil.com` and
/// `http://localhost@evil.com` are refused.
pub fn source_url_allowed(url: &str) -> bool {
    if url.starts_with("https://") {
        return true;
    }
    let Some(rest) = url.strip_prefix("http://") else {
        return false;
    };
    let authority = rest.split(['/', '?', '#']).next().unwrap_or_default();
    if authority.contains('@') {
        return false;
    }
    let (host, port) = authority.split_once(':').unwrap_or((authority, ""));
    let host_ok = host.eq_ignore_ascii_case("localhost") || host == "127.0.0.1";
    host_ok && port.chars().all(|c| c.is_ascii_digit())
}

/// Next time a host-rendered surface needs work: the next entry change, or when `source`
/// is due (`last_fetch_ms + refreshMinutes`; now when never fetched or overdue).
pub fn next_wake_ms(config: &Value, now_ms: u64, last_fetch_ms: Option<u64>) -> Option<u64> {
    // Only placeholders of the source fields are filled; they never read the time.
    let ctx = ResolveContext::default();
    let source = source_request(config, &ctx).map(|s| {
        last_fetch_ms
            .map(|t| t.saturating_add(u64::from(s.refresh_minutes) * 60_000))
            .unwrap_or(now_ms)
            .max(now_ms)
    });
    [next_change_ms(config, now_ms), source]
        .into_iter()
        .flatten()
        .min()
}

/// A [`crate::models::DataSource`] with placeholders filled, ready to send.
#[derive(Debug, Clone, PartialEq)]
pub struct SourceRequest {
    /// Request URL.
    pub url: String,
    /// `GET` or `POST`.
    pub method: String,
    /// Header name → value.
    pub headers: Vec<(String, String)>,
    /// Body for `POST`.
    pub body: Option<String>,
    /// Minutes between fetches (`MIN_REFRESH_MINUTES..=MAX_REFRESH_MINUTES`).
    pub refresh_minutes: u32,
}

pub use crate::limits::{DEFAULT_REFRESH_MINUTES, MAX_SOURCE_BYTES};
use crate::limits::{MAX_REFRESH_MINUTES, MIN_REFRESH_MINUTES};

/// The fetch a renderer should make for this config, or `None` without a valid `source`.
/// Only `https://` is allowed (`http://localhost` too, for development).
pub fn source_request(config: &Value, ctx: &ResolveContext<'_>) -> Option<SourceRequest> {
    let src = config.get("source")?;
    let url = interpolate(config, ctx, src.get("url")?.as_str()?);
    if !source_url_allowed(&url) {
        return None;
    }
    let method = match src.get("method").and_then(Value::as_str) {
        Some(m) if m.eq_ignore_ascii_case("post") => "POST",
        _ => "GET",
    }
    .to_string();
    let headers = src
        .get("headers")
        .and_then(Value::as_object)
        .map(|m| {
            m.iter()
                .filter_map(|(k, v)| Some((k.clone(), interpolate(config, ctx, v.as_str()?))))
                .collect()
        })
        .unwrap_or_default();
    let body = if method == "POST" {
        src.get("body")
            .and_then(Value::as_str)
            .map(|b| interpolate(config, ctx, b))
    } else {
        None
    };
    let refresh_minutes = src
        .get("refreshMinutes")
        .and_then(whole_u64)
        .map(|m| m.clamp(MIN_REFRESH_MINUTES.into(), MAX_REFRESH_MINUTES.into()) as u32)
        .unwrap_or(DEFAULT_REFRESH_MINUTES);
    Some(SourceRequest {
        url,
        method,
        headers,
        body,
        refresh_minutes,
    })
}
