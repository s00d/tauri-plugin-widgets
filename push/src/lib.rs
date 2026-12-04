//! Server-side sender for [tauri-plugin-widgets](https://github.com/s00d/tauri-plugin-widgets)
//! live activities.
//!
//! - **iOS**: ActivityKit push notifications over APNs (token auth, `.p8` key). Start an
//!   activity with a push-to-start token, update and end it with the activity's own token.
//! - **Android**: an FCM HTTP v1 data message that the app forwards to
//!   `TauriWidgetsPush.handle(context, remoteMessage.data)`.
//!
//! The message carries the same `ActivityContent` JSON the app passes to `startActivity`
//! (4 KiB at most on the wire; content over 1536 bytes travels deflated as `{"z", "n"}`).
//!
//! ```no_run
//! # async fn run() -> Result<(), tauri_plugin_widgets_push::Error> {
//! use tauri_plugin_widgets_push::{Alert, Apns, Fcm, Message, Sender, Target};
//! use serde_json::json;
//!
//! let sender = Sender::builder()
//!     .apns(Apns::new("TEAMID1234", "KEYID12345", &std::fs::read_to_string("AuthKey.p8")?,
//!         "com.example.app", "group.com.example.app")?)
//!     .fcm(Fcm::from_service_account_json(&std::fs::read_to_string("service-account.json")?)?)
//!     .build();
//!
//! let content = json!({ "id": "order.42", "title": "Order #42", "progress": 0.3 });
//! let start = Message::start(content).alert(Alert::new("Order #42", "Driver assigned"));
//! sender.send(&start, &Target::ApnsPushToStart { token: "…hex…".into() }).await?;
//! sender.send(&start, &Target::Fcm { token: "…fcm token…".into() }).await?;
//! # Ok(()) }
//! ```

mod apns;
mod fcm;

use std::sync::Arc;
use std::time::{SystemTime, UNIX_EPOCH};

use serde::Serialize;
use serde_json::Value;

pub use apns::Apns;
pub use fcm::Fcm;

/// The ActivityKit content-state budget; the plugin checks the same limit on the device.
pub const MAX_PAYLOAD_BYTES: usize = 4096;

/// What a push does to the activity.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Event {
    Start,
    Update,
    End,
}

impl Event {
    fn as_str(self) -> &'static str {
        match self {
            Event::Start => "start",
            Event::Update => "update",
            Event::End => "end",
        }
    }
}

/// iOS alert shown with the push (lights the screen). APNs requires one on `start`.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Alert {
    pub title: String,
    pub body: String,
    /// Sound file in the app bundle, or `"default"`.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub sound: Option<String>,
}

impl Alert {
    pub fn new(title: impl Into<String>, body: impl Into<String>) -> Self {
        Self {
            title: title.into(),
            body: body.into(),
            sound: None,
        }
    }
}

/// One activity push. Times are Unix **milliseconds**, like `ActivityContent`.
#[derive(Debug, Clone, PartialEq)]
pub struct Message {
    pub event: Event,
    /// The `ActivityContent` JSON (`id` required), as the app would pass to `startActivity`.
    pub content: Value,
    pub alert: Option<Alert>,
    /// iOS: when the system marks the content outdated.
    pub stale_at: Option<u64>,
    /// iOS `end`: when the ended activity leaves the Lock Screen.
    pub dismiss_at: Option<u64>,
    /// When the content was produced; an older push than the shown one is dropped. Also
    /// written into `content.timestamp` when the content has none.
    pub timestamp: u64,
    /// iOS: which activity the system shows first (higher wins).
    pub relevance_score: Option<f64>,
}

impl Message {
    /// A message stamped with the current time.
    pub fn new(event: Event, content: Value) -> Self {
        Self {
            event,
            content,
            alert: None,
            stale_at: None,
            dismiss_at: None,
            timestamp: now_ms(),
            relevance_score: None,
        }
    }
    pub fn start(content: Value) -> Self {
        Self::new(Event::Start, content)
    }
    pub fn update(content: Value) -> Self {
        Self::new(Event::Update, content)
    }
    pub fn end(content: Value) -> Self {
        Self::new(Event::End, content)
    }
    pub fn alert(mut self, alert: Alert) -> Self {
        self.alert = Some(alert);
        self
    }

