//! Fakes and helpers: one in-process server plays APNs, FCM and the OAuth token endpoint;
//! a hand-moved clock drives token lifetimes.

use std::path::PathBuf;
use std::sync::atomic::{AtomicU32, AtomicU64, Ordering};
use std::sync::{Arc, Mutex};

use jsonwebtoken::{Algorithm, DecodingKey, Validation};
use serde_json::{json, Value};
use tauri_plugin_widgets_push::{Apns, Error, Fcm, Sender};
use wiremock::matchers::any;
use wiremock::{Mock, MockServer, Request, Respond, ResponseTemplate};

pub const T0: u64 = 1_764_000_000;
pub const TEAM: &str = "TEAM123456";
pub const KID: &str = "KEY1234567";
pub const BUNDLE: &str = "com.example.app";
pub const GROUP: &str = "group.com.example.app";
pub const PROJECT: &str = "demo-project";
pub const SA_EMAIL: &str = "push@demo-project.iam.gserviceaccount.com";
pub const SA_KID: &str = "sa-key-1";
pub const SCOPE: &str = "https://www.googleapis.com/auth/firebase.messaging";
pub const FCM_SEND: &str = "/v1/projects/demo-project/messages:send";
pub const TOKEN_PATH: &str = "/token";

pub fn read(rel: &str) -> String {
    std::fs::read_to_string(PathBuf::from(env!("CARGO_MANIFEST_DIR")).join(rel)).unwrap()
}

/// A shared fixture of `tests/activity-push/`.
pub fn fixture(name: &str) -> Value {
    serde_json::from_str(&read(&format!("../tests/activity-push/{name}"))).unwrap()
}

/// Unix seconds, moved by hand.
#[derive(Clone)]
pub struct TestClock(Arc<AtomicU64>);

impl TestClock {
    pub fn new() -> Self {
        Self(Arc::new(AtomicU64::new(T0)))
    }
    pub fn now(&self) -> u64 {
        self.0.load(Ordering::SeqCst)
    }
    pub fn advance(&self, secs: u64) {
        self.0.fetch_add(secs, Ordering::SeqCst);
    }
}

/// What the OAuth endpoint answers: a token valid for `expires_in` seconds, or 401.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum OAuthReply {
    Ok { expires_in: u64 },
    Refused,
}

struct Replies {
    /// Status of the APNs and FCM message endpoints.
    push: Mutex<u16>,
    oauth: Mutex<OAuthReply>,
    /// Token requests seen; the n-th token issued is `tok-n`.
    tokens: AtomicU32,
}

/// The APNs reason (or body) the fake sends with a status.
pub fn reason(status: u16) -> &'static str {
    match status {
        400 => "BadDeviceToken",
        401 => "InvalidProviderToken",
        403 => "ExpiredProviderToken",
        410 => "Unregistered",
        _ => "internal error",
    }
}

struct Responder(Arc<Replies>);

impl Respond for Responder {
    fn respond(&self, r: &Request) -> ResponseTemplate {
        if r.url.path() == TOKEN_PATH {
            let n = self.0.tokens.fetch_add(1, Ordering::SeqCst) + 1;
            return match *self.0.oauth.lock().unwrap() {
                OAuthReply::Ok { expires_in } => ResponseTemplate::new(200).set_body_json(json!({
                    "access_token": format!("tok-{n}"), "expires_in": expires_in,
                    "token_type": "Bearer"
                })),
                OAuthReply::Refused => ResponseTemplate::new(401).set_body_string("invalid_grant"),
            };
        }
        let status = *self.0.push.lock().unwrap();
        match status {
            200 => ResponseTemplate::new(200)
                .set_body_json(json!({ "name": "projects/demo-project/messages/1" })),
            500 => ResponseTemplate::new(500).set_body_string(reason(500)),
            s => ResponseTemplate::new(s).set_body_json(json!({ "reason": reason(s) })),
        }
    }
}

/// APNs + FCM + OAuth on one wiremock server; replies are set per step and stay until changed.
pub struct FakeServer {
    server: MockServer,
    replies: Arc<Replies>,
}

