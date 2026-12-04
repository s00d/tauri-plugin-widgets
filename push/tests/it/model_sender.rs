//! Sender model: random sequences of sends (valid and not), widget and control reloads, clock moves,
//! server and OAuth replies and provider swaps, checked after every step against a small
//! reference model of the rules: the error kind, which requests reach the server (a refusal
//! sends none), their paths, headers and bodies, the APNs provider token's `iat` (reused for
//! 50 minutes, re-signed after or after `ExpiredProviderToken`) and the FCM access token
//! (reused until 60 s before it expires, dropped on a 401), and the content state: plain up
//! to 1536 bytes, else `{"z", "n"}` (ADR 0008 §7), checked against 64 KiB and 4 KiB.

use base64::Engine as _;
use proptest::prelude::*;
use proptest::test_runner::{Config, TestRunner};
use serde_json::{json, Value};
use tauri_plugin_widgets_push::{Alert, Event, Message, Sender, Target};
use wiremock::Request;

use crate::common::*;

/// `src/apns.rs`: a provider token is re-signed once it is this old.
const JWT_REFRESH_SECS: u64 = 50 * 60;
/// `src/fcm.rs`: an access token is renewed this long before it expires.
const EXPIRY_MARGIN_SECS: u64 = 60;
const MAX_PAYLOAD_BYTES: usize = 4096;
/// ADR 0008 §7: content JSON over this travels compact.
const COMPACT_THRESHOLD: usize = 1536;
const MAX_INFLATED_BYTES: usize = 65536;

/// The content state of a content JSON: itself up to the threshold, else `z` (base64 of
/// raw deflate, level 9 as the crate uses) and `n`; `z` must read back by the reader rule.
fn model_state(json: &str) -> String {
    if json.len() <= COMPACT_THRESHOLD {
        return json.to_owned();
    }
    let z = base64::engine::general_purpose::STANDARD
        .encode(miniz_oxide::deflate::compress_to_vec(json.as_bytes(), 9));
    let state = json!({ "z": z, "n": json.len() }).to_string();
    assert_eq!(inflate_state(&state).as_deref(), Some(json));
    state
}

/// `len` bytes no compressor shrinks much (letters and digits from an LCG).
fn noise(len: usize, seed: u64) -> String {
    const ABC: &[u8] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789";
    let mut x = seed
        .wrapping_mul(6364136223846793005)
        .wrapping_add(1442695040888963407);
    (0..len)
        .map(|_| {
            x = x
                .wrapping_mul(6364136223846793005)
                .wrapping_add(1442695040888963407);
            ABC[(x >> 33) as usize % ABC.len()] as char
        })
        .collect()
}

#[derive(Clone, Copy, Debug)]
enum To {
    PushToStart,
    Activity,
    Fcm,
    /// A token the provider can't take: not hex for APNs (activity token), blank for FCM.
    Wrong {
        fcm: bool,
    },
}

#[derive(Clone, Copy, Debug)]
enum Size {
    Small,
    /// Quote-heavy content over the threshold: escaped it would be over 4 KiB, compact it fits.
    Quoted,
    /// Compressible content over the threshold and under 4 KiB: sent as `z` + `n`.
    OverThresholdUnder4K,
    /// Incompressible title of this many bytes: around the threshold, the 4 KiB state and
    /// the 4 KiB APNs body.
    Noise(usize),
    /// Content over 64 KiB: refused before encoding.
    OverCap,
}

#[derive(Clone, Copy, Debug)]
enum Content {
    Valid,
    NotObject,
    NoId,
    BlankId,
}

#[derive(Clone, Copy, Debug, PartialEq)]
enum Provider {
    Apns,
    Fcm,
}

#[derive(Clone, Debug)]
enum Action {
    Send {
        event: Event,
        to: To,
        alert: bool,
        size: Size,
        content: Content,
    },
    /// WidgetKit reload of the widgets, or of the controls (`reload_controls`).
    Reload {
        hex: bool,
        controls: bool,
    },
    Advance(u64),
    ServerReplies(u16),
    OAuthReplies(OAuthReply),
    /// Rebuild the sender with every provider but this one (token caches start empty).
    Unconfigured(Provider),
}

