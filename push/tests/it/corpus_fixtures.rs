//! The shared fixtures of `tests/activity-push/` (also read by the Swift and Kotlin tests):
//! `content.json` with `message.json`'s fields must go out exactly as `apns-start.json` and
//! `fcm-start.json` (the content state an envelope, ADR 0015; `UPDATE_SNAPSHOTS=1` rewrites
//! them).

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
    if std::env::var_os("UPDATE_SNAPSHOTS").is_some() {
        write_fixture("apns-start.json", &body(r));
    }
    assert_eq!(body(r), fixture("apns-start.json"));
    // A small content is an envelope too; it inflates to the content plus `timestamp`.
    let state = body(r)
        .pointer(APNS_CONTENT)
        .unwrap()
        .as_str()
        .unwrap()
        .to_owned();
    let mut want = fixture("content.json");
    want["timestamp"] = fixture("message.json")["timestamp"].clone();
    assert!(state.starts_with("{\"n\":"), "{state}");
    assert_eq!(
        serde_json::from_str::<serde_json::Value>(&inflate_state(&state).unwrap()).unwrap(),
        want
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
    if std::env::var_os("UPDATE_SNAPSHOTS").is_some() {
        write_fixture("fcm-start.json", &body(&reqs[1]));
    }
    assert_eq!(body(&reqs[1]), fixture("fcm-start.json"));
}

/// `compressed-content.json` (a content of several KiB) with `message.json`'s fields: the
/// content state goes out as the envelope (`{"n", "z"}`), byte for byte as `compressed-apns-start.json`
/// and `compressed-fcm-start.json` (the files the Swift and Kotlin readers inflate);
/// `UPDATE_SNAPSHOTS=1` rewrites them. `z` inflates to the content plus `timestamp`.
#[tokio::test]
async fn compressed_start_is_the_fixture() {
    let message = Message {
        content: fixture("compressed-content.json"),
        ..fixture_message()
    };
    let server = FakeServer::start().await;
    let s = server.sender(&TestClock::new(), true, true);
    let apns = Target::ApnsPushToStart {
        token: "abcd01".into(),
    };
    let fcm = Target::Fcm {
        token: "fcm-device-token".into(),
    };
    s.send(&message, &apns).await.unwrap();
    s.send(&message, &fcm).await.unwrap();
    let reqs = server.requests().await;
    let paths: Vec<&str> = reqs.iter().map(|r| r.url.path()).collect();
    assert_eq!(paths, ["/3/device/abcd01", TOKEN_PATH, FCM_SEND]);
    let (apns_body, fcm_body) = (body(&reqs[0]), body(&reqs[2]));
    if std::env::var_os("UPDATE_SNAPSHOTS").is_some() {
        write_fixture("compressed-apns-start.json", &apns_body);
        write_fixture("compressed-fcm-start.json", &fcm_body);
    }
    assert_eq!(apns_body, fixture("compressed-apns-start.json"));
    assert_eq!(fcm_body, fixture("compressed-fcm-start.json"));

    let state = apns_body.pointer(APNS_CONTENT).unwrap().as_str().unwrap();
    assert_eq!(fcm_body.pointer(FCM_CONTENT).unwrap(), state);
    assert!(state.len() <= 4096);
    let mut want = fixture("compressed-content.json");
    want["timestamp"] = message.timestamp.into();
    let plain = serde_json::to_string(&want).unwrap();
    assert_eq!(inflate_state(state), Some(plain));
}

/// The rejection fixtures (`{"json": state}`, deflated by zlib, not by this crate) break the
/// reader's rule: `n` is not the inflated length, `n` is over 64 KiB.
#[test]
fn rejected_compact_states_fail_the_reader_rule() {
    for name in ["compressed-n-mismatch.json", "compressed-over-cap.json"] {
        let state = fixture(name)["json"].as_str().unwrap().to_owned();
        assert_eq!(inflate_state(&state), None, "{name}");
    }
}

/// `apns-reload.json`: a widget reload and a control reload go out with their push type,
/// topic and the `content-changed` body, to the token's device path.
#[tokio::test]
async fn reloads_are_the_fixture() {
    let f = fixture("apns-reload.json");
    let server = FakeServer::start().await;
    let s = server.sender(&TestClock::new(), true, false);
    s.reload_widgets("c0ffee").await.unwrap();
    s.reload_controls("beef01").await.unwrap();
    let reqs = server.requests().await;
    assert_eq!(reqs.len(), 2);
    for (r, (key, token)) in reqs
        .iter()
        .zip([("widgets", "c0ffee"), ("controls", "beef01")])
    {
        let want = &f[key];
        assert_eq!(r.url.path(), format!("/3/device/{token}"));
        assert_apns_headers(r, want["pushType"].as_str().unwrap());
        assert_eq!(header(r, "apns-topic"), want["topic"].as_str().unwrap());
        assert_eq!(body(r), want["body"]);
    }
}

/// `set-in-slot.json`: `set` on a slot element (or below it) is refused before anything is
/// sent, as the plugin refuses it (activities have no state); the other cases go out.
#[tokio::test]
async fn set_in_slot_is_refused() {
    let f = fixture("set-in-slot.json");
    for case in f["cases"].as_array().unwrap() {
        let server = FakeServer::start().await;
        let s = server.sender(&TestClock::new(), true, false);
        let token = Target::ApnsActivity {
            token: "abcd01".into(),
        };
        let r = s
            .send(&Message::update(case["content"].clone()), &token)
            .await;
        if case["refused"].as_bool().unwrap() {
            assert!(
                matches!(&r, Err(tauri_plugin_widgets_push::Error::Invalid(m)) if m.contains("`set`")),
                "{}: {r:?}",
                case["content"]
            );
            assert!(server.requests().await.is_empty());
        } else {
            r.unwrap();
        }
    }
}

/// `tests/fixtures/codec/vectors.json` (ADR 0015, the plugin writes it): every plain packs
/// to the plugin's bytes exactly (same deflate), and every case reads as its activity
/// outcome under the device's rule (the 64 KiB cap).
#[test]
fn codec_vectors_match_the_plugin() {
    let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../tests/fixtures/codec/vectors.json");
    let v: serde_json::Value =
        serde_json::from_str(&std::fs::read_to_string(path).unwrap()).unwrap();
    assert_eq!(
        v["limits"]["maxInflatedBytes"],
        tauri_plugin_widgets_push::MAX_INFLATED_BYTES
    );
    for case in v["cases"].as_array().unwrap() {
        let name = case["name"].as_str().unwrap();
        let stored = case["stored"].as_str().unwrap();
        let text = case["text"].as_str().map(String::from).or_else(|| {
            let r = &case["repeat"];
            Some(r["s"].as_str()?.repeat(r["n"].as_u64()? as usize))
        });
        let plain = case["plain"].as_str().map(String::from).or_else(|| {
            case.get("repeat")?;
            text.clone()
        });
        if let Some(plain) = plain {
            assert_eq!(
                tauri_plugin_widgets_push::content_state(&plain),
                stored,
                "{name}"
            );
        }
        match case["activity"].as_str().unwrap() {
            "error" => assert_eq!(inflate_state(stored), None, "{name}"),
            _ => assert_eq!(inflate_state(stored), text, "{name}"),
        }
    }
}
