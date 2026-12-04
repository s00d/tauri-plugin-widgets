//! The sender against an in-process fake APNs / FCM / OAuth server: exact requests, token
//! caching driven by an injected clock, and every rejection before any request.

use std::path::PathBuf;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::Arc;

use jsonwebtoken::{Algorithm, DecodingKey, Validation};
use serde_json::{json, Value};
use tauri_plugin_widgets_push::{Alert, Apns, Error, Event, Fcm, Message, Sender, Target};
use wiremock::matchers::{method, path};
use wiremock::{Mock, MockServer, Request, ResponseTemplate};

const T0: u64 = 1_764_000_000;
const TEAM: &str = "TEAM123456";
const KID: &str = "KEY1234567";

fn root() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
}

fn read(rel: &str) -> String {
    std::fs::read_to_string(root().join(rel)).unwrap()
}

fn fixture(name: &str) -> Value {
    serde_json::from_str(&read(&format!("../tests/activity-push/{name}"))).unwrap()
}

/// A clock the test moves by hand.
#[derive(Clone)]
struct TestClock(Arc<AtomicU64>);

impl TestClock {
    fn new() -> Self {
        Self(Arc::new(AtomicU64::new(T0)))
    }
    fn advance(&self, secs: u64) {
        self.0.fetch_add(secs, Ordering::SeqCst);
    }
}

fn apns(server: &MockServer) -> Apns {
    let m = fixture("message.json");
    Apns::new(
        TEAM,
        KID,
        &read("tests/keys/apns-test.p8"),
        m["bundleId"].as_str().unwrap(),
        m["group"].as_str().unwrap(),
    )
    .unwrap()
    .endpoint(&server.uri())
}

fn service_account(server: &MockServer) -> String {
    json!({
        "type": "service_account",
        "project_id": "demo-project",
        "private_key_id": "sa-key-1",
        "private_key": read("tests/keys/fcm-test.pem"),
        "client_email": "push@demo-project.iam.gserviceaccount.com",
        "token_uri": format!("{}/token", server.uri()),
    })
    .to_string()
}

fn fcm(server: &MockServer) -> Fcm {
    Fcm::from_service_account_json(&service_account(server))
        .unwrap()
        .endpoint(&server.uri())
        .group("group.com.example.app")
}

fn sender(server: &MockServer, clock: &TestClock) -> Sender {
    let c = clock.0.clone();
    Sender::builder()
        .apns(apns(server))
        .fcm(fcm(server))
        .clock(move || c.load(Ordering::SeqCst))
        .build()
}

/// The fixture message: content.json with message.json's fields.
fn fixture_message() -> Message {
    let m = fixture("message.json");
    Message {
        event: Event::Start,
        content: fixture("content.json"),
        alert: Some(Alert::new(
            m["alert"]["title"].as_str().unwrap(),
            m["alert"]["body"].as_str().unwrap(),
        )),
        stale_at: m["staleAt"].as_u64(),
        dismiss_at: None,
        timestamp: m["timestamp"].as_u64().unwrap(),
        relevance_score: m["relevanceScore"].as_f64(),
    }
}

fn header<'a>(r: &'a Request, name: &str) -> &'a str {
    r.headers.get(name).unwrap().to_str().unwrap()
}

/// Body JSON with the embedded content string parsed, so key order does not matter.
fn normalized(mut v: Value, pointer: &str) -> Value {
    let s = v.pointer(pointer).unwrap().as_str().unwrap().to_owned();
    *v.pointer_mut(pointer).unwrap() = serde_json::from_str(&s).unwrap();
    v
}

fn body(r: &Request) -> Value {
    serde_json::from_slice(&r.body).unwrap()
}