fn action() -> impl Strategy<Value = Action> {
    // Weighted so that most sends pass every check and reach the server.
    let event = prop_oneof![
        1 => Just(Event::Start),
        2 => Just(Event::Update),
        1 => Just(Event::End)
    ];
    let to = prop_oneof![
        2 => Just(To::PushToStart),
        4 => Just(To::Activity),
        3 => Just(To::Fcm),
        1 => any::<bool>().prop_map(|fcm| To::Wrong { fcm }),
    ];
    let alert = prop::bool::weighted(0.75);
    let size = prop_oneof![
        10 => Just(Size::Small),
        1 => Just(Size::Quoted),
        1 => Just(Size::OverThresholdUnder4K),
        3 => prop::sample::select(&[1400usize, 1600, 3000, 3600, 3750, 3900, 3990, 4000, 4100, 6000][..])
            .prop_map(Size::Noise),
        1 => Just(Size::OverCap)
    ];
    let content = prop_oneof![
        12 => Just(Content::Valid),
        1 => Just(Content::NotObject),
        1 => Just(Content::NoId),
        1 => Just(Content::BlankId)
    ];
    let send = (event, to, alert, size, content).prop_map(|(event, to, alert, size, content)| {
        Action::Send {
            event,
            to,
            alert,
            size,
            content,
        }
    });
    let oauth = prop_oneof![
        4 => prop::sample::select(&[30u64, 60, 120, 3600][..])
            .prop_map(|expires_in| OAuthReply::Ok { expires_in }),
        1 => Just(OAuthReply::Refused),
    ];
    prop_oneof![
        8 => send,
        2 => (any::<bool>(), any::<bool>()).prop_map(|(hex, controls)| Action::Reload { hex, controls }),
        3 => prop::sample::select(&[0u64, 59, 20 * 60, 50 * 60, 3600][..]).prop_map(Action::Advance),
        2 => prop::sample::select(&[200u16, 200, 400, 401, 403, 410, 500][..])
            .prop_map(Action::ServerReplies),
        1 => oauth.prop_map(Action::OAuthReplies),
        1 => prop_oneof![Just(Provider::Apns), Just(Provider::Fcm)].prop_map(Action::Unconfigured),
    ]
}

/// A request the model expects the server to see.
#[derive(Debug)]
enum Req {
    Apns {
        token: String,
        push_type: &'static str,
        iat: u64,
        body: Value,
    },
    OAuth {
        iat: u64,
    },
    Fcm {
        bearer: String,
        body: Value,
    },
}

/// The rules, without HTTP or crypto.
struct Model {
    now: u64,
    apns: bool,
    fcm: bool,
    /// `iat` of the cached APNs provider token.
    jwt: Option<u64>,
    /// Cached FCM access token: `(n of tok-n, expires_at)`.
    access: Option<(u32, u64)>,
    /// Token requests the server has seen.
    oauth_calls: u32,
    push_reply: u16,
    oauth_reply: OAuthReply,
}

impl Model {
    fn new() -> Self {
        Self {
            now: T0,
            apns: true,
            fcm: true,
            jwt: None,
            access: None,
            oauth_calls: 0,
            push_reply: 200,
            oauth_reply: OAuthReply::Ok { expires_in: 3600 },
        }
    }

    fn provider_token(&mut self) -> u64 {
        match self.jwt {
            Some(iat) if self.now - iat < JWT_REFRESH_SECS => iat,
            _ => *self.jwt.insert(self.now),
        }
    }

