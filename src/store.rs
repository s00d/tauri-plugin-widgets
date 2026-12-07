//! Shared storage contract for widget data across platforms.
//!
//! Keys (breaking in 0.4 — no legacy `__widget_config__`):
//! - `config:{widgetId}` — serialized [`crate::models::WidgetConfig`]
//! - `config:{widgetId}#{instance}` — config of one placement (falls back to `config:{widgetId}`)
//! - `data:{widgetId}` / `data:{widgetId}#{instance}` — values for `{{data.…}}` (`setWidgetData`)
//! - `state:{widgetId}` / `state:{widgetId}#{instance}` — local state written by `set` taps
//!   and `setWidgetState`, merged over the config's `state` (widget key, then instance key)
//! - `activity-template:{name}` — Live Activity layout (`registerActivityTemplate`)
//! - `fetched:{widgetId}` / `fetched:{widgetId}#{instance}` — last `source` response (renderer-owned)
//! - `instances:{widgetId}` — `[{id, title}]` the Apple Edit Widget sheet offers
//! - `pending_actions` — JSON array of [`WidgetActionEnvelope`]
//! - `__meta_nonce__` / `__meta_updated_at__` — freshness for multi-transport pick

use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::time::{SystemTime, UNIX_EPOCH};

/// Key prefix for per-widget UI configs.
pub const CONFIG_KEY_PREFIX: &str = "config:";
/// Queue of actions emitted by native widgets for the host to consume.
pub const PENDING_ACTIONS_KEY: &str = "pending_actions";
/// Monotonic freshness counter written with every map mutation.
pub const META_NONCE_KEY: &str = "__meta_nonce__";
/// Unix epoch milliseconds of last map write.
pub const META_UPDATED_AT_KEY: &str = "__meta_updated_at__";

/// String key/value bag persisted by transports. Values stay in their stored form
/// (ADR 0015): decoded only where they are used, never re-encoded by a whole-map write.
pub type DataMap = HashMap<String, StoredValue>;

/// One value as a store holds it: the envelope of ADR 0015, or legacy plain text (0.8.0).
/// No `Deref<Target = str>`: every user picks [`Self::text`] (the value) or
/// [`Self::stored`] (the bytes, for transports, mirrors and equality).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(transparent)]
pub struct StoredValue(String);

impl StoredValue {
    /// The stored form of `text`: always the envelope. Errors over
    /// [`crate::codec::MAX_STORED_VALUE_BYTES`].
    pub fn encode(text: &str) -> crate::Result<Self> {
        crate::codec::pack(text, crate::codec::MAX_STORED_VALUE_BYTES).map(Self)
    }

    /// The envelope of a value the plugin itself builds small (nonces, stamps).
    pub(crate) fn small(text: &str) -> Self {
        Self(crate::codec::envelope(text))
    }

    /// A value read from a medium, in the form it was stored.
    pub fn from_stored(stored: impl Into<String>) -> Self {
        Self(stored.into())
    }

    /// The stored bytes.
    pub fn stored(&self) -> &str {
        &self.0
    }

    /// The value; an error for an envelope that does not decode (strict, every port).
    pub fn text(&self) -> crate::Result<std::borrow::Cow<'_, str>> {
        crate::codec::text(&self.0, crate::codec::MAX_STORED_VALUE_BYTES)
    }

    /// The value for a renderer, which has no caller to return an error to: a broken
    /// envelope is unreadable (logged), as a value that does not parse.
    pub fn readable(&self) -> Option<std::borrow::Cow<'_, str>> {
        self.text()
            .map_err(|e| log::warn!("widget store: {e}"))
            .ok()
    }
}

/// The value at `key` for a renderer ([`StoredValue::readable`]).
pub fn read_value<'a>(map: &'a DataMap, key: &str) -> Option<std::borrow::Cow<'a, str>> {
    map.get(key).and_then(StoredValue::readable)
}

/// A store file's text as a map. A leading UTF-8 BOM (Windows PowerShell 5, Notepad) is
/// skipped: JSON forbids it, but tools that rewrite the file add it.
pub fn parse_store_map(text: &str) -> serde_json::Result<DataMap> {
    serde_json::from_str(text.strip_prefix('\u{feff}').unwrap_or(text))
}

/// Build the storage key for a widget UI config.
pub fn config_key(widget_id: &str) -> String {
    format!("{CONFIG_KEY_PREFIX}{widget_id}")
}

