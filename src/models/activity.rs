//! Live activities: a short-lived status surface for an ongoing task.
//!
//! | Platform | Surface |
//! |---|---|
//! | iOS 16.2+ | Live Activity (Lock Screen, Dynamic Island) — `layout` drawn by `TauriLiveActivity` |
//! | Android 8+ | ongoing notification; Android 16 promotes it to a Live Update chip |
//! | macOS / Windows / Linux | Dynamic-Island pill at the top centre (`activitySurface`, default `island`) |
//!
//! One request shape everywhere. Without `layout`, the plugin builds one from `title`,
//! `body`, `progress` and `endsAt` ([`ActivityContent::effective_layout`]), so a plain
//! request looks alike on every OS.

use serde::{Deserialize, Serialize};

#[cfg(feature = "schema")]
use schemars::JsonSchema;

use super::{
    ElementStyle, HStackElement, ImageElement, ProgressElement, SpacerElement, TextElement,
    TimerElement, VStackElement, WidgetElement,
};

/// ActivityKit drops content states over 4 KiB; the same budget applies on every platform
/// so a request that works on desktop does not fail on an iPhone.
pub const MAX_ACTIVITY_BYTES: usize = 4096;

/// A request whose JSON is longer travels in the compact form `{"z","n"}`
/// ([`encode_content_state`]).
pub const COMPACT_THRESHOLD: usize = 1536;

/// Largest request JSON a compact state may inflate to; readers reject a larger `n`.
pub const MAX_INFLATED_BYTES: usize = 65536;

/// The content state for a request's JSON: the JSON itself up to [`COMPACT_THRESHOLD`]
/// bytes, else `{"z": base64(raw deflate), "n": byte length}`. Errors over
/// [`MAX_INFLATED_BYTES`]. The push crate applies the same rule.
pub fn encode_content_state(json: &str) -> crate::Result<String> {
    use base64::Engine as _;
    if json.len() > MAX_INFLATED_BYTES {
        return Err(crate::Error::new(format!(
            "activity request is {} bytes; the limit is {MAX_INFLATED_BYTES}",
            json.len()
        )));
    }
    if json.len() <= COMPACT_THRESHOLD {
        return Ok(json.to_owned());
    }
    let z = base64::engine::general_purpose::STANDARD
        .encode(miniz_oxide::deflate::compress_to_vec(json.as_bytes(), 9));
    Ok(serde_json::to_string(
        &serde_json::json!({ "z": z, "n": json.len() }),
    )?)
}

/// The request JSON of a content state: a plain state as is, a compact one inflated.
/// Errors when a compact state is broken, `n` is over [`MAX_INFLATED_BYTES`] or the result
/// is not `n` bytes of JSON.
pub fn decode_content_state(state: &str) -> crate::Result<String> {
    use base64::Engine as _;
    let bad = |why: &str| crate::Error::new(format!("compact activity state: {why}"));
    let Ok(serde_json::Value::Object(map)) = serde_json::from_str::<serde_json::Value>(state)
    else {
        return Ok(state.to_owned());
    };
    let (Some(z), Some(n), 2) = (map.get("z"), map.get("n"), map.len()) else {
        return Ok(state.to_owned());
    };
    let (Some(z), Some(n)) = (z.as_str(), n.as_u64()) else {
        return Err(bad("z must be a string and n a byte count"));
    };
    if n > MAX_INFLATED_BYTES as u64 {
        return Err(bad("n is over 65536"));
    }
    let deflated = base64::engine::general_purpose::STANDARD
        .decode(z)
        .map_err(|_| bad("z is not base64"))?;
    let json = miniz_oxide::inflate::decompress_to_vec_with_limit(&deflated, n as usize)
        .map_err(|_| bad("z is not raw deflate of n bytes"))?;
    if json.len() as u64 != n {
        return Err(bad("z inflates to another length than n"));
    }
    let json = String::from_utf8(json).map_err(|_| bad("not UTF-8"))?;
    serde_json::from_str::<serde_json::Value>(&json)?;
    Ok(json)
}