    /// One APNs post: the request it makes and the result.
    fn apns_post(&mut self, token: &str, push_type: &'static str, body: Value) -> (Kind, Vec<Req>) {
        let iat = self.provider_token();
        let req = Req::Apns {
            token: token.into(),
            push_type,
            iat,
            body,
        };
        let kind = match self.push_reply {
            200 => Kind::Ok,
            s => {
                if s == 403 {
                    self.jwt = None; // ExpiredProviderToken
                }
                Kind::Apns(s, reason(s).into())
            }
        };
        (kind, vec![req])
    }

    fn fcm_post(&mut self, body: Value) -> (Kind, Vec<Req>) {
        let mut reqs = Vec::new();
        let tok = match self.access {
            Some((n, exp)) if self.now + EXPIRY_MARGIN_SECS < exp => n,
            _ => {
                self.oauth_calls += 1;
                reqs.push(Req::OAuth { iat: self.now });
                match self.oauth_reply {
                    OAuthReply::Refused => return (Kind::OAuth(401), reqs),
                    OAuthReply::Ok { expires_in } => {
                        self.access = Some((self.oauth_calls, self.now + expires_in));
                        self.oauth_calls
                    }
                }
            }
        };
        reqs.push(Req::Fcm {
            bearer: format!("Bearer tok-{tok}"),
            body,
        });
        let kind = match self.push_reply {
            200 => Kind::Ok,
            s => {
                if s == 401 {
                    self.access = None;
                }
                Kind::Fcm(s)
            }
        };
        (kind, reqs)
    }

    /// The result and the requests of `send(message, target)`.
    fn send(&mut self, m: &Message, target: &Target) -> (Kind, Vec<Req>) {
        // Content shape and budget, whatever the target.
        let Value::Object(mut map) = m.content.clone() else {
            return (Kind::Invalid, vec![]);
        };
        let id = match map.get("id") {
            Some(Value::String(id)) if !id.trim().is_empty() => id.clone(),
            _ => return (Kind::Invalid, vec![]),
        };
        map.entry("timestamp").or_insert(m.timestamp.into());
        let json = Value::Object(map).to_string();
        if json.len() > MAX_INFLATED_BYTES {
            return (Kind::TooLarge, vec![]);
        }
        let content = model_state(&json);
        if content.len() > MAX_PAYLOAD_BYTES {
            return (Kind::TooLarge, vec![]);
        }
        match target {
            Target::ApnsPushToStart { token } | Target::ApnsActivity { token } => {
                let to_start = matches!(target, Target::ApnsPushToStart { .. });
                if to_start != (m.event == Event::Start) {
                    return (Kind::TargetMismatch, vec![]);
                }
                if !self.apns {
                    return (Kind::NotConfigured("APNs"), vec![]);
                }
                if token.is_empty() || !token.bytes().all(|b| b.is_ascii_hexdigit()) {
                    return (Kind::Invalid, vec![]);
                }
                let Some(body) = apns_body(m, &id, &content) else {
                    return (Kind::Invalid, vec![]);
                };
                if serde_json::to_vec(&body).unwrap().len() > MAX_PAYLOAD_BYTES {
                    return (Kind::TooLarge, vec![]);
                }
                self.apns_post(token, "liveactivity", body)
            }
            Target::Fcm { token } => {
                if !self.fcm {
                    return (Kind::NotConfigured("FCM"), vec![]);
                }
                if token.trim().is_empty() {
                    return (Kind::Invalid, vec![]);
                }
                let body = json!({ "message": {
                    "token": token,
                    "data": { "tauriWidgets": "activity", "event": event_str(m.event),
                        "content": content.to_string(), "group": GROUP },
                    "android": { "priority": "high" },
                } });
                self.fcm_post(body)
            }
        }
    }

    fn reload(&mut self, token: &str, push_type: &'static str) -> (Kind, Vec<Req>) {
        if !self.apns {
            return (Kind::NotConfigured("APNs"), vec![]);
        }
        if token.is_empty() || !token.bytes().all(|b| b.is_ascii_hexdigit()) {
            return (Kind::Invalid, vec![]);
        }
        self.apns_post(
            token,
            push_type,
            json!({ "aps": { "content-changed": true } }),
        )
    }
}