/// Separator between widget id and placement id in store keys. Not in the widget id
/// charset, so `a#b` can never be another widget's id.
pub const INSTANCE_SEPARATOR: char = '#';

/// `widgetId` or `widgetId#instance`: the id a placement's keys are built from.
pub fn scoped_id(widget_id: &str, instance: Option<&str>) -> String {
    match instance.filter(|i| !i.is_empty()) {
        Some(i) => format!("{widget_id}{INSTANCE_SEPARATOR}{i}"),
        None => widget_id.to_string(),
    }
}

/// Key prefix of host-set data for `{{data.…}}`.
pub const DATA_KEY_PREFIX: &str = "data:";
/// Key prefix of the cached `source` response a renderer fetched.
pub const FETCHED_KEY_PREFIX: &str = "fetched:";
/// `source-due:{widgetId[#instance]}`: wall ms of the last host `refreshWidgetSource` that
/// fetched. A WidgetKit extension refetches a cached `source` response older than this
/// (macOS: the extension's cache is out of the host's reach).
pub const SOURCE_DUE_KEY_PREFIX: &str = "source-due:";
/// Key prefix of the instance choices offered in the Apple Edit Widget sheet.
pub const INSTANCES_KEY_PREFIX: &str = "instances:";

/// `data:{scoped id}`.
pub fn data_key(widget_id: &str, instance: Option<&str>) -> String {
    format!("{DATA_KEY_PREFIX}{}", scoped_id(widget_id, instance))
}

/// Key prefix of a placement's local state (`set`, `setWidgetState`).
pub const STATE_KEY_PREFIX: &str = "state:";
/// Key prefix of a stored Live Activity template.
pub const ACTIVITY_TEMPLATE_KEY_PREFIX: &str = "activity-template:";

/// Pending-action name a native widget queues after a `set` tap; payload
/// `{widgetId, instance, state}`. The host emits it as `widget-state-changed`.
pub const STATE_ACTION: &str = "$state";

/// `widget-state-changed` payload `{group, widgetId, instance, state}` for a
/// [`STATE_ACTION`] envelope; `None` for any other action.
pub fn state_event(env: &WidgetActionEnvelope) -> Option<serde_json::Value> {
    use serde_json::Value;
    if env.action != STATE_ACTION {
        return None;
    }
    let p: Value = env
        .payload
        .as_deref()
        .and_then(|p| serde_json::from_str(p).ok())
        .unwrap_or_default();
    Some(serde_json::json!({
        "group": env.group,
        "widgetId": p.get("widgetId").cloned().unwrap_or(Value::String(env.widget_id.clone())),
        "instance": p.get("instance").cloned().unwrap_or(Value::Null),
        "state": p.get("state").cloned().unwrap_or(Value::Null),
    }))
}

/// `state:{scoped id}`.
pub fn state_key(widget_id: &str, instance: Option<&str>) -> String {
    format!("{STATE_KEY_PREFIX}{}", scoped_id(widget_id, instance))
}

/// `activity-template:{name}`.
pub fn activity_template_key(name: &str) -> String {
    format!("{ACTIVITY_TEMPLATE_KEY_PREFIX}{name}")
}

/// `stale:{widgetId}`: a desktop activity window's `staleAt` (Unix ms, empty when unset),
/// read by its renderer for `env.isStale`.
pub fn stale_key(widget_id: &str) -> String {
    format!("stale:{widget_id}")
}

/// A placement's state: config `state` defaults, then the widget's stored layer, then the
/// placement's own (later wins per top-level key). Non-object layers are ignored.
pub fn merged_state(
    layers: &[Option<&serde_json::Value>],
) -> serde_json::Map<String, serde_json::Value> {
    let mut out = serde_json::Map::new();
    for layer in layers.iter().flatten() {
        if let Some(m) = layer.as_object() {
            out.extend(m.iter().map(|(k, v)| (k.clone(), v.clone())));
        }
    }
    out
}