/// Start or update request for a live activity.
#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[cfg_attr(feature = "schema", derive(JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct ActivityContent {
    /// Your key for this activity (letters, digits, `.`, `_`, `-`). Starting an id that is
    /// already running updates it.
    pub id: String,
    /// Main line (notification title on Android). Required unless a `template` gives it.
    #[serde(default)]
    pub title: String,
    /// Second line.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub body: Option<String>,
    /// Progress `0..=1`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub progress: Option<f64>,
    /// Android 16 Live Updates `ProgressStyle` track: relative lengths and colors (one
    /// `tint` segment when omitted). Other platforms draw a plain bar.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub progress_segments: Option<Vec<ProgressSegment>>,
    /// Android 16 Live Updates `ProgressStyle` markers along the track.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub progress_points: Option<Vec<ProgressPoint>>,
    /// Unix ms the countdown runs to (live timer; Android status-bar chip countdown).
    #[serde(rename = "endsAt", default, skip_serializing_if = "Option::is_none")]
    pub ends_at: Option<u64>,
    /// SF Symbol name (mapped to Material / emoji off Apple).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub icon: Option<String>,
    /// Accent color (hex) for the icon, progress and Android notification.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tint: Option<String>,
    /// Full layout (Lock Screen, expanded Dynamic Island, desktop window).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub layout: Option<WidgetElement>,
    /// Dynamic Island compact, leading side.
    #[serde(
        rename = "compactLeading",
        default,
        skip_serializing_if = "Option::is_none"
    )]
    pub compact_leading: Option<WidgetElement>,
    /// Dynamic Island compact, trailing side.
    #[serde(
        rename = "compactTrailing",
        default,
        skip_serializing_if = "Option::is_none"
    )]
    pub compact_trailing: Option<WidgetElement>,
    /// Dynamic Island minimal (several activities at once).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub minimal: Option<WidgetElement>,
    /// iOS Lock Screen layout when it should differ from `layout` (the expanded island).
    #[serde(
        rename = "lockScreen",
        default,
        skip_serializing_if = "Option::is_none"
    )]
    pub lock_screen: Option<WidgetElement>,
    /// iOS 18+: Apple Watch Smart Stack / CarPlay layout (the `small` activity family).
    /// Falls back to the Lock Screen slot (`lockScreen`, else `layout`). Other platforms
    /// ignore it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub small: Option<WidgetElement>,
    /// Expanded Dynamic Island, leading region.
    #[serde(
        rename = "islandLeading",
        default,
        skip_serializing_if = "Option::is_none"
    )]
    pub island_leading: Option<WidgetElement>,
    /// Expanded Dynamic Island, trailing region.
    #[serde(
        rename = "islandTrailing",
        default,
        skip_serializing_if = "Option::is_none"
    )]
    pub island_trailing: Option<WidgetElement>,
    /// Expanded Dynamic Island, center region (under the camera).
    #[serde(
        rename = "islandCenter",
        default,
        skip_serializing_if = "Option::is_none"
    )]
    pub island_center: Option<WidgetElement>,
    /// Dynamic Island keyline color (hex).
    #[serde(
        rename = "keylineTint",
        default,
        skip_serializing_if = "Option::is_none"
    )]
    pub keyline_tint: Option<String>,
    /// Lock Screen background color (hex) when the layout has none.
    #[serde(
        rename = "backgroundTint",
        default,
        skip_serializing_if = "Option::is_none"
    )]
    pub background_tint: Option<String>,
    /// Android: small text after the app name (notification sub text).
    #[serde(rename = "subText", default, skip_serializing_if = "Option::is_none")]
    pub sub_text: Option<String>,
    /// Android 16: short text for the promoted status-bar chip (≤ 7 characters).
    #[serde(
        rename = "shortCriticalText",
        default,
        skip_serializing_if = "Option::is_none"
    )]
    pub short_critical_text: Option<String>,
    /// Unix ms the activity started: a stopwatch counts up from it (when `endsAt` is unset).
    #[serde(rename = "startedAt", default, skip_serializing_if = "Option::is_none")]
    pub started_at: Option<u64>,
    /// Android lock-screen visibility: `public` (default), `private`, `secret`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub visibility: Option<String>,
    /// Android notification category (`progress` default, `navigation`, `transport`,
    /// `workout`, `status`, `alarm`, `service`, `event`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub category: Option<String>,
    /// Buttons (Android notification actions, at most 3). Taps arrive as `widget-action`
    /// with `widgetId = "activity.<id>"`.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub actions: Vec<ActivityAction>,
    /// Deep link opened on tap.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub url: Option<String>,
    /// Unix ms after which the OS marks the content outdated (iOS `staleDate`).
    #[serde(rename = "staleAt", default, skip_serializing_if = "Option::is_none")]
    pub stale_at: Option<u64>,
    /// iOS: request an APNs push token (`activity-token` event, `pushToken` in the result).
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub push: bool,
    /// Name of a layout stored with `registerActivityTemplate`: the device fills it with
    /// `data` (`{{data.eta}}`, `when`, `repeat`, …), so updates carry only data. Fields
    /// set on this content override the template's.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub template: Option<String>,
    /// iOS: which of several activities the system shows first (higher wins).
    #[serde(
        rename = "relevanceScore",
        default,
        skip_serializing_if = "Option::is_none"
    )]
    pub relevance_score: Option<f64>,
    /// iOS: alert shown with this update (lights the screen, plays `sound`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub alert: Option<ActivityAlert>,
    /// Unix ms the content was produced: an older update than the shown one is dropped.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub timestamp: Option<u64>,
    /// Values for `{{data.…}}` in the `template`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(
        feature = "schema",
        schemars(with = "Option<serde_json::Map<String, serde_json::Value>>")
    )]
    pub data: Option<serde_json::Value>,
}