fn event_str(e: Event) -> &'static str {
    match e {
        Event::Start => "start",
        Event::Update => "update",
        Event::End => "end",
    }
}

/// The Live Activity `aps` payload (the content state as a string); `None` for a start without
/// an alert.
fn apns_body(m: &Message, id: &str, content: &str) -> Option<Value> {
    let start = m.event == Event::Start;
    if start && m.alert.is_none() {
        return None;
    }
    let mut aps = json!({
        "timestamp": m.timestamp / 1000,
        "event": event_str(m.event),
        "content-state": { "json": content },
    });
    if start {
        aps["attributes-type"] = "TauriActivityAttributes".into();
        aps["attributes"] = json!({ "id": id, "group": GROUP });
        aps["input-push-token"] = 1.into();
    }
    if let Some(a) = &m.alert {
        aps["alert"] = json!({ "title": a.title, "body": a.body });
    }
    if let Some(t) = m.stale_at {
        aps["stale-date"] = (t / 1000).into();
    }
    if let (Event::End, Some(t)) = (m.event, m.dismiss_at) {
        aps["dismissal-date"] = (t / 1000).into();
    }
    Some(json!({ "aps": aps }))
}

/// Parse the content string of an expected or received body.
fn norm(body: &Value) -> Value {
    if body.pointer(APNS_CONTENT).is_some() {
        normalized(body.clone(), APNS_CONTENT)
    } else if body.pointer(FCM_CONTENT).is_some() {
        normalized(body.clone(), FCM_CONTENT)
    } else {
        body.clone()
    }
}

fn message(n: usize, now: u64, event: Event, alert: bool, size: Size, c: Content) -> Message {
    let title = match size {
        Size::Small => "Order".to_string(),
        Size::Quoted => "\"".repeat(1500),
        Size::OverThresholdUnder4K => "x".repeat(3 * MAX_PAYLOAD_BYTES),
        Size::Noise(len) => noise(len, n as u64),
        Size::OverCap => "x".repeat(MAX_INFLATED_BYTES),
    };
    let content = match c {
        Content::Valid => json!({ "id": format!("order.{n}"), "title": title }),
        Content::NotObject => json!([title]),
        Content::NoId => json!({ "title": title }),
        Content::BlankId => json!({ "id": " ", "title": title }),
    };
    let ts = now * 1000 + 7;
    Message {
        event,
        content,
        alert: alert.then(|| Alert::new("Order", format!("step {n}"))),
        stale_at: Some(ts + 3_600_000),
        dismiss_at: Some(ts + 60_000),
        timestamp: ts,
        relevance_score: None,
    }
}

fn target(n: usize, to: To) -> Target {
    match to {
        To::PushToStart => Target::ApnsPushToStart {
            token: format!("aa{n:04x}"),
        },
        To::Activity => Target::ApnsActivity {
            token: format!("bb{n:04x}"),
        },
        To::Fcm => Target::Fcm {
            token: format!("fcm-{n}"),
        },
        To::Wrong { fcm: false } => Target::ApnsActivity {
            token: "../x".into(),
        },
        To::Wrong { fcm: true } => Target::Fcm { token: " ".into() },
    }
}

struct Case {
    server: FakeServer,
    clock: TestClock,
    sender: Sender,
    model: Model,
    seen: usize,
}

impl Case {
    async fn new() -> Self {
        let server = FakeServer::start().await;
        let clock = TestClock::new();
        let sender = server.sender(&clock, true, true);
        Self {
            server,
            clock,
            sender,
            model: Model::new(),
            seen: 0,
        }
    }