/// Apply a `set` / `setWidgetState` patch to the stored `layer`. Operators read the
/// placement's merged state `current`: `"$toggle"` flips a boolean (missing → `true`),
/// `"$inc"` / `"$dec"` add / subtract 1 (missing → 0 first). `null` removes the key from
/// the layer (the default shows again); any other value is stored as is.
pub fn apply_state_patch(
    layer: &mut serde_json::Map<String, serde_json::Value>,
    current: &serde_json::Map<String, serde_json::Value>,
    patch: &serde_json::Map<String, serde_json::Value>,
) {
    use serde_json::Value;
    for (k, v) in patch {
        let now = current.get(k);
        let step = |d: i64| -> Value {
            match now {
                // Integers stay integers while they fit `i64`; floats and overflow add as f64.
                Some(Value::Number(n)) => n
                    .as_i64()
                    .and_then(|i| i.checked_add(d))
                    .map(Value::from)
                    .unwrap_or_else(|| Value::from(n.as_f64().unwrap_or(0.0) + d as f64)),
                _ => Value::from(d),
            }
        };
        let next = match v {
            Value::Null => {
                layer.remove(k);
                continue;
            }
            Value::String(op) if op == "$toggle" => {
                Value::Bool(!matches!(now, Some(Value::Bool(true))))
            }
            Value::String(op) if op == "$inc" => step(1),
            Value::String(op) if op == "$dec" => step(-1),
            other => other.clone(),
        };
        layer.insert(k.clone(), next);
    }
}

/// `instances:{widgetId}`.
pub fn instances_key(widget_id: &str) -> String {
    format!("{INSTANCES_KEY_PREFIX}{widget_id}")
}

/// Keys a renderer reads for one placement, most specific first: the placement's own,
/// then the widget's.
pub fn lookup_keys(prefix: &str, widget_id: &str, instance: Option<&str>) -> Vec<String> {
    let mut keys = Vec::with_capacity(2);
    if instance.is_some_and(|i| !i.is_empty()) {
        keys.push(format!("{prefix}{}", scoped_id(widget_id, instance)));
    }
    keys.push(format!("{prefix}{widget_id}"));
    keys
}

/// One choice in the Apple Edit Widget sheet (and a label for an Android placement).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct WidgetInstanceOption {
    /// Placement id (`{{instance}}`, `config:{widgetId}#{id}`).
    pub id: String,
    /// Text shown to the user.
    pub title: String,
}

/// A widget currently placed on a home screen, desktop or board.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ActiveWidget {
    /// Logical widget id (WidgetKit kind, `widgetId` of the config).
    pub widget_id: String,
    /// Placement id: Android `appWidgetId`, Apple Edit Widget choice, window label,
    /// Widgets Board id. `None` when the placement has no own identity.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub instance: Option<String>,
    /// `small` | `medium` | `large` when known.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub size: Option<String>,
    /// Unix ms of the last render, when the list comes from render receipts.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub last_seen_ms: Option<u64>,
    /// Native placement id of a live entry (Android `appWidgetId`, window label, Widgets
    /// Board id, Apple `kind|family#n`); `None` for an entry known only from receipts.
    /// Lifecycle events are keyed by it ([`crate::lifecycle`]).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub placement: Option<String>,
}

/// Live placements first (open windows, native lists), then receipt-only ones not already
/// listed; a receipt's `lastSeenMs` / `size` fill gaps of the live entry.
pub fn merge_active(live: Vec<ActiveWidget>, seen: Vec<ActiveWidget>) -> Vec<ActiveWidget> {
    let mut out = live;
    for s in seen {
        match out
            .iter_mut()
            .find(|a| a.widget_id == s.widget_id && a.instance == s.instance)
        {
            Some(a) => {
                a.last_seen_ms = a.last_seen_ms.or(s.last_seen_ms);
                a.placement = a.placement.take().or(s.placement);
                a.size = a.size.take().or(s.size);
            }
            None => out.push(s),
        }
    }
    out.sort_by(|a, b| (&a.widget_id, &a.instance).cmp(&(&b.widget_id, &b.instance)));
    out
}

/// Native placement list + receipts.
///
/// `exact` (Android): the native list names every placement; receipts only fill size and
/// last render, never add. Not exact (iOS: WidgetCenter knows kinds, the extension knows
/// the Edit Widget choice): a kind's receipts with an instance replace its bare entries;
/// kinds no longer placed are dropped even if they rendered recently.
pub fn merge_native_active(
    live: Vec<ActiveWidget>,
    seen: Vec<ActiveWidget>,
    exact: bool,
) -> Vec<ActiveWidget> {
    if exact {
        let mut merged = merge_active(live.clone(), seen);
        merged.retain(|a| {
            live.iter()
                .any(|l| l.widget_id == a.widget_id && l.instance == a.instance)
        });
        return merged;
    }
    let mut out: Vec<ActiveWidget> = Vec::new();
    for l in &live {
        let instances: Vec<&ActiveWidget> = seen
            .iter()
            .filter(|s| s.widget_id == l.widget_id && s.instance.is_some())
            .collect();
        if instances.is_empty() {
            let receipt = seen.iter().find(|s| s.widget_id == l.widget_id);
            out.push(ActiveWidget {
                last_seen_ms: receipt.and_then(|r| r.last_seen_ms),
                ..l.clone()
            });
        } else {
            for s in instances {
                if !out.contains(s) {
                    out.push(s.clone());
                }
            }
        }
    }
    out.sort_by(|a, b| {
        (&a.widget_id, &a.instance, &a.size).cmp(&(&b.widget_id, &b.instance, &b.size))
    });
    out
}

