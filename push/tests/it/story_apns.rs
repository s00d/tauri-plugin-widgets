//! iOS journeys over APNs: one activity from start to end, a widget reload, rejected pushes,
//! a broken key.

use serde_json::{json, Value};
use tauri_plugin_widgets_push::{Alert, Apns, Error, Event, Message, Target};

use crate::common::*;

/// Given a sender on a fresh clock,
/// when an activity is started with an alert, updated 10 minutes later and ended 40 minutes
/// after that,
/// then the start carries the attributes and the alert, the update reuses the provider token
/// and gets a `timestamp` stamped into its content, and the end (50 minutes after signing)
/// is signed again, carries the dismissal date and keeps the content's own timestamp.
#[tokio::test]
async fn activity_start_update_end() {
    let server = FakeServer::start().await;
    let clock = TestClock::new();
    let s = server.sender(&clock, true, false);

    let start = Message {
        timestamp: T0 * 1000,
        ..Message::start(json!({ "id": "order.42", "title": "Order #42" }))
            .alert(Alert::new("Order #42", "Driver assigned"))
    };
    let to_start = Target::ApnsPushToStart {
        token: "abcd01".into(),
    };
    s.send(&start, &to_start).await.unwrap();

    clock.advance(10 * 60);
    let update = Message {
        event: Event::Update,
        alert: None,
        timestamp: 1_764_000_600_000,
        content: json!({ "id": "order.42", "title": "Order #42", "progress": 0.8 }),
        ..start.clone()
    };
    let activity = Target::ApnsActivity {
        token: "ff00".into(),
    };
    s.send(&update, &activity).await.unwrap();

    clock.advance(40 * 60);
    let end = Message {
        event: Event::End,
        dismiss_at: Some(1_764_010_000_000),
        content: json!({ "id": "order.42", "title": "Delivered", "timestamp": 5 }),
        ..update.clone()
    };
    s.send(&end, &activity).await.unwrap();

    let reqs = server.requests().await;
    assert_eq!(reqs.len(), 3);
    for r in &reqs {
        assert_apns_headers(r, "liveactivity");
    }
    let iat: Vec<Value> = reqs.iter().map(|r| apns_claims(r)["iat"].clone()).collect();
    assert_eq!(iat, [json!(T0), json!(T0), json!(T0 + 50 * 60)]);
    assert_eq!(
        header(&reqs[0], "authorization"),
        header(&reqs[1], "authorization")
    );

    assert_eq!(reqs[0].url.path(), "/3/device/abcd01");
    let b = normalized(body(&reqs[0]), APNS_CONTENT);
    assert_eq!(
        b["aps"]["attributes"],
        json!({ "id": "order.42", "group": GROUP })
    );
    assert_eq!(b["aps"]["attributes-type"], "TauriActivityAttributes");
    assert_eq!(b["aps"]["input-push-token"], 1);
    assert_eq!(
        b["aps"]["alert"],
        json!({ "title": "Order #42", "body": "Driver assigned" })
    );

    assert_eq!(reqs[1].url.path(), "/3/device/ff00");
    assert_eq!(
        normalized(body(&reqs[1]), APNS_CONTENT),
        json!({ "aps": {
            "timestamp": 1_764_000_600u64,
            "event": "update",
            "content-state": { "json": {
                "id": "order.42", "title": "Order #42", "progress": 0.8,
                "timestamp": 1_764_000_600_000u64
            } }
        } })
    );

    let b = normalized(body(&reqs[2]), APNS_CONTENT);
    assert_eq!(b["aps"]["event"], "end");
    assert_eq!(b["aps"]["dismissal-date"], 1_764_010_000u64);
    assert_eq!(b["aps"]["content-state"]["json"]["timestamp"], 5);
    assert!(b["aps"].get("attributes").is_none());
}