    async fn step(&mut self, n: usize, a: &Action) {
        let (got, want) = match *a {
            Action::Send {
                event,
                to,
                alert,
                size,
                content,
            } => {
                let m = message(n, self.model.now, event, alert, size, content);
                let t = target(n, to);
                let want = self.model.send(&m, &t);
                (kind(&self.sender.send(&m, &t).await), want)
            }
            Action::Reload { hex, controls } => {
                let token = if hex {
                    format!("cc{n:04x}")
                } else {
                    "../x".into()
                };
                if controls {
                    let want = self.model.reload(&token, "controls");
                    (kind(&self.sender.reload_controls(&token).await), want)
                } else {
                    let want = self.model.reload(&token, "widgets");
                    (kind(&self.sender.reload_widgets(&token).await), want)
                }
            }
            Action::Advance(secs) => {
                self.clock.advance(secs);
                self.model.now += secs;
                return;
            }
            Action::ServerReplies(status) => {
                self.server.push_replies(status);
                self.model.push_reply = status;
                return;
            }
            Action::OAuthReplies(reply) => {
                self.server.oauth_replies(reply);
                self.model.oauth_reply = reply;
                return;
            }
            Action::Unconfigured(p) => {
                let (apns, fcm) = (p != Provider::Apns, p != Provider::Fcm);
                if (apns, fcm) == (self.model.apns, self.model.fcm) {
                    return; // already so: nothing to observe
                }
                self.sender = self.server.sender(&self.clock, apns, fcm);
                (self.model.apns, self.model.fcm) = (apns, fcm);
                (self.model.jwt, self.model.access) = (None, None);
                return;
            }
        };
        let (want_kind, want_reqs) = want;
        assert_eq!(got, want_kind, "step {n}: {a:?}");
        let reqs = self.server.requests().await;
        let new = &reqs[self.seen..];
        assert_eq!(
            new.len(),
            want_reqs.len(),
            "step {n}: {a:?}: requests {:?}",
            new.iter().map(|r| r.url.path()).collect::<Vec<_>>()
        );
        for (r, w) in new.iter().zip(&want_reqs) {
            self.check_request(n, r, w);
        }
        self.seen = reqs.len();
    }

    fn check_request(&self, n: usize, r: &Request, want: &Req) {
        assert_eq!(r.method.as_str(), "POST");
        match want {
            Req::Apns {
                token,
                push_type,
                iat,
                body: b,
            } => {
                assert_eq!(r.url.path(), format!("/3/device/{token}"), "step {n}");
                assert_apns_headers(r, push_type);
                assert_eq!(
                    apns_claims(r),
                    json!({ "iss": TEAM, "iat": iat }),
                    "step {n}"
                );
                assert_eq!(norm(&body(r)), norm(b), "step {n}");
            }
            Req::OAuth { iat } => {
                assert_eq!(
                    oauth_claims(r),
                    oauth_expected(&self.server, *iat),
                    "step {n}"
                );
            }
            Req::Fcm { bearer, body: b } => {
                assert_eq!(r.url.path(), FCM_SEND, "step {n}");
                assert_eq!(header(r, "authorization"), bearer, "step {n}");
                assert_eq!(header(r, "content-type"), "application/json");
                assert_eq!(norm(&body(r)), norm(b), "step {n}");
            }
        }
    }

    /// Every request the server saw was predicted; the clocks agree.
    async fn check(&self, n: usize) {
        assert_eq!(self.server.requests().await.len(), self.seen, "step {n}");
        assert_eq!(self.clock.now(), self.model.now, "step {n}");
    }
}

#[test]
fn sender_matches_model() {
    let mut runner = TestRunner::new(Config {
        cases: 256,
        failure_persistence: None,
        ..Config::default()
    });
    runner
        .run(&proptest::collection::vec(action(), 1..40), |actions| {
            let rt = tokio::runtime::Builder::new_current_thread()
                .enable_all()
                .build()
                .unwrap();
            rt.block_on(async {
                let mut case = Case::new().await;
                for (n, a) in actions.iter().enumerate() {
                    case.step(n, a).await;
                    case.check(n).await;
                }
            });
            Ok(())
        })
        .unwrap_or_else(|e| panic!("{e}"));
}