/// Shared-map key where the Windows Widgets Board provider lists its placed instances.
pub const BOARD_WIDGETS_KEY: &str = "board_widgets";

/// `[{widgetId, instance}]` written by `templates/windows-widget` (Store.cs); empty on junk.
pub fn parse_board_widgets(raw: &str) -> Vec<ActiveWidget> {
    #[derive(Deserialize)]
    #[serde(rename_all = "camelCase")]
    struct Board {
        widget_id: String,
        instance: String,
    }
    serde_json::from_str::<Vec<Board>>(raw)
        .unwrap_or_default()
        .into_iter()
        .map(|b| ActiveWidget {
            widget_id: b.widget_id,
            placement: Some(b.instance.clone()),
            instance: Some(b.instance),
            size: Some("medium".into()),
            last_seen_ms: None,
        })
        .collect()
}

/// Receipts older than this do not count as "placed" (WidgetKit renders at least daily).
pub const ACTIVE_RECEIPT_MAX_AGE_MS: u64 = 48 * 60 * 60 * 1000;

/// Active placements from render receipts: one per (widget, instance), newest render
/// wins, older than `max_age_ms` dropped, sorted by widget id then instance.
pub fn active_from_receipts(
    receipts: &[crate::receipt::WidgetRenderReceipt],
    now_ms: u64,
    max_age_ms: u64,
) -> Vec<ActiveWidget> {
    let mut best: HashMap<(String, String), &crate::receipt::WidgetRenderReceipt> = HashMap::new();
    for r in receipts {
        if now_ms.saturating_sub(r.ts) > max_age_ms {
            continue;
        }
        let key = (r.widget_id.clone(), r.instance.clone());
        match best.get(&key) {
            Some(prev) if prev.ts >= r.ts => {}
            _ => {
                best.insert(key, r);
            }
        }
    }
    let mut out: Vec<ActiveWidget> = best
        .into_values()
        .map(|r| ActiveWidget {
            widget_id: r.widget_id.clone(),
            instance: Some(r.instance.clone()).filter(|i| !i.is_empty()),
            size: r.size.clone(),
            last_seen_ms: Some(r.ts),
            placement: None,
        })
        .collect();
    out.sort_by(|a, b| (&a.widget_id, &a.instance).cmp(&(&b.widget_id, &b.instance)));
    out
}

/// Current time as Unix ms.
pub fn now_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis() as u64)
        .unwrap_or(0)
}

/// Read nonce from a data map (0 if missing/invalid).
pub fn map_nonce(map: &DataMap) -> u64 {
    read_value(map, META_NONCE_KEY)
        .and_then(|s| s.parse().ok())
        .unwrap_or(0)
}

/// Read updatedAt from a data map (0 if missing/invalid).
pub fn map_updated_at(map: &DataMap) -> u64 {
    read_value(map, META_UPDATED_AT_KEY)
        .and_then(|s| s.parse().ok())
        .unwrap_or(0)
}

/// Bump nonce + updatedAt on the map (call before persisting).
pub fn touch_meta(map: &mut DataMap) {
    let next = map_nonce(map).saturating_add(1);
    map.insert(META_NONCE_KEY.into(), StoredValue::small(&next.to_string()));
    map.insert(
        META_UPDATED_AT_KEY.into(),
        StoredValue::small(&now_ms().to_string()),
    );
}