/// Alert of a live activity update (iOS `AlertConfiguration`).
#[derive(Debug, Clone, Serialize, Deserialize, Default, PartialEq)]
#[cfg_attr(feature = "schema", derive(JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct ActivityAlert {
    /// Alert title (Apple Watch / notification banner).
    pub title: String,
    /// Alert body.
    pub body: String,
    /// Sound file name in the app bundle; system default when unset.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub sound: Option<String>,
}

/// A button of a live activity.
#[derive(Debug, Clone, Serialize, Deserialize, Default, PartialEq)]
#[cfg_attr(feature = "schema", derive(JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct ActivityAction {
    /// Action verb delivered in `widget-action`.
    pub id: String,
    /// Button text.
    pub label: String,
    /// Icon (SF Symbol; Material / emoji elsewhere).
    #[serde(
        rename = "systemName",
        default,
        skip_serializing_if = "Option::is_none"
    )]
    pub system_name: Option<String>,
    /// Open this deep link instead of queuing a `widget-action`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub url: Option<String>,
}

/// What `start_activity` returns.
#[derive(Debug, Clone, Serialize, Deserialize, Default, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct ActivityHandle {
    /// The request id.
    pub id: String,
    /// `ios` | `android` | `desktop`.
    pub surface: String,
    /// iOS APNs token (hex), when `push` was requested and already known.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub push_token: Option<String>,
}

/// Element slots of a request / template (wire names).
pub const ACTIVITY_SLOTS: [&str; 9] = [
    "layout",
    "lockScreen",
    "small",
    "islandLeading",
    "islandTrailing",
    "islandCenter",
    "compactLeading",
    "compactTrailing",
    "minimal",
];

