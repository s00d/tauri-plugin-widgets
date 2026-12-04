//! FCM HTTP v1 data messages, authorized with a service account (OAuth2 JWT bearer grant).

use jsonwebtoken::{Algorithm, EncodingKey, Header};
use serde::Deserialize;
use serde_json::{json, Map, Value};
use tokio::sync::Mutex;

use crate::{Clock, Error, Message};

pub const ENDPOINT: &str = "https://fcm.googleapis.com";
pub const TOKEN_URL: &str = "https://oauth2.googleapis.com/token";
const SCOPE: &str = "https://www.googleapis.com/auth/firebase.messaging";
/// Renew the access token this long before it expires.
const EXPIRY_MARGIN_SECS: u64 = 60;

#[derive(Deserialize)]
struct ServiceAccount {
    project_id: String,
    private_key_id: String,
    private_key: String,
    client_email: String,
    #[serde(default)]
    token_uri: Option<String>,
}

#[derive(Deserialize)]
struct TokenResponse {
    access_token: String,
    expires_in: u64,
}

/// FCM credentials (a Firebase service account) and endpoints. The OAuth access token is
/// fetched on first send and cached until shortly before it expires.
pub struct Fcm {
    project_id: String,
    key_id: String,
    key: EncodingKey,
    client_email: String,
    token_url: String,
    endpoint: String,
    group: Option<String>,
    /// `(access_token, expires_at)`; the lock is held across a refresh so concurrent
    /// sends share one token request.
    token: Mutex<Option<(String, u64)>>,
}

impl Fcm {
    /// The service-account JSON downloaded from the Firebase console.
    pub fn from_service_account_json(json: &str) -> Result<Self, Error> {
        let sa: ServiceAccount = serde_json::from_str(json)
            .map_err(|e| Error::Credentials(format!("service account JSON: {e}")))?;
        let key = EncodingKey::from_rsa_pem(sa.private_key.as_bytes())
            .map_err(|e| Error::Credentials(format!("service account private_key: {e}")))?;
        Ok(Self {
            project_id: sa.project_id,
            key_id: sa.private_key_id,
            key,
            client_email: sa.client_email,
            token_url: sa.token_uri.unwrap_or_else(|| TOKEN_URL.into()),
            endpoint: ENDPOINT.into(),
            group: None,
            token: Mutex::new(None),
        })
    }

    /// Base URL of the FCM API (no trailing slash).
    pub fn endpoint(mut self, url: &str) -> Self {
        self.endpoint = url.trim_end_matches('/').into();
        self
    }

    /// OAuth token URL (default: the service account's `token_uri`).
    pub fn token_url(mut self, url: &str) -> Self {
        self.token_url = url.into();
        self
    }

    /// Plugin group sent with every message; without it the app uses the group it last
    /// used for an activity.
    pub fn group(mut self, group: &str) -> Self {
        self.group = Some(group.into());
        self
    }

    async fn access_token(&self, http: &reqwest::Client, now: u64) -> Result<String, Error> {
        let mut cached = self.token.lock().await;
        if let Some((token, expires_at)) = cached.as_ref() {
            if now + EXPIRY_MARGIN_SECS < *expires_at {
                return Ok(token.clone());
            }
        }
        let mut header = Header::new(Algorithm::RS256);
        header.kid = Some(self.key_id.clone());
        let claims = json!({
            "iss": self.client_email,
            "scope": SCOPE,
            "aud": self.token_url,
            "iat": now,
            "exp": now + 3600,
        });
        let assertion = jsonwebtoken::encode(&header, &claims, &self.key)
            .map_err(|e| Error::Credentials(format!("OAuth JWT: {e}")))?;
        let res = http
            .post(&self.token_url)
            .form(&[
                ("grant_type", "urn:ietf:params:oauth:grant-type:jwt-bearer"),
                ("assertion", assertion.as_str()),
            ])
            .send()
            .await?;
        let status = res.status().as_u16();
        let text = res.text().await?;
        if !(200..300).contains(&status) {
            return Err(Error::OAuth { status, body: text });
        }
        let t: TokenResponse = serde_json::from_str(&text)?;
        *cached = Some((t.access_token.clone(), now + t.expires_in));
        Ok(t.access_token)
    }

    /// `message` body: a data-only message the app hands to `TauriWidgetsPush.handle`.
    pub(crate) fn body(
        &self,
        message: &Message,
        content: &Value,
        token: &str,
    ) -> Result<Value, Error> {
        let mut data = Map::new();
        data.insert("tauriWidgets".into(), "activity".into());
        data.insert("event".into(), message.event.as_str().into());
        data.insert("content".into(), serde_json::to_string(content)?.into());
        if let Some(g) = &self.group {
            data.insert("group".into(), g.as_str().into());
        }
        Ok(json!({
            "message": {
                "token": token,
                "data": data,
                // Data messages wake the app in Doze only at high priority.
                "android": { "priority": "high" },
            }
        }))
    }

    pub(crate) async fn send(
        &self,
        http: &reqwest::Client,
        clock: &Clock,
        message: &Message,
        content: &Value,
        token: &str,
    ) -> Result<(), Error> {
        if token.trim().is_empty() {
            return Err(Error::Invalid("FCM token must not be empty".into()));
        }
        let body = self.body(message, content, token)?;
        let access = self.access_token(http, clock()).await?;
        let res = http
            .post(format!(
                "{}/v1/projects/{}/messages:send",
                self.endpoint, self.project_id
            ))
            .bearer_auth(access)
            .json(&body)
            .send()
            .await?;
        let status = res.status().as_u16();
        if (200..300).contains(&status) {
            return Ok(());
        }
        if status == 401 {
            *self.token.lock().await = None;
        }
        Err(Error::Fcm {
            status,
            body: res.text().await.unwrap_or_default(),
        })
    }
}