/// Claims of the APNs provider token (checks the ES256 signature and `kid`).
fn apns_claims(r: &Request) -> Value {
    let jwt = header(r, "authorization").strip_prefix("bearer ").unwrap();
    let key = DecodingKey::from_ec_pem(read("tests/keys/apns-test.pub.pem").as_bytes()).unwrap();
    let mut v = Validation::new(Algorithm::ES256);
    v.required_spec_claims.clear();
    v.validate_exp = false;
    let data = jsonwebtoken::decode::<Value>(jwt, &key, &v).unwrap();
    assert_eq!(data.header.kid.as_deref(), Some(KID));
    data.claims
}

async fn ok_server() -> MockServer {
    let server = MockServer::start().await;
    Mock::given(method("POST"))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({
            "access_token": "tok-1", "expires_in": 3600, "token_type": "Bearer",
            "name": "projects/demo-project/messages/1"
        })))
        .mount(&server)
        .await;
    server
}

/// Given the shared fixture, when it is started over APNs, then the request is exactly the
/// Live Activity push (path, headers, body); update and end reuse the cached provider token
/// until 50 minutes pass, end carries the dismissal date.
#[tokio::test]
async fn apns_start_update_end_and_token_cache() {
    let server = ok_server().await;
    let clock = TestClock::new();
    let s = sender(&server, &clock);

    let start = fixture_message();
    s.send(
        &start,
        &Target::ApnsPushToStart {
            token: "abcd01".into(),
        },
    )
    .await
    .unwrap();
    let reqs = server.received_requests().await.unwrap();
    assert_eq!(reqs.len(), 1);
    let r = &reqs[0];
    assert_eq!(r.url.path(), "/3/device/abcd01");
    assert_eq!(header(r, "apns-push-type"), "liveactivity");
    assert_eq!(
        header(r, "apns-topic"),
        "com.example.app.push-type.liveactivity"
    );
    assert_eq!(header(r, "apns-priority"), "10");
    assert_eq!(header(r, "content-type"), "application/json");
    assert_eq!(apns_claims(r), json!({ "iss": TEAM, "iat": T0 }));
    let pointer = "/aps/content-state/json";
    assert_eq!(
        normalized(body(r), pointer),
        normalized(fixture("apns-start.json"), pointer)
    );
    let first_jwt = header(r, "authorization").to_owned();

    // Update to the activity token: no attributes, same provider token.
    clock.advance(10 * 60);
    let update = Message {
        event: Event::Update,
        alert: None,
        stale_at: None,
        relevance_score: None,
        timestamp: 1_764_000_600_000,
        content: json!({ "id": "order.42", "title": "Order #42", "progress": 0.8 }),
        dismiss_at: None,
    };
    s.send(
        &update,
        &Target::ApnsActivity {
            token: "ff00".into(),
        },
    )
    .await
    .unwrap();
    let reqs = server.received_requests().await.unwrap();
    let r = &reqs[1];
    assert_eq!(r.url.path(), "/3/device/ff00");
    assert_eq!(header(r, "authorization"), first_jwt);
    assert_eq!(
        normalized(body(r), pointer),
        json!({ "aps": {
            "timestamp": 1_764_000_600u64,
            "event": "update",
            "content-state": { "json": {
                "id": "order.42", "title": "Order #42", "progress": 0.8,
                "timestamp": 1_764_000_600_000u64
            } }
        } })
    );

    // 50 minutes after signing: a fresh provider token; end with a dismissal date and the
    // content's own timestamp kept.
    clock.advance(40 * 60);
    let end = Message {
        event: Event::End,
        dismiss_at: Some(1_764_010_000_000),
        content: json!({ "id": "order.42", "title": "Delivered", "timestamp": 5 }),
        ..update.clone()
    };
    s.send(
        &end,
        &Target::ApnsActivity {
            token: "ff00".into(),
        },
    )
    .await
    .unwrap();
    let reqs = server.received_requests().await.unwrap();
    let r = &reqs[2];
    assert_ne!(header(r, "authorization"), first_jwt);
    assert_eq!(apns_claims(r), json!({ "iss": TEAM, "iat": T0 + 50 * 60 }));
    let b = normalized(body(r), pointer);
    assert_eq!(b["aps"]["event"], "end");
    assert_eq!(b["aps"]["dismissal-date"], 1_764_010_000u64);
    assert_eq!(b["aps"]["content-state"]["json"]["timestamp"], 5);
    assert!(b["aps"].get("attributes").is_none());
}