    /// The activity id and the content state as sent: the content (with `timestamp`) in the
    /// plain or compact form ([`content_state`]); checks the 64 KiB and 4 KiB budgets and
    /// refuses `set` in a slot ([`reject_state`]).
    fn prepared_content(&self) -> Result<(String, String), Error> {
        let Value::Object(mut map) = self.content.clone() else {
            return Err(Error::Invalid("content must be a JSON object".into()));
        };
        let id = match map.get("id") {
            Some(Value::String(id)) if !id.trim().is_empty() => id.clone(),
            _ => {
                return Err(Error::Invalid(
                    "content.id must be a non-empty string".into(),
                ))
            }
        };
        for slot in ACTIVITY_SLOTS {
            if let Some(el) = map.get(slot) {
                reject_state(el)?;
            }
        }
        map.entry("timestamp").or_insert(self.timestamp.into());
        let json = serde_json::to_string(&Value::Object(map))?;
        if json.len() > MAX_INFLATED_BYTES {
            return Err(Error::TooLarge(json.len()));
        }
        let state = content_state(&json);
        if state.len() > MAX_PAYLOAD_BYTES {
            return Err(Error::TooLarge(state.len()));
        }
        Ok((id, state))
    }
}

/// Element slots of activity content (the plugin's `ACTIVITY_SLOTS`).
const ACTIVITY_SLOTS: [&str; 9] = [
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

/// Activities have no state: `set` on a slot element, in its `children` or a `repeat`
/// `template` is refused, as the plugin's `reject_state` refuses it. Taps send `action`.
fn reject_state(el: &Value) -> Result<(), Error> {
    if el.get("set").is_some_and(|s| !s.is_null()) {
        return Err(Error::Invalid(
            "activities have no state: use `action` instead of `set` in an activity".into(),
        ));
    }
    if let Some(children) = el.get("children").and_then(Value::as_array) {
        children.iter().try_for_each(reject_state)?;
    }
    el.get("template").map_or(Ok(()), reject_state)
}

/// Content JSON longer than this travels compact: `{"z": base64(raw deflate), "n": length}`
/// (the plugin's `COMPACT_THRESHOLD`; ADR 0008 §7).
pub const COMPACT_THRESHOLD: usize = 1536;
/// Largest content JSON the app inflates (`n` over it is rejected on the device).
pub const MAX_INFLATED_BYTES: usize = 65536;

/// The content state for a content JSON of at most [`MAX_INFLATED_BYTES`]: the JSON itself
/// up to [`COMPACT_THRESHOLD`] bytes, else the compact form. Same rule as the plugin's
/// `encode_content_state`.
fn content_state(json: &str) -> String {
    use base64::Engine as _;
    if json.len() <= COMPACT_THRESHOLD {
        return json.to_owned();
    }
    let z = base64::engine::general_purpose::STANDARD
        .encode(miniz_oxide::deflate::compress_to_vec(json.as_bytes(), 9));
    serde_json::json!({ "z": z, "n": json.len() }).to_string()
}

/// Where a push goes.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Target {
    /// iOS 17.2+ push-to-start token (`getActivityPushToStartToken`): `start` only.
    ApnsPushToStart { token: String },
    /// The activity's own push token (`pushToken` / `activity-token`): `update` and `end`.
    ApnsActivity { token: String },
    /// FCM registration token of the Android app: every event.
    Fcm { token: String },
}

