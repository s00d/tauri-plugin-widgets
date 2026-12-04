//! Android journeys over FCM: the OAuth token's life, a refused service account, a broken one.

use serde_json::json;
use tauri_plugin_widgets_push::{Error, Fcm, Message, Target};

use crate::common::*;

/// Given a service account,
/// when messages go out over an hour, one of them gets a 401, and another follows,
/// then one OAuth exchange (an RS256 JWT grant) serves until 60 s before the token expires,
/// a new one is fetched inside that margin, the 401 drops the token and the next send
/// exchanges again; every message is the data-only message with the current bearer.
#[tokio::test]
async fn oauth_token_life() {
    let server = FakeServer::start().await;
    let clock = TestClock::new();
    let s = server.sender(&clock, false, true);
    let m = Message::update(json!({ "id": "a", "title": "A" }));
    let to = Target::Fcm {
        token: "fcm-device-token".into(),
    };

    s.send(&m, &to).await.unwrap();
    clock.advance(3600 - 61); // still valid with the 60 s margin
    s.send(&m, &to).await.unwrap();
    clock.advance(1); // inside the margin: renew
    s.send(&m, &to).await.unwrap();
    server.push_replies(401);
    assert!(matches!(
        s.send(&m, &to).await,
        Err(Error::Fcm { status: 401, .. })
    ));
    server.push_replies(200);
    s.send(&m, &to).await.unwrap();

    let reqs = server.requests().await;
    let paths: Vec<&str> = reqs.iter().map(|r| r.url.path()).collect();
    assert_eq!(
        paths,
        [TOKEN_PATH, FCM_SEND, FCM_SEND, TOKEN_PATH, FCM_SEND, FCM_SEND, TOKEN_PATH, FCM_SEND]
    );
    let renewed = T0 + 3600 - 60;
    for (i, iat) in [(0, T0), (3, renewed), (6, renewed)] {
        assert_eq!(oauth_claims(&reqs[i]), oauth_expected(&server, iat));
    }
    let bearers: Vec<&str> = [1, 2, 4, 5, 7]
        .iter()
        .map(|&i| header(&reqs[i], "authorization"))
        .collect();
    assert_eq!(
        bearers,
        [
            "Bearer tok-1",
            "Bearer tok-1",
            "Bearer tok-2",
            "Bearer tok-2",
            "Bearer tok-3"
        ]
    );
    assert_eq!(
        normalized(body(&reqs[1]), FCM_CONTENT),
        json!({ "message": {
            "token": "fcm-device-token",
            "data": { "tauriWidgets": "activity", "event": "update", "group": GROUP,
                "content": { "id": "a", "title": "A", "timestamp": m.timestamp } },
            "android": { "priority": "high" },
        } })
    );
}

/// Given the OAuth server refuses the service account,
/// when an activity is ended over FCM,
/// then the error carries the OAuth status and body, and no message is sent.
#[tokio::test]
async fn oauth_refusal_sends_no_message() {
    let server = FakeServer::start().await;
    server.oauth_replies(OAuthReply::Refused);
    let s = server.sender(&TestClock::new(), false, true);
    let m = Message::end(json!({ "id": "a", "title": "A" }));
    match s.send(&m, &Target::Fcm { token: "t".into() }).await {
        Err(Error::OAuth { status: 401, body }) => assert_eq!(body, "invalid_grant"),
        other => panic!("{other:?}"),
    }
    let reqs = server.requests().await;
    assert_eq!(reqs.len(), 1);
    assert_eq!(reqs[0].url.path(), TOKEN_PATH);
}

/// Given a service-account file that is not one,
/// when the FCM credentials are built,
/// then they fail there, before any sender exists.
#[test]
fn broken_service_account_fails_at_build() {
    assert!(matches!(
        Fcm::from_service_account_json("{}"),
        Err(Error::Credentials(_))
    ));
}