/// Given a widget push token,
/// when the widgets are reloaded and then an activity is updated,
/// then the reload is the WidgetKit push (`widgets` type and topic, `content-changed`) and
/// both pushes share one provider token.
#[tokio::test]
async fn widget_reload_shares_provider_token() {
    let server = FakeServer::start().await;
    let s = server.sender(&TestClock::new(), true, false);
    s.reload_widgets("c0ffee").await.unwrap();
    s.send(
        &Message::update(json!({ "id": "a", "title": "A" })),
        &Target::ApnsActivity { token: "ab".into() },
    )
    .await
    .unwrap();
    let reqs = server.requests().await;
    let r = &reqs[0];
    assert_eq!(r.url.path(), "/3/device/c0ffee");
    assert_apns_headers(r, "widgets");
    assert_eq!(body(r), json!({ "aps": { "content-changed": true } }));
    assert_eq!(apns_claims(r), json!({ "iss": TEAM, "iat": T0 }));
    assert_eq!(
        header(r, "authorization"),
        header(&reqs[1], "authorization")
    );
}

/// Given APNs rejects a device token and then an expired provider token,
/// when the app's server keeps sending,
/// then each rejection comes back with its status and reason, the bad device token keeps the
/// provider token, and the expired one is signed again on the next send.
#[tokio::test]
async fn rejected_pushes_and_expired_provider_token() {
    let server = FakeServer::start().await;
    let clock = TestClock::new();
    let s = server.sender(&clock, true, false);
    let update = Message::update(json!({ "id": "a", "title": "A" }));
    let to = Target::ApnsActivity { token: "bb".into() };

    server.push_replies(400);
    match s.send(&update, &to).await {
        Err(Error::Apns {
            status: 400,
            reason,
        }) => assert_eq!(reason, "BadDeviceToken"),
        other => panic!("{other:?}"),
    }
    clock.advance(1);
    server.push_replies(403);
    assert!(matches!(
        s.send(&update, &to).await,
        Err(Error::Apns { status: 403, .. })
    ));
    clock.advance(1);
    server.push_replies(200);
    s.send(&update, &to).await.unwrap();

    let reqs = server.requests().await;
    let iat: Vec<Value> = reqs.iter().map(|r| apns_claims(r)["iat"].clone()).collect();
    assert_eq!(iat, [json!(T0), json!(T0), json!(T0 + 2)]);
}

/// Given an operator pastes something that is not a `.p8` key,
/// when the APNs credentials are built,
/// then they fail there, before any sender exists.
#[test]
fn broken_p8_key_fails_at_build() {
    assert!(matches!(
        Apns::new(TEAM, KID, "not a key", BUNDLE, GROUP),
        Err(Error::Credentials(_))
    ));
}

/// Given an APNs endpoint that accepts the connection but never answers,
/// when an activity update is sent (on a paused clock: tokio moves time forward while the
/// request waits),
/// then the send fails with a timeout instead of hanging, and the error (text and debug
/// form) does not carry the device token from the request URL.
#[tokio::test(start_paused = true)]
async fn silent_server_times_out_without_leaking_the_token() {
    // Bound, never accepted: the kernel completes the handshake, nobody ever answers.
    let silent = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let endpoint = format!("http://{}", silent.local_addr().unwrap());
    let apns = Apns::new(
        TEAM,
        KID,
        &read("tests/keys/apns-test.p8"),
        BUNDLE,
        GROUP,
    )
    .unwrap()
    .endpoint(&endpoint);
    let s = tauri_plugin_widgets_push::Sender::builder()
        .apns(apns)
        .clock(|| T0)
        .build();
    let token = "feedc0de0123456789";
    let update = Message::update(json!({ "id": "order.42", "title": "Order #42" }));
    let r = s
        .send(
            &update,
            &Target::ApnsActivity {
                token: token.into(),
            },
        )
        .await;
    let Err(Error::Http(e)) = &r else {
        panic!("expected an HTTP error, got {:?}", kind(&r));
    };
    assert!(e.is_timeout(), "{e}");
    let err = r.unwrap_err();
    assert!(!err.to_string().contains(token), "{err}");
    assert!(!format!("{err:?}").contains(token), "{err:?}");
    drop(silent);
}