impl FakeServer {
    pub async fn start() -> Self {
        let server = MockServer::start().await;
        let replies = Arc::new(Replies {
            push: Mutex::new(200),
            oauth: Mutex::new(OAuthReply::Ok { expires_in: 3600 }),
            tokens: AtomicU32::new(0),
        });
        Mock::given(any())
            .respond_with(Responder(replies.clone()))
            .mount(&server)
            .await;
        Self { server, replies }
    }
    pub fn uri(&self) -> String {
        self.server.uri()
    }
    pub fn push_replies(&self, status: u16) {
        *self.replies.push.lock().unwrap() = status;
    }
    pub fn oauth_replies(&self, reply: OAuthReply) {
        *self.replies.oauth.lock().unwrap() = reply;
    }
    pub async fn requests(&self) -> Vec<Request> {
        self.server.received_requests().await.unwrap()
    }

    pub fn apns(&self) -> Apns {
        Apns::new(TEAM, KID, &read("tests/keys/apns-test.p8"), BUNDLE, GROUP)
            .unwrap()
            .endpoint(&self.uri())
    }
    pub fn service_account(&self) -> String {
        json!({
            "type": "service_account",
            "project_id": PROJECT,
            "private_key_id": SA_KID,
            "private_key": read("tests/keys/fcm-test.pem"),
            "client_email": SA_EMAIL,
            "token_uri": self.token_url(),
        })
        .to_string()
    }
    pub fn token_url(&self) -> String {
        format!("{}{TOKEN_PATH}", self.uri())
    }
    pub fn fcm(&self) -> Fcm {
        Fcm::from_service_account_json(&self.service_account())
            .unwrap()
            .endpoint(&self.uri())
            .group(GROUP)
    }
    /// A sender with the chosen providers, on `clock`.
    pub fn sender(&self, clock: &TestClock, apns: bool, fcm: bool) -> Sender {
        let mut b = Sender::builder();
        if apns {
            b = b.apns(self.apns());
        }
        if fcm {
            b = b.fcm(self.fcm());
        }
        let c = clock.clone();
        b.clock(move || c.now()).build()
    }
}

/// An error compared by variant (and the server's status / APNs reason), not by text.
#[derive(Clone, Debug, PartialEq)]
pub enum Kind {
    Ok,
    Invalid,
    TooLarge,
    TargetMismatch,
    NotConfigured(&'static str),
    Credentials,
    Apns(u16, String),
    Fcm(u16),
    OAuth(u16),
    Other(String),
}

pub fn kind<T>(r: &Result<T, Error>) -> Kind {
    match r {
        Ok(_) => Kind::Ok,
        Err(Error::Invalid(_)) => Kind::Invalid,
        Err(Error::TooLarge(_)) => Kind::TooLarge,
        Err(Error::TargetMismatch(..)) => Kind::TargetMismatch,
        Err(Error::NotConfigured(p)) => Kind::NotConfigured(p),
        Err(Error::Credentials(_)) => Kind::Credentials,
        Err(Error::Apns { status, reason }) => Kind::Apns(*status, reason.clone()),
        Err(Error::Fcm { status, .. }) => Kind::Fcm(*status),
        Err(Error::OAuth { status, .. }) => Kind::OAuth(*status),
        Err(e) => Kind::Other(e.to_string()),
    }
}

pub fn header<'a>(r: &'a Request, name: &str) -> &'a str {
    r.headers
        .get(name)
        .unwrap_or_else(|| panic!("no {name} header"))
        .to_str()
        .unwrap()
}

pub fn body(r: &Request) -> Value {
    serde_json::from_slice(&r.body).unwrap()
}

/// `v` with the content state at `pointer` inflated by the reader rule and parsed, so key
/// order inside it does not matter.
pub fn normalized(mut v: Value, pointer: &str) -> Value {
    let s = v.pointer(pointer).unwrap().as_str().unwrap().to_owned();
    let plain = inflate_state(&s).expect("the content state decodes");
    *v.pointer_mut(pointer).unwrap() = serde_json::from_str(&plain).unwrap();
    v
}