/// Like [`touch_meta`], but the new nonce is at least `floor + 1`.
///
/// Needed on Apple: the widget still picks the freshest map across *all*
/// transports. A stale sibling with a higher nonce would otherwise win forever
/// after the host switches to a single writer.
pub fn touch_meta_above(map: &mut DataMap, floor: u64) {
    let next = map_nonce(map)
        .saturating_add(1)
        .max(floor.saturating_add(1));
    map.insert(META_NONCE_KEY.into(), StoredValue::small(&next.to_string()));
    map.insert(
        META_UPDATED_AT_KEY.into(),
        StoredValue::small(&now_ms().to_string()),
    );
}

/// Pick the freshest map among candidates: max nonce, then max updatedAt; a full tie keeps
/// the first. Only freshness counts, never content (ADR 0011 I2): every writer sets
/// `nonce = max + 1` over the maps it read, and wiped siblings carry nonce 0.
pub fn pick_freshest(maps: impl IntoIterator<Item = DataMap>) -> DataMap {
    let mut best: Option<(u64, u64, DataMap)> = None;
    for map in maps {
        let key = (map_nonce(&map), map_updated_at(&map));
        if !best.as_ref().is_some_and(|(n, t, _)| key <= (*n, *t)) {
            best = Some((key.0, key.1, map));
        }
    }
    best.map(|(_, _, m)| m).unwrap_or_default()
}

/// A store change: keys to set (`Some`, stored form) or remove (`None`).
pub type Delta = Vec<(String, Option<StoredValue>)>;

/// A store change in plain text: what the shared write core hands a port (desktop encodes
/// it; mobile passes it to the native store, which encodes).
pub type TextDelta = Vec<(String, Option<String>)>;

/// The stored form of a plain-text change (every value encoded once, here).
pub fn encode_delta(delta: TextDelta) -> crate::Result<Delta> {
    delta
        .into_iter()
        .map(|(k, v)| Ok((k, v.as_deref().map(StoredValue::encode).transpose()?)))
        .collect()
}

/// Apply `delta` to `map`.
pub fn apply_delta(map: &mut DataMap, delta: &Delta) {
    for (k, v) in delta {
        match v {
            Some(v) => map.insert(k.clone(), v.clone()),
            None => map.remove(k),
        };
    }
}

/// Groups the host polls from the start, before any command named one: the configured
/// App Group (so a tap that launched the app is found).
pub fn initial_groups(cfg: &crate::config::WidgetsPluginConfig) -> Vec<String> {
    cfg.app_group
        .iter()
        .map(|g| g.trim())
        .filter(|g| !g.is_empty())
        .map(String::from)
        .collect()
}

/// Action delivered from a native widget back to the host app.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct WidgetActionEnvelope {
    /// Action verb (button / toggle / list row).
    pub action: String,
    /// Optional opaque payload string.
    #[serde(default)]
    pub payload: Option<String>,
    /// Unix epoch milliseconds when the action was enqueued.
    pub ts: u64,
    /// Widget id that emitted the action.
    pub widget_id: String,
    /// App Group / prefs group key.
    pub group: String,
    /// Placement the tap came from, when the platform names one (Windows Widgets Board:
    /// the board's widget instance id; Android: the placement's instance, the scope its
    /// `set` wrote).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub instance: Option<String>,
}

impl WidgetActionEnvelope {
    /// Build an envelope with `ts = now`.
    pub fn new(
        action: impl Into<String>,
        payload: Option<String>,
        widget_id: impl Into<String>,
        group: impl Into<String>,
    ) -> Self {
        Self {
            action: action.into(),
            payload,
            ts: now_ms(),
            widget_id: widget_id.into(),
            group: group.into(),
            instance: None,
        }
    }
}

/// Event stream a queued envelope is delivered on; each opens on its own (see
/// [`ListenerGate`]).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Stream {
    /// `widget-action` (taps).
    Action,
    /// `widget-state-changed` ([`STATE_ACTION`] envelopes).
    State,
}

impl Stream {
    /// The stream `env` is delivered on.
    pub fn of(env: &WidgetActionEnvelope) -> Self {
        if env.action == STATE_ACTION {
            Self::State
        } else {
            Self::Action
        }
    }

    fn bit(self) -> u8 {
        match self {
            Self::Action => 1,
            Self::State => 2,
        }
    }

    /// The stream's wire name: `"action"` / `"state"`.
    pub fn name(self) -> &'static str {
        match self {
            Self::Action => "action",
            Self::State => "state",
        }
    }

    /// A wire name back to its stream.
    pub fn parse(name: &str) -> crate::Result<Self> {
        match name {
            "action" => Ok(Self::Action),
            "state" => Ok(Self::State),
            other => Err(crate::Error::new(format!(
                "unknown stream \"{other}\": \"action\" or \"state\""
            ))),
        }
    }
}