#[derive(Debug, thiserror::Error)]
pub enum Error {
    #[error("invalid message: {0}")]
    Invalid(String),
    #[error("payload is {0} bytes; the limit is {MAX_PAYLOAD_BYTES} (ActivityKit)")]
    TooLarge(usize),
    #[error("{0} target: {1}")]
    TargetMismatch(&'static str, String),
    #[error("{0} is not configured on this sender")]
    NotConfigured(&'static str),
    #[error("credentials: {0}")]
    Credentials(String),
    #[error("APNs rejected the push ({status}): {reason}")]
    Apns { status: u16, reason: String },
    #[error("FCM rejected the push ({status}): {body}")]
    Fcm { status: u16, body: String },
    #[error("OAuth token request failed ({status}): {body}")]
    OAuth { status: u16, body: String },
    /// Transport failure (connect, timeout, TLS, body). Built without the request URL: an
    /// APNs URL ends with the device token, which must not reach logs.
    #[error(transparent)]
    Http(reqwest::Error),
    #[error(transparent)]
    Json(#[from] serde_json::Error),
    #[error(transparent)]
    Io(#[from] std::io::Error),
}

impl From<reqwest::Error> for Error {
    fn from(e: reqwest::Error) -> Self {
        Error::Http(e.without_url())
    }
}

/// Connect and whole-request limit of every push / token request: a provider that stops
/// answering fails the send instead of holding it forever.
pub const HTTP_TIMEOUT: std::time::Duration = std::time::Duration::from_secs(10);

/// Unix seconds; replaceable in tests ([`SenderBuilder::clock`]).
pub(crate) type Clock = Arc<dyn Fn() -> u64 + Send + Sync>;

fn now_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis() as u64)
        .unwrap_or(0)
}

/// Sends activity pushes; holds the HTTP client and the cached auth tokens. Cheap to share
/// behind an `Arc`; `send` takes `&self`.
pub struct Sender {
    http: reqwest::Client,
    apns: Option<Apns>,
    fcm: Option<Fcm>,
    clock: Clock,
}

#[derive(Default)]
pub struct SenderBuilder {
    apns: Option<Apns>,
    fcm: Option<Fcm>,
    clock: Option<Clock>,
}

impl SenderBuilder {
    pub fn apns(mut self, apns: Apns) -> Self {
        self.apns = Some(apns);
        self
    }
    pub fn fcm(mut self, fcm: Fcm) -> Self {
        self.fcm = Some(fcm);
        self
    }
    /// Unix-seconds clock for token lifetimes (tests); the system clock by default.
    pub fn clock(mut self, clock: impl Fn() -> u64 + Send + Sync + 'static) -> Self {
        self.clock = Some(Arc::new(clock));
        self
    }
    pub fn build(self) -> Sender {
        Sender {
            http: reqwest::Client::builder()
                .connect_timeout(HTTP_TIMEOUT)
                .timeout(HTTP_TIMEOUT)
                .build()
                .expect("reqwest client with timeouts"),
            apns: self.apns,
            fcm: self.fcm,
            clock: self.clock.unwrap_or_else(|| Arc::new(|| now_ms() / 1000)),
        }
    }
}

impl Sender {
    pub fn builder() -> SenderBuilder {
        SenderBuilder::default()
    }

    /// WidgetKit push (iOS / macOS 26+) to a widget push token (`getWidgetPushToken`, or
    /// the extension's `pushTokenEndpoint` report): the system reloads the app's widget
    /// timelines when its budget allows; a widget with `source` fetches fresh data then.
    pub async fn reload_widgets(&self, token: &str) -> Result<(), Error> {
        let apns = self.apns.as_ref().ok_or(Error::NotConfigured("APNs"))?;
        apns.reload(&self.http, &self.clock, token, "widgets").await
    }

    /// Controls push (iOS 18+ / macOS 26+) to a control push token (`getControlPushTokens`):
    /// the system asks the control's value provider again (`apns-push-type: controls`). The
    /// control must be built with the push handler (`tauri-widgets init-ios --control-push`).
    pub async fn reload_controls(&self, token: &str) -> Result<(), Error> {
        let apns = self.apns.as_ref().ok_or(Error::NotConfigured("APNs"))?;
        apns.reload(&self.http, &self.clock, token, "controls")
            .await
    }

    /// Validate, then send one push. Every check (event / target pairing, content shape,
    /// 4 KiB) runs before any request.
    pub async fn send(&self, message: &Message, target: &Target) -> Result<(), Error> {
        let (id, state) = message.prepared_content()?;
        match target {
            Target::ApnsPushToStart { token } | Target::ApnsActivity { token } => {
                let to_start = matches!(target, Target::ApnsPushToStart { .. });
                if to_start != (message.event == Event::Start) {
                    return Err(Error::TargetMismatch(
                        "APNs",
                        "start goes to a push-to-start token, update and end to the activity token"
                            .into(),
                    ));
                }
                let apns = self.apns.as_ref().ok_or(Error::NotConfigured("APNs"))?;
                apns.send(&self.http, &self.clock, message, &id, &state, token)
                    .await
            }
            Target::Fcm { token } => {
                let fcm = self.fcm.as_ref().ok_or(Error::NotConfigured("FCM"))?;
                fcm.send(&self.http, &self.clock, message, &state, token)
                    .await
            }
        }
    }
}