/// Activities have no state (contract v3): no renderer reads `state:activity.<id>`, so a
/// `set` in an activity element (or below it) is refused. Taps send `action`.
pub fn reject_state(el: &serde_json::Value) -> crate::Result<()> {
    if el.get("set").is_some_and(|s| !s.is_null()) {
        return Err(crate::Error::new(
            "activities have no state: use `action` instead of `set` in an activity",
        ));
    }
    if let Some(children) = el.get("children").and_then(serde_json::Value::as_array) {
        children.iter().try_for_each(reject_state)?;
    }
    el.get("template").map_or(Ok(()), reject_state)
}

/// Widget id under which a desktop activity window stores its config.
pub fn activity_widget_id(id: &str) -> String {
    format!("activity.{id}")
}

impl ActivityContent {
    /// The content state this request travels as ([`encode_content_state`] of its JSON).
    pub fn content_state_json(&self) -> crate::Result<String> {
        encode_content_state(&serde_json::to_string(self)?)
    }

    /// Bytes of the content state ActivityKit stores: `ContentState { json }` with
    /// [`Self::content_state_json`] as the escaped `json` string, so every `"` and `\` costs
    /// one byte more than in the state itself.
    pub fn content_state_bytes(&self) -> crate::Result<usize> {
        let json = self.content_state_json()?;
        Ok(serde_json::to_vec(&serde_json::json!({ "json": json }))?.len())
    }

    /// Reject what no platform can show: empty id or title, bad charset, too many actions,
    /// progress out of range, `set` in a slot ([`reject_state`]), a request over [`MAX_INFLATED_BYTES`], content state over
    /// [`MAX_ACTIVITY_BYTES`] ([`Self::content_state_bytes`]).
    pub fn validate(&self) -> crate::Result<()> {
        crate::group::validate_widget_id(&self.id)?;
        if let Some(t) = self.template.as_deref() {
            crate::group::validate_widget_id(t)?;
        }
        // A templated request may take its title from the template.
        if self.template.is_none() && self.title.trim().is_empty() {
            return Err(crate::Error::new("activity title must not be empty"));
        }
        if self.actions.len() > 3 {
            return Err(crate::Error::new("an activity has at most 3 actions"));
        }
        if let Some(p) = self.progress {
            if !(0.0..=1.0).contains(&p) {
                return Err(crate::Error::new("activity progress must be within 0..=1"));
            }
        }
        if let Some(v) = self.visibility.as_deref() {
            if !matches!(v, "public" | "private" | "secret") {
                return Err(crate::Error::new(
                    "activity visibility must be public, private or secret",
                ));
            }
        }
        if let Some(c) = self.category.as_deref() {
            const CATS: [&str; 8] = [
                "progress",
                "navigation",
                "transport",
                "workout",
                "status",
                "alarm",
                "service",
                "event",
            ];
            if !CATS.contains(&c) {
                return Err(crate::Error::new(format!(
                    "activity category must be one of {}",
                    CATS.join(", ")
                )));
            }
        }
        let json = serde_json::to_value(self)?;
        for slot in ACTIVITY_SLOTS {
            if let Some(el) = json.get(slot) {
                reject_state(el)?;
            }
        }
        let bytes = self.content_state_bytes()?;
        if bytes > MAX_ACTIVITY_BYTES {
            return Err(crate::Error::new(format!(
                "activity content state is {bytes} bytes; the limit is {MAX_ACTIVITY_BYTES} (ActivityKit)"
            )));
        }
        Ok(())
    }

    /// The request with `layout` filled by [`Self::effective_layout`]: what every surface
    /// receives, so a native renderer never needs its own default.
    pub fn filled(mut self) -> Self {
        self.layout = Some(self.effective_layout());
        self
    }