/// A set of [`Stream`]s (the open ones).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct StreamSet(u8);

impl StreamSet {
    /// Every stream.
    pub const ALL: Self = Self(1 | 2);

    /// This set plus `s`.
    pub fn with(self, s: Stream) -> Self {
        Self(self.0 | s.bit())
    }

    /// Whether `s` is in the set.
    pub fn contains(self, s: Stream) -> bool {
        self.0 & s.bit() != 0
    }

    /// No stream.
    pub fn is_empty(self) -> bool {
        self.0 == 0
    }

    /// Wire names of the streams in the set (the native `pollPendingActions` argument).
    pub fn names(self) -> Vec<&'static str> {
        [Stream::Action, Stream::State]
            .into_iter()
            .filter(|s| self.contains(*s))
            .map(Stream::name)
            .collect()
    }
}

/// A tap of `widget_id` as drawn (`{set, action, payload}`, unfilled) waits in the queue as
/// [`crate::board::TAP_ACTION`] when it reads the state while `queue` holds an action of that
/// widget the app has not taken: that action's handler may still write the state it reads
/// (`tests/fixtures/tap-queue/queue-behind-action.json`). Widgets Board and widget window taps.
pub fn waits_behind_action(
    queue: &[WidgetActionEnvelope],
    widget_id: &str,
    drawn: &serde_json::Value,
) -> bool {
    let text = drawn.to_string();
    (text.contains("{{state") || text.contains(crate::resolve::VARIANTS_KEY))
        && queue
            .iter()
            .any(|e| e.widget_id == widget_id && e.action != STATE_ACTION)
}

/// Split a tap queue into the envelopes whose stream is `open` — oldest first (by `ts`;
/// equal `ts` keep queue order) — and the rest, in queue order, which stay queued
/// (ADR 0012 core 6). The Swift (iOS plugin) and Kotlin ports follow the same rule over
/// `tests/fixtures/pending`.
pub fn take_open(
    queue: Vec<WidgetActionEnvelope>,
    open: StreamSet,
) -> (Vec<WidgetActionEnvelope>, Vec<WidgetActionEnvelope>) {
    let (mut taken, kept): (Vec<_>, Vec<_>) = queue
        .into_iter()
        .partition(|e| open.contains(Stream::of(e)));
    taken.sort_by_key(|e| e.ts);
    (taken, kept)
}

/// The event a taken envelope goes out as: `widget-state-changed` for a [`STATE_ACTION`]
/// envelope, else `widget-action` (the one classifier).
pub(crate) fn outgoing(env: &WidgetActionEnvelope) -> crate::outbox::Outgoing {
    match state_event(env) {
        Some(ev) => crate::outbox::Outgoing::new("widget-state-changed", ev),
        None => crate::outbox::Outgoing::new("widget-action", env),
    }
}

/// Gate for emitting queued envelopes, per [`Stream`] and per page.
///
/// A tap that launches the app is queued before any JavaScript listener exists; emitting
/// it then loses it. The host keeps a stream's envelopes queued until a page shows it
/// listens to that stream (`onWidgetAction`'s `poll_pending_actions` opens
/// [`Stream::Action`] of its page), or until `fallback_ms` after that page started, after
/// which the page counts as ready for every stream (apps that only `listen(...)`). A page
/// that (re)loads starts closed again: its old listeners are gone (ADR 0012 core 8). Open =
/// what any page polled, plus what every webview page is ready for (a page's fallback
/// covers only that page). The app's start stands in as a page only until the first
/// webview page is seen; once every page is gone, nothing is open. Times are the app's
/// monotonic clock. Not public API (tests only).
#[doc(hidden)]
#[derive(Debug)]
pub struct ListenerGate {
    pages: std::sync::Mutex<GatePages>,
    started_ms: u64,
    fallback_ms: u64,
}

#[derive(Debug, Default)]
struct GatePages {
    pages: HashMap<String, GatePage>,
    /// A webview page was seen (started or polled): the app's start no longer counts.
    seen: bool,
}

#[derive(Debug, Clone, Copy)]
struct GatePage {
    started_ms: u64,
    open: StreamSet,
}

/// The page of the Rust API (`mark_stream_ready`): never reloads, has no fallback.
const RUST_PAGE: &str = "";

