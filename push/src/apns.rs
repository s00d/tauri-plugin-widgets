//! APNs Live Activity pushes with token-based auth.

use std::sync::Mutex;

use jsonwebtoken::{Algorithm, EncodingKey, Header};
use serde_json::{json, Map, Value};

use crate::{Clock, Error, Event, Message, MAX_PAYLOAD_BYTES};

pub const PRODUCTION: &str = "https://api.push.apple.com";
pub const SANDBOX: &str = "https://api.sandbox.push.apple.com";

/// Apple wants a new provider token at most every 60 minutes and at least 20 minutes apart.
const JWT_REFRESH_SECS: u64 = 50 * 60;

/// APNs credentials and app identity. The provider JWT is signed here and cached.
pub struct Apns {
    team_id: String,
    key_id: String,
    key: EncodingKey,
    bundle_id: String,
    group: String,
    endpoint: String,
    /// `(jwt, issued_at)`: owned here, reused until it nears Apple's limit.
    jwt: Mutex<Option<(String, u64)>>,
}

impl Apns {
    /// `key_p8` is the `.p8` file's text (PKCS#8 PEM). `group` is the App Group the plugin
    /// uses (`TauriActivityAttributes.group`). Sends to production APNs.
    pub fn new(
        team_id: &str,
        key_id: &str,
        key_p8: &str,
        bundle_id: &str,
        group: &str,
    ) -> Result<Self, Error> {
        let key = EncodingKey::from_ec_pem(key_p8.as_bytes())
            .map_err(|e| Error::Credentials(format!("APNs .p8 key: {e}")))?;
        Ok(Self {
            team_id: team_id.into(),
            key_id: key_id.into(),
            key,
            bundle_id: bundle_id.into(),
            group: group.into(),
            endpoint: PRODUCTION.into(),
            jwt: Mutex::new(None),
        })
    }

    /// Development builds (Xcode-signed apps) get sandbox tokens.
    pub fn sandbox(self) -> Self {
        self.endpoint(SANDBOX)
    }

    /// Base URL of the APNs server (no trailing slash).
    pub fn endpoint(mut self, url: &str) -> Self {
        self.endpoint = url.trim_end_matches('/').into();
        self
    }

    fn provider_token(&self, now: u64) -> Result<String, Error> {
        let mut cached = self.jwt.lock().unwrap_or_else(|p| p.into_inner());
        if let Some((jwt, issued)) = cached.as_ref() {
            if now.saturating_sub(*issued) < JWT_REFRESH_SECS {
                return Ok(jwt.clone());
            }
        }
        let mut header = Header::new(Algorithm::ES256);
        header.kid = Some(self.key_id.clone());
        let claims = json!({ "iss": self.team_id, "iat": now });
        let jwt = jsonwebtoken::encode(&header, &claims, &self.key)
            .map_err(|e| Error::Credentials(format!("APNs JWT: {e}")))?;
        *cached = Some((jwt.clone(), now));
        Ok(jwt)
    }

    fn forget_token(&self) {
        *self.jwt.lock().unwrap_or_else(|p| p.into_inner()) = None;
    }

    /// The `aps` payload (see Apple's "Starting and updating Live Activities with ActivityKit
    /// push notifications"); `content-state` mirrors `TauriActivityAttributes.ContentState`.
    pub(crate) fn payload(
        &self,
        message: &Message,
        id: &str,
        state: &str,
    ) -> Result<Vec<u8>, Error> {
        let mut aps = Map::new();
        aps.insert("timestamp".into(), (message.timestamp / 1000).into());
        aps.insert("event".into(), message.event.as_str().into());
        aps.insert("content-state".into(), json!({ "json": state }));
        if message.event == Event::Start {
            if message.alert.is_none() {
                return Err(Error::Invalid(
                    "APNs push-to-start requires an alert".into(),
                ));
            }
            aps.insert("attributes-type".into(), "TauriActivityAttributes".into());
            aps.insert(
                "attributes".into(),
                json!({ "id": id, "group": self.group }),
            );
            // iOS 18+: the started activity gets its own push token for updates.
            aps.insert("input-push-token".into(), 1.into());
        }
        if let Some(alert) = &message.alert {
            aps.insert("alert".into(), serde_json::to_value(alert)?);
        }
        if let Some(t) = message.stale_at {
            aps.insert("stale-date".into(), (t / 1000).into());
        }
        if let (Event::End, Some(t)) = (message.event, message.dismiss_at) {
            aps.insert("dismissal-date".into(), (t / 1000).into());
        }
        if let Some(score) = message.relevance_score {
            aps.insert("relevance-score".into(), score.into());
        }
        let body = serde_json::to_vec(&json!({ "aps": aps }))?;
        if body.len() > MAX_PAYLOAD_BYTES {
            return Err(Error::TooLarge(body.len()));
        }
        Ok(body)
    }

    pub(crate) async fn send(
        &self,
        http: &reqwest::Client,
        clock: &Clock,
        message: &Message,
        id: &str,
        state: &str,
        token: &str,
    ) -> Result<(), Error> {
        check_token(token)?;
        let body = self.payload(message, id, state)?;
        self.post(http, clock, token, "liveactivity", body).await
    }

    /// WidgetKit push: `widgets` reloads the widget timelines (iOS 26+), `controls` the
    /// controls registered with a push handler (iOS 18+ / macOS 26+). Budgeted by the system.
    pub(crate) async fn reload(
        &self,
        http: &reqwest::Client,
        clock: &Clock,
        token: &str,
        push_type: &str,
    ) -> Result<(), Error> {
        check_token(token)?;
        let body = serde_json::to_vec(&json!({ "aps": { "content-changed": true } }))?;
        self.post(http, clock, token, push_type, body).await
    }

    /// `push_type` is both the `apns-push-type` and the topic suffix.
    async fn post(
        &self,
        http: &reqwest::Client,
        clock: &Clock,
        token: &str,
        push_type: &str,
        body: Vec<u8>,
    ) -> Result<(), Error> {
        let jwt = self.provider_token(clock())?;
        let res = http
            .post(format!("{}/3/device/{token}", self.endpoint))
            .header("authorization", format!("bearer {jwt}"))
            .header("apns-push-type", push_type)
            .header(
                "apns-topic",
                format!("{}.push-type.{push_type}", self.bundle_id),
            )
            .header("apns-priority", "10")
            .header("content-type", "application/json")
            .body(body)
            .send()
            .await?;
        let status = res.status().as_u16();
        if (200..300).contains(&status) {
            return Ok(());
        }
        let text = res.text().await.unwrap_or_default();
        let reason = serde_json::from_str::<Value>(&text)
            .ok()
            .and_then(|v| v["reason"].as_str().map(str::to_owned))
            .unwrap_or(text);
        if reason == "ExpiredProviderToken" {
            self.forget_token();
        }
        Err(Error::Apns { status, reason })
    }
}

/// The token goes into the URL path: hex only.
fn check_token(token: &str) -> Result<(), Error> {
    if token.is_empty() || !token.bytes().all(|b| b.is_ascii_hexdigit()) {
        return Err(Error::Invalid("APNs token must be hex".into()));
    }
    Ok(())
}