/// Given a sender, when a message breaks a rule, then it fails before any request.
#[tokio::test]
async fn rejections_send_nothing() {
    let server = ok_server().await;
    let clock = TestClock::new();
    let s = sender(&server, &clock);
    let start = fixture_message();
    let update = Message::update(json!({ "id": "a", "title": "A" }));
    let to_start = Target::ApnsPushToStart {
        token: "abcd".into(),
    };
    let to_activity = Target::ApnsActivity {
        token: "abcd".into(),
    };

    let mismatch = |e: Error| assert!(matches!(e, Error::TargetMismatch("APNs", _)), "{e}");
    mismatch(s.send(&start, &to_activity).await.unwrap_err());
    mismatch(s.send(&update, &to_start).await.unwrap_err());
    let end = Message {
        event: Event::End,
        ..update.clone()
    };
    mismatch(s.send(&end, &to_start).await.unwrap_err());

    // Push-to-start without an alert (Apple requires one).
    let silent = Message {
        alert: None,
        ..start.clone()
    };
    assert!(matches!(
        s.send(&silent, &to_start).await.unwrap_err(),
        Error::Invalid(_)
    ));

    // Content shape.
    for content in [
        json!([1]),
        json!({ "title": "no id" }),
        json!({ "id": " " }),
    ] {
        let m = Message {
            content,
            ..update.clone()
        };
        for t in [&to_activity, &Target::Fcm { token: "t".into() }] {
            assert!(matches!(
                s.send(&m, t).await.unwrap_err(),
                Error::Invalid(_)
            ));
        }
    }

    // Content over 4 KiB.
    let big = Message {
        content: json!({ "id": "a", "title": "x".repeat(4096) }),
        ..update.clone()
    };
    assert!(matches!(
        s.send(&big, &to_activity).await.unwrap_err(),
        Error::TooLarge(_)
    ));
    assert!(matches!(
        s.send(&big, &Target::Fcm { token: "t".into() })
            .await
            .unwrap_err(),
        Error::TooLarge(_)
    ));

    // Content under 4 KiB whose escaped APNs payload is over it.
    let quoted = Message {
        content: json!({ "id": "a", "title": "\"".repeat(1500) }),
        ..update.clone()
    };
    assert!(serde_json::to_vec(&quoted.content).unwrap().len() < 4096);
    match s.send(&quoted, &to_activity).await.unwrap_err() {
        Error::TooLarge(n) => assert!(n > 4096),
        e => panic!("{e}"),
    }

    // Widget reload: non-hex token; APNs not configured.
    assert!(matches!(
        s.reload_widgets("../x").await.unwrap_err(),
        Error::Invalid(_)
    ));
    let fcm_only = Sender::builder().fcm(fcm(&server)).build();
    assert!(matches!(
        fcm_only.reload_widgets("ab").await.unwrap_err(),
        Error::NotConfigured("APNs")
    ));

    // Token that is not hex (it goes into the URL path); empty FCM token.
    let bad = Target::ApnsActivity {
        token: "../x".into(),
    };
    assert!(matches!(
        s.send(&update, &bad).await.unwrap_err(),
        Error::Invalid(_)
    ));
    let empty = Target::Fcm { token: " ".into() };
    assert!(matches!(
        s.send(&update, &empty).await.unwrap_err(),
        Error::Invalid(_)
    ));

    // Provider not configured.
    let only_apns = Sender::builder().apns(apns(&server)).build();
    let only_fcm = Sender::builder().fcm(fcm(&server)).build();
    let fcm_target = Target::Fcm { token: "t".into() };
    assert!(matches!(
        only_apns.send(&update, &fcm_target).await.unwrap_err(),
        Error::NotConfigured("FCM")
    ));
    assert!(matches!(
        only_fcm.send(&update, &to_activity).await.unwrap_err(),
        Error::NotConfigured("APNs")
    ));

    assert!(server.received_requests().await.unwrap().is_empty());

    // Bad credentials fail when the sender is built.
    assert!(matches!(
        Apns::new(TEAM, KID, "not a key", "b", "g"),
        Err(Error::Credentials(_))
    ));
    assert!(matches!(
        Fcm::from_service_account_json("{}"),
        Err(Error::Credentials(_))
    ));
}