impl ListenerGate {
    /// Default fallback: a webview is listening well within this after its start.
    pub const DEFAULT_FALLBACK_MS: u64 = 10_000;

    /// Closed gate of an app started at `now_ms`.
    pub fn new(now_ms: u64, fallback_ms: u64) -> Self {
        Self {
            pages: std::sync::Mutex::new(GatePages::default()),
            started_ms: now_ms,
            fallback_ms,
        }
    }

    fn pages(&self) -> std::sync::MutexGuard<'_, GatePages> {
        self.pages.lock().unwrap_or_else(|e| e.into_inner())
    }

    /// The page of `webview` loads or reloads at `now_ms`: its streams close.
    pub fn page_started(&self, webview: &str, now_ms: u64) {
        let mut g = self.pages();
        g.seen |= webview != RUST_PAGE;
        g.pages.insert(
            webview.to_string(),
            GatePage {
                started_ms: now_ms,
                open: StreamSet::default(),
            },
        );
    }

    /// The webview is gone, and its page with it.
    pub fn page_gone(&self, webview: &str) {
        self.pages().pages.remove(webview);
    }

    /// The page of `webview` listens to `s`: it stays open until the page reloads. A page
    /// not seen starting counts from the app's start.
    pub fn open_stream(&self, webview: &str, s: Stream) {
        let mut g = self.pages();
        g.seen |= webview != RUST_PAGE;
        let page = g.pages.entry(webview.to_string()).or_insert(GatePage {
            started_ms: self.started_ms,
            open: StreamSet::default(),
        });
        page.open = page.open.with(s);
    }

    /// The webview pages (the Rust API's page has no fallback), each with its start; with
    /// no webview page seen yet, the app's start stands in as the one page.
    fn webview_pages(&self, g: &GatePages) -> Vec<GatePage> {
        if !g.seen {
            return vec![GatePage {
                started_ms: self.started_ms,
                open: StreamSet::default(),
            }];
        }
        g.pages
            .iter()
            .filter(|(label, _)| label.as_str() != RUST_PAGE)
            .map(|(_, p)| *p)
            .collect()
    }

    /// What a page is ready for at `now_ms`: what it polled, or every stream after its
    /// fallback.
    fn page_ready(&self, p: &GatePage, now_ms: u64) -> StreamSet {
        if now_ms.saturating_sub(p.started_ms) >= self.fallback_ms {
            StreamSet::ALL
        } else {
            p.open
        }
    }

    /// The streams whose envelopes may be emitted at `now_ms`: every stream a page (or the
    /// Rust API) polled, plus the streams every webview page is ready for. A fallback
    /// covers only its own page: an old page that never polled does not open a stream
    /// while another page has just (re)loaded and attaches its listeners; no page at all
    /// (after one was seen) opens nothing.
    pub fn open_streams(&self, now_ms: u64) -> StreamSet {
        let g = self.pages();
        let polled = g
            .pages
            .values()
            .fold(StreamSet::default(), |set, p| StreamSet(set.0 | p.open.0));
        let pages = self.webview_pages(&g);
        let ready = if pages.is_empty() {
            StreamSet::default()
        } else {
            pages.iter().fold(StreamSet::ALL, |set, p| {
                StreamSet(set.0 & self.page_ready(p, now_ms).0)
            })
        };
        StreamSet(polled.0 | ready.0)
    }

    /// When the next page fallback may open streams that are closed at `now_ms` (the
    /// `GateFallback` job), if one is still ahead.
    pub fn next_fallback_ms(&self, now_ms: u64) -> Option<u64> {
        if self.open_streams(now_ms) == StreamSet::ALL {
            return None;
        }
        let g = self.pages();
        self.webview_pages(&g)
            .iter()
            .filter(|p| p.open != StreamSet::ALL)
            .map(|p| p.started_ms.saturating_add(self.fallback_ms))
            .filter(|due| *due > now_ms)
            .min()
    }
}

/// Parse pending actions JSON; empty on missing/invalid.
pub fn parse_pending_actions(raw: Option<&str>) -> Vec<WidgetActionEnvelope> {
    let Some(s) = raw.filter(|s| !s.is_empty()) else {
        return Vec::new();
    };
    serde_json::from_str(s).unwrap_or_default()
}

/// Serialize pending actions for storage.
pub fn encode_pending_actions(actions: &[WidgetActionEnvelope]) -> crate::Result<String> {
    Ok(serde_json::to_string(actions)?)
}
