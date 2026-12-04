//! The shared fixtures of `tests/activity-push/` (also read by the Swift and Kotlin tests):
//! `content.json` with `message.json`'s fields must go out exactly as `apns-start.json` and
//! `fcm-start.json`.

use tauri_plugin_widgets_push::{Alert, Event, Message, Target};

use crate::common::*;

/// The fixture message: `content.json` with `message.json`'s fields.
fn fixture_message() -> Message {
    let m = fixture("message.json");
    assert_eq!(m["event"], "start");
    assert_eq!(m["bundleId"], BUNDLE);
    assert_eq!(m["group"], GROUP);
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

/// The fixture started over APNs is `apns-start.json`, on the Live Activity path and headers.
#[tokio::test]
async fn apns_start_is_the_fixture() {
    let server = FakeServer::start().await;
    let s = server.sender(&TestClock::new(), true, false);
    let token = Target::ApnsPushToStart {
        token: "abcd01".into(),
    };
    s.send(&fixture_message(), &token).await.unwrap();
    let reqs = server.requests().await;
    assert_eq!(reqs.len(), 1);
    let r = &reqs[0];
    assert_eq!(r.url.path(), "/3/device/abcd01");
    assert_apns_headers(r, "liveactivity");
    assert_eq!(
        normalized(body(r), APNS_CONTENT),
        normalized(fixture("apns-start.json"), APNS_CONTENT)
    );
}

/// The fixture started over FCM is `fcm-start.json` (after the OAuth exchange).
#[tokio::test]
async fn fcm_start_is_the_fixture() {
    let server = FakeServer::start().await;
    let s = server.sender(&TestClock::new(), false, true);
    let token = Target::Fcm {
        token: "fcm-device-token".into(),
    };
    s.send(&fixture_message(), &token).await.unwrap();
    let reqs = server.requests().await;
    let paths: Vec<&str> = reqs.iter().map(|r| r.url.path()).collect();
    assert_eq!(paths, [TOKEN_PATH, FCM_SEND]);
    assert_eq!(
        normalized(body(&reqs[1]), FCM_CONTENT),
        normalized(fixture("fcm-start.json"), FCM_CONTENT)
    );
}