    /// `layout`, or one built from the plain fields: icon + title, body, timer, progress.
    pub fn effective_layout(&self) -> WidgetElement {
        if let Some(l) = &self.layout {
            return l.clone();
        }
        let tint = self.tint.clone().map(super::ColorValue::Solid);
        let mut head: Vec<WidgetElement> = Vec::new();
        if let Some(icon) = &self.icon {
            head.push(WidgetElement::Image(ImageElement {
                system_name: Some(icon.clone()),
                size: Some(18.0),
                color: tint.clone(),
                ..Default::default()
            }));
        }
        head.push(WidgetElement::Text(TextElement {
            content: self.title.clone(),
            font_size: Some(15.0),
            font_weight: Some(super::FontWeight::Semibold),
            line_limit: Some(1),
            ..Default::default()
        }));
        // Countdown to `endsAt`, else a stopwatch from `startedAt`.
        let timer = match (self.ends_at, self.started_at) {
            (Some(end), _) => Some((end, super::TimerCounting::Down)),
            (None, Some(start)) => Some((start, super::TimerCounting::Up)),
            _ => None,
        };
        if let Some((at, counting)) = timer {
            head.push(WidgetElement::Spacer(SpacerElement::default()));
            head.push(WidgetElement::Timer(TimerElement {
                target_date: iso8601_utc(at),
                counting: Some(counting),
                font_size: Some(15.0),
                ..Default::default()
            }));
        }
        let mut rows = vec![WidgetElement::HStack(HStackElement {
            children: head,
            spacing: Some(8.0),
            ..Default::default()
        })];
        if let Some(body) = &self.body {
            rows.push(WidgetElement::Text(TextElement {
                content: body.clone(),
                font_size: Some(13.0),
                line_limit: Some(2),
                ..Default::default()
            }));
        }
        if let Some(p) = self.progress {
            rows.push(WidgetElement::Progress(ProgressElement {
                value: p,
                tint,
                ..Default::default()
            }));
        }
        if !self.actions.is_empty() {
            rows.push(WidgetElement::HStack(HStackElement {
                children: self
                    .actions
                    .iter()
                    .map(|a| {
                        WidgetElement::Button(super::ButtonElement {
                            label: a.label.clone(),
                            action: a.url.is_none().then(|| a.id.clone()),
                            url: a.url.clone(),
                            system_name: a.system_name.clone(),
                            ..Default::default()
                        })
                    })
                    .collect(),
                spacing: Some(8.0),
                ..Default::default()
            }));
        }
        WidgetElement::VStack(VStackElement {
            children: rows,
            spacing: Some(6.0),
            alignment: Some(super::HorizontalAlignment::Leading),
            justify: None,
            style: ElementStyle {
                padding: Some(super::PaddingValue::Uniform(12.0)),
                ..Default::default()
            },
        })
    }
}

/// Keys of a template that set its resolution scope and are never part of the content.
const SCOPE_KEYS: [&str; 3] = ["strings", "templates", "defaultLocale"];

/// The stored template of a templated request (`activity-template:{name}`, read by
/// `lookup`) as JSON; `None` without `template`; errors when it is not registered.
pub fn activity_template(
    content: &ActivityContent,
    lookup: impl Fn(&str) -> Option<String>,
) -> crate::Result<Option<serde_json::Value>> {
    let Some(name) = content.template.as_deref() else {
        return Ok(None);
    };
    let raw = lookup(&crate::store::activity_template_key(name))
        .filter(|s| !s.is_empty())
        .ok_or_else(|| {
            crate::Error::new(format!(
                "activity template \"{name}\" is not registered (registerActivityTemplate)"
            ))
        })?;
    Ok(Some(serde_json::from_str(&raw)?))
}

/// `fields` of a template with the request's own fields over them: a blank request title
/// takes the template's, `template` and `data` stay out.
fn merge_request(
    mut merged: serde_json::Map<String, serde_json::Value>,
    content: &ActivityContent,
) -> crate::Result<ActivityContent> {
    let serde_json::Value::Object(own) = serde_json::to_value(content)? else {
        return Ok(content.clone());
    };
    for (k, v) in own {
        let empty_title = k == "title" && v.as_str().is_some_and(|t| t.trim().is_empty());
        if !(empty_title || k == "template" || k == "data") {
            merged.insert(k, v);
        }
    }
    merged
        .entry("title")
        .or_insert_with(|| serde_json::Value::String(String::new()));
    Ok(serde_json::from_value(serde_json::Value::Object(merged))?)
}