/// Write a shared fixture (`UPDATE_SNAPSHOTS=1`).
pub fn write_fixture(name: &str, v: &Value) {
    let path =
        PathBuf::from(env!("CARGO_MANIFEST_DIR")).join(format!("../tests/activity-push/{name}"));
    std::fs::write(path, serde_json::to_string_pretty(v).unwrap() + "\n").unwrap();
}

/// The reader's rule (ADR 0015; plugin, Swift, Kotlin, C#): an envelope `{"n", "z"}`
/// inflated to exactly `n` ≤ 65536 bytes, `None` when broken; a value that is not an object
/// with exactly those keys is a legacy plain state, as is.
pub fn inflate_state(state: &str) -> Option<String> {
    use base64::Engine as _;
    let plain = || Some(state.to_owned());
    let Ok(Value::Object(map)) = serde_json::from_str::<Value>(state) else {
        return plain();
    };
    if map.len() != 2 || !map.contains_key("z") || !map.contains_key("n") {
        return plain();
    }
    let n = map["n"].as_u64()? as usize;
    if n > 65536 {
        return None;
    }
    let z = base64::engine::general_purpose::STANDARD
        .decode(map["z"].as_str()?)
        .ok()?;
    let out = miniz_oxide::inflate::decompress_to_vec_with_limit(&z, n).ok()?;
    (out.len() == n).then(|| String::from_utf8(out).ok())?
}

pub const APNS_CONTENT: &str = "/aps/content-state/json";
pub const FCM_CONTENT: &str = "/message/data/content";

/// Claims of the APNs provider token; checks the ES256 signature and `kid`.
pub fn apns_claims(r: &Request) -> Value {
    let jwt = header(r, "authorization").strip_prefix("bearer ").unwrap();
    let key = DecodingKey::from_ec_pem(read("tests/keys/apns-test.pub.pem").as_bytes()).unwrap();
    let mut v = Validation::new(Algorithm::ES256);
    v.required_spec_claims.clear();
    v.validate_exp = false;
    let data = jsonwebtoken::decode::<Value>(jwt, &key, &v).unwrap();
    assert_eq!(data.header.kid.as_deref(), Some(KID));
    data.claims
}

/// The OAuth token request: checks the form and the RS256 assertion (signature, `kid`),
/// returns the assertion's claims.
pub fn oauth_claims(r: &Request) -> Value {
    assert_eq!(r.url.path(), TOKEN_PATH);
    assert_eq!(
        header(r, "content-type"),
        "application/x-www-form-urlencoded"
    );
    let form: Vec<(String, String)> = url::form_urlencoded::parse(&r.body).into_owned().collect();
    assert_eq!(form.len(), 2, "{form:?}");
    assert_eq!(
        form[0],
        (
            "grant_type".into(),
            "urn:ietf:params:oauth:grant-type:jwt-bearer".into()
        )
    );
    assert_eq!(form[1].0, "assertion");
    let key = DecodingKey::from_rsa_pem(read("tests/keys/fcm-test.pub.pem").as_bytes()).unwrap();
    let mut v = Validation::new(Algorithm::RS256);
    v.validate_exp = false;
    v.validate_aud = false;
    let jwt = jsonwebtoken::decode::<Value>(&form[1].1, &key, &v).unwrap();
    assert_eq!(jwt.header.kid.as_deref(), Some(SA_KID));
    jwt.claims
}

/// What the OAuth assertion signed at `iat` must claim.
pub fn oauth_expected(server: &FakeServer, iat: u64) -> Value {
    json!({ "iss": SA_EMAIL, "scope": SCOPE, "aud": server.token_url(),
        "iat": iat, "exp": iat + 3600 })
}

/// Common headers of every APNs push of `push_type`.
pub fn assert_apns_headers(r: &Request, push_type: &str) {
    assert_eq!(header(r, "apns-push-type"), push_type);
    assert_eq!(
        header(r, "apns-topic"),
        format!("{BUNDLE}.push-type.{push_type}")
    );
    assert_eq!(header(r, "apns-priority"), "10");
    assert_eq!(header(r, "content-type"), "application/json");
}