/// Given a widget push token, when widgets are reloaded, then the request is the WidgetKit
/// push (`widgets` push type and topic, `content-changed`) signed with the cached token.
#[tokio::test]
async fn widget_reload_push() {
    let server = ok_server().await;
    let clock = TestClock::new();
    let s = sender(&server, &clock);
    s.reload_widgets("c0ffee").await.unwrap();
    s.send(
        &Message::update(json!({ "id": "a", "title": "A" })),
        &Target::ApnsActivity { token: "ab".into() },
    )
    .await
    .unwrap();
    let reqs = server.received_requests().await.unwrap();
    let r = &reqs[0];
    assert_eq!(r.url.path(), "/3/device/c0ffee");
    assert_eq!(header(r, "apns-push-type"), "widgets");
    assert_eq!(header(r, "apns-topic"), "com.example.app.push-type.widgets");
    assert_eq!(header(r, "content-type"), "application/json");
    assert_eq!(body(r), json!({ "aps": { "content-changed": true } }));
    assert_eq!(apns_claims(r), json!({ "iss": TEAM, "iat": T0 }));
    // One provider token for both push types.
    assert_eq!(
        header(r, "authorization"),
        header(&reqs[1], "authorization")
    );
}

/// Given APNs rejects a push, then the reason comes back; an expired provider token is
/// signed again on the next send.
#[tokio::test]
async fn apns_errors_and_expired_provider_token() {
    let server = MockServer::start().await;
    Mock::given(path("/3/device/aa"))
        .respond_with(
            ResponseTemplate::new(400).set_body_json(json!({ "reason": "BadDeviceToken" })),
        )
        .mount(&server)
        .await;
    Mock::given(path("/3/device/bb"))
        .respond_with(
            ResponseTemplate::new(403).set_body_json(json!({ "reason": "ExpiredProviderToken" })),
        )
        .up_to_n_times(1)
        .mount(&server)
        .await;
    Mock::given(path("/3/device/bb"))
        .respond_with(ResponseTemplate::new(200))
        .mount(&server)
        .await;
    let clock = TestClock::new();
    let s = sender(&server, &clock);
    let update = Message::update(json!({ "id": "a", "title": "A" }));

    match s
        .send(&update, &Target::ApnsActivity { token: "aa".into() })
        .await
    {
        Err(Error::Apns {
            status: 400,
            reason,
        }) => assert_eq!(reason, "BadDeviceToken"),
        other => panic!("{other:?}"),
    }
    // Cached token reused for the next request (one second later).
    clock.advance(1);
    let to_bb = Target::ApnsActivity { token: "bb".into() };
    assert!(matches!(
        s.send(&update, &to_bb).await,
        Err(Error::Apns { status: 403, .. })
    ));
    clock.advance(1);
    s.send(&update, &to_bb).await.unwrap();

    let reqs = server.received_requests().await.unwrap();
    let iat: Vec<Value> = reqs.iter().map(|r| apns_claims(r)["iat"].clone()).collect();
    assert_eq!(iat, [json!(T0), json!(T0), json!(T0 + 2)]);
}