/// A templated request with the stored template applied: the template (read by `lookup`
/// from `activity-template:{name}`) is resolved with `content.data` and `ctx` (time,
/// locale, `env`) like a widget config (`{{data.x}}`, `when`, `repeat`, …), then fields
/// set on `content` override it. Returns `content` unchanged without `template`; errors
/// when the template is missing. `ctx.data` is ignored: the data is the request's.
pub fn resolve_activity_with(
    content: ActivityContent,
    lookup: impl Fn(&str) -> Option<String>,
    ctx: &crate::resolve::ResolveContext<'_>,
) -> crate::Result<ActivityContent> {
    let Some(template) = activity_template(&content, lookup)? else {
        return Ok(content);
    };
    let ctx = crate::resolve::ResolveContext {
        data: content.data.as_ref(),
        ..ctx.clone()
    };
    let merged = match crate::resolve::resolve_fields(&template, &ctx) {
        serde_json::Value::Object(m) => m,
        _ => serde_json::Map::new(),
    };
    merge_request(merged, &content)
}

/// [`resolve_activity_with`] with an empty context.
#[deprecated(
    note = "use resolve_activity_with: without a context, time / locale / env resolve empty"
)]
pub fn resolve_activity(
    content: ActivityContent,
    lookup: impl Fn(&str) -> Option<String>,
) -> crate::Result<ActivityContent> {
    resolve_activity_with(content, lookup, &Default::default())
}

/// The config a renderer draws for an activity (`config:activity.<id>`, `small` and
/// `medium`): with a `template`, its fields merged with the request *unresolved*, plus the
/// template's `strings` / `templates` / `defaultLocale`, so the renderer resolves it at
/// render time with the stored `data:` and its own `env`, time and locale; else the
/// request's effective layout.
pub fn activity_config(
    content: &ActivityContent,
    template: Option<&serde_json::Value>,
) -> crate::Result<super::WidgetConfig> {
    let mut cfg = serde_json::Map::new();
    let layout = match template.and_then(serde_json::Value::as_object) {
        Some(t) => {
            let mut fields = t.clone();
            for k in SCOPE_KEYS {
                if let Some(v) = fields.remove(k) {
                    cfg.insert(k.into(), v);
                }
            }
            merge_request(fields, content)?.effective_layout()
        }
        None => content.effective_layout(),
    };
    let layout = serde_json::to_value(layout)?;
    cfg.insert("small".into(), layout.clone());
    cfg.insert("medium".into(), layout);
    Ok(serde_json::from_value(serde_json::Value::Object(cfg))?)
}

/// `YYYY-MM-DDTHH:MM:SSZ` for Unix ms (the timer element takes ISO-8601).
pub fn iso8601_utc(ms: u64) -> String {
    let secs = (ms / 1000) as i64;
    let (days, rem) = (secs.div_euclid(86_400), secs.rem_euclid(86_400));
    // Howard Hinnant's civil_from_days.
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let y = yoe + era * 400 + i64::from(m <= 2);
    format!(
        "{y:04}-{m:02}-{d:02}T{:02}:{:02}:{:02}Z",
        rem / 3600,
        rem % 3600 / 60,
        rem % 60
    )
}

/// One part of an Android Live Updates progress track ([`ActivityContent::progress_segments`]).
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[cfg_attr(feature = "schema", derive(JsonSchema))]
pub struct ProgressSegment {
    /// Relative length (any positive unit; lengths are normalized).
    pub length: f64,
    /// Hex color; `tint` when omitted.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub color: Option<String>,
}

/// A marker on an Android Live Updates progress track ([`ActivityContent::progress_points`]).
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[cfg_attr(feature = "schema", derive(JsonSchema))]
pub struct ProgressPoint {
    /// Position `0..=1` along the track.
    pub at: f64,
    /// Hex color; `tint` when omitted.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub color: Option<String>,
}