/// Given a service account, when messages go to FCM, then one OAuth exchange (RS256 JWT
/// grant) serves until the token nears expiry, and the message is the fixture's data-only
/// message; a 401 drops the token.
#[tokio::test]
async fn fcm_oauth_cache_and_fixture_body() {
    let server = MockServer::start().await;
    for (i, expires) in [(1, 3600), (2, 3600), (3, 3600)] {
        Mock::given(path("/token"))
            .respond_with(ResponseTemplate::new(200).set_body_json(json!({
                "access_token": format!("tok-{i}"), "expires_in": expires, "token_type": "Bearer"
            })))
            .up_to_n_times(1)
            .mount(&server)
            .await;
    }
    let send_path = "/v1/projects/demo-project/messages:send";
    Mock::given(path(send_path))
        .respond_with(
            ResponseTemplate::new(200)
                .set_body_json(json!({ "name": "projects/demo-project/messages/1" })),
        )
        .up_to_n_times(3)
        .mount(&server)
        .await;
    Mock::given(path(send_path))
        .respond_with(ResponseTemplate::new(401))
        .up_to_n_times(1)
        .mount(&server)
        .await;
    Mock::given(path(send_path))
        .respond_with(ResponseTemplate::new(200))
        .mount(&server)
        .await;
    let clock = TestClock::new();
    let s = sender(&server, &clock);
    let target = Target::Fcm {
        token: "fcm-device-token".into(),
    };

    s.send(&fixture_message(), &target).await.unwrap();
    clock.advance(3600 - 61); // still valid with the 60 s margin
    s.send(&fixture_message(), &target).await.unwrap();
    clock.advance(1); // within the margin: refresh
    s.send(&fixture_message(), &target).await.unwrap();
    // 401 → the token is dropped; the next send exchanges again.
    assert!(matches!(
        s.send(&fixture_message(), &target).await,
        Err(Error::Fcm { status: 401, .. })
    ));
    s.send(&fixture_message(), &target).await.unwrap();

    let reqs = server.received_requests().await.unwrap();
    let paths: Vec<&str> = reqs.iter().map(|r| r.url.path()).collect();
    assert_eq!(
        paths,
        ["/token", send_path, send_path, "/token", send_path, send_path, "/token", send_path]
    );

    // The OAuth exchange.
    let t = &reqs[0];
    assert_eq!(
        header(t, "content-type"),
        "application/x-www-form-urlencoded"
    );
    let form: Vec<(String, String)> = url::form_urlencoded::parse(&t.body).into_owned().collect();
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
    assert_eq!(jwt.header.kid.as_deref(), Some("sa-key-1"));
    assert_eq!(
        jwt.claims,
        json!({
            "iss": "push@demo-project.iam.gserviceaccount.com",
            "scope": "https://www.googleapis.com/auth/firebase.messaging",
            "aud": format!("{}/token", server.uri()),
            "iat": T0,
            "exp": T0 + 3600,
        })
    );

    // The message and its bearer tokens.
    let m = &reqs[1];
    assert_eq!(header(m, "authorization"), "Bearer tok-1");
    assert_eq!(header(m, "content-type"), "application/json");
    let pointer = "/message/data/content";
    assert_eq!(
        normalized(body(m), pointer),
        normalized(fixture("fcm-start.json"), pointer)
    );
    let bearers: Vec<&str> = [2, 4, 5, 7]
        .iter()
        .map(|&i| header(&reqs[i], "authorization"))
        .collect();
    assert_eq!(
        bearers,
        [
            "Bearer tok-1",
            "Bearer tok-2",
            "Bearer tok-2",
            "Bearer tok-3"
        ]
    );
}

/// Given the OAuth server refuses, then the error says so and no message is sent.
#[tokio::test]
async fn fcm_oauth_failure() {
    let server = MockServer::start().await;
    Mock::given(path("/token"))
        .respond_with(ResponseTemplate::new(400).set_body_string("invalid_grant"))
        .mount(&server)
        .await;
    let s = sender(&server, &TestClock::new());
    let m = Message::end(json!({ "id": "a", "title": "A" }));
    match s.send(&m, &Target::Fcm { token: "t".into() }).await {
        Err(Error::OAuth { status: 400, body }) => assert_eq!(body, "invalid_grant"),
        other => panic!("{other:?}"),
    }
    let reqs = server.received_requests().await.unwrap();
    assert_eq!(reqs.len(), 1);
    assert_eq!(reqs[0].url.path(), "/token");
}
