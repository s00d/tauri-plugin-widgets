//! Story: a desktop widget window shows data its `source` fetches with a token kept as a
//! widget secret (ADR 0008 §4), and the user refreshes it (§5). The host fetches, not the
//! webview, so the token never reaches page JavaScript.
#![cfg(all(
    not(any(target_os = "android", target_os = "ios")),
    feature = "image-prefetch"
))]

use std::time::Duration;

use crate::common::island::Clock;
use crate::common::source::SourceServer;
use crate::common::*;
use tauri_plugin_widgets::test_support::JobKey;

/// Test value only; never a real credential.
const TOKEN: &str = "test-token-P4-not-a-real-secret";

fn config(url: &str) -> Value {
    json!({
        "source": {
            "url": url,
            "headers": {
                "Authorization": "Bearer {{secret.api_token}}",
                "X-Place": "{{instance}}"
            },
            "refreshMinutes": 15
        },
        "small": { "type": "text", "content": "{{data.temp}}" }
    })
}

/// Everything the plugin wrote or said that JavaScript or a file can see.
fn visible(app: &App, events: &[Event]) -> String {
    let mut out = String::new();
    for f in walk(sandbox()) {
        if f.to_string_lossy().contains("secrets") {
            continue; // the stand-in for the Keychain / DPAPI / 0600 file
        }
        out.push_str(&String::from_utf8_lossy(
            &std::fs::read(&f).unwrap_or_default(),
        ));
    }
    for e in events {
        out.push_str(&e.payload.to_string());
    }
    out.push_str(&app.ok("get_widget_trace", json!({})).to_string());
    out.push_str(&app.ok("get_widget_diagnostics", json!({})).to_string());
    for key in ["fetched:weather#w1", "config:weather", "data:weather"] {
        out.push_str(&app.ok("get_items", json!({"key": key})).to_string());
    }
    out
}

fn walk(dir: &std::path::Path) -> Vec<std::path::PathBuf> {
    let mut files = Vec::new();
    let mut stack = vec![dir.to_path_buf()];
    while let Some(d) = stack.pop() {
        for e in std::fs::read_dir(&d).into_iter().flatten().flatten() {
            let p = e.path();
            if p.is_dir() {
                stack.push(p);
            } else {
                files.push(p);
            }
        }
    }
    files
}

/// The host fetch's push; every event before it is kept for the leak check. The timeout
/// only guards a hung fetch.
fn data_push(app: &App, events: &mut Vec<Event>) -> Value {
    loop {
        let e = app
            .next_event(Duration::from_secs(10))
            .expect("no widget-data-push from the host fetch");
        events.push(e.clone());
        let p = &e.payload;
        if e.name == "widget-data-push"
            && (p.get("fetched").is_some() || p.get("sourceError").is_some())
        {
            return e.payload;
        }
    }
}

fn refresh(app: &App) -> String {
    app.ok(
        "refresh_widget_source",
        json!({"widgetId": "weather", "instance": "w1"}),
    )
    .as_str()
    .unwrap()
    .to_string()
}

/// Given a secret `api_token` set over IPC and a widget `weather` whose `source` sends
/// `Authorization: Bearer {{secret.api_token}}` to a loopback API,
/// When a widget window for placement `w1` opens,
/// Then the host fetches once with the substituted header (and the interpolated
/// `{{instance}}`), stores the response only as `fetched:weather#w1`, pushes it to the page,
/// and the token is in no store file, event, trace, diagnostics or store value;
/// When the user taps refresh at once, then after 60 s,
/// Then the first tap is a no-op (`throttled`) and the second fetches exactly once;
/// When the secret is deleted and the user refreshes after another 60 s,
/// Then the refresh reports `secret-missing`, the API gets nothing and the cached response
/// stays;
/// When the app tries to put the secret into the url or a layout,
/// Then `setWidgetConfig` fails with `secret-outside-headers` and the stored config is kept;
/// When the source points to a host the plugin refuses,
/// Then refresh answers `no-source` and nothing is sent.
#[test]
fn host_fetch_with_a_secret_header_and_refresh() {
    let app = App::clean_with_plugin_config(json!({"secretHosts": ["127.0.0.1"]}));
    let clock = Clock::install(&app);
    let api = SourceServer::start();
    api.answer(200, r#"{"temp":21}"#);
    let mut events = Vec::new();

    // Secrets: write-only, validated without echoing anything back.
    assert_eq!(
        app.ok(
            "set_widget_secret",
            json!({"name": "api_token", "value": TOKEN})
        ),
        Value::Null
    );
    for (name, value) in [("bad-name", "v"), ("", "v"), ("ok", "")] {
        let e = app
            .call("set_widget_secret", json!({"name": name, "value": value}))
            .unwrap_err();
        let kind = if name == "ok" {
            "invalid-secret-value"
        } else {
            "invalid-secret-name"
        };
        assert!(e.to_string().contains(kind), "{e}");
    }
    // Control for the leak scan at the end: the secret store (the only place the value may
    // be) is the file it skips, and on Unix only the user can read it.
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let file = walk(sandbox())
            .into_iter()
            .find(|p| p.to_string_lossy().contains("widget-secrets"))
            .expect("the secrets file");
        assert!(String::from_utf8_lossy(&std::fs::read(&file).unwrap()).contains(TOKEN));
        let mode = std::fs::metadata(&file).unwrap().permissions().mode();
        assert_eq!(mode & 0o777, 0o600, "{file:?}");
    }
    let big = "x".repeat(4097);
    let e = app
        .call("set_widget_secret", json!({"name": "big", "value": big}))
        .unwrap_err();
    assert!(e.to_string().contains("invalid-secret-value"), "{e}");
    assert!(
        !e.to_string().contains("xxxx"),
        "an error never echoes the value"
    );

    app.ok(
        "set_widget_config",
        json!({"config": config(&api.url("/weather")), "widgetId": "weather"}),
    );
    app.ok(
        "create_widget_window",
        json!({"config": {"label": "w1win", "width": 160, "height": 160, "widgetId": "weather", "instance": "w1"}}),
    );

    let req = api.next();
    assert_eq!(req.method, "GET");
    assert_eq!(req.path, "/weather");
    assert_eq!(
        req.header("authorization"),
        Some(&*format!("Bearer {TOKEN}"))
    );
    assert_eq!(req.header("x-place"), Some("w1"));
    let push = data_push(&app, &mut events);
    assert_eq!(push["widgetId"], "weather");
    assert_eq!(push["instance"], "w1");
    assert_eq!(push["group"], DEFAULT_GROUP);
    assert_eq!(push["fetched"], json!({"temp": 21}));
    assert_eq!(
        app.ok("get_items", json!({"key": "fetched:weather#w1"})),
        json!(r#"{"temp":21}"#)
    );
    assert_eq!(
        app.ok("get_items", json!({"key": "fetched:weather"})),
        Value::Null
    );

    // Refresh: throttled within 60 s of the last attempt, then exactly one fetch.
    assert_eq!(refresh(&app), "throttled");
    clock.advance(Duration::from_secs(59));
    assert_eq!(refresh(&app), "throttled");
    clock.advance(Duration::from_secs(1));
    api.answer(200, r#"{"temp":22}"#);
    assert_eq!(refresh(&app), "started");
    let req = api.next();
    assert_eq!(
        req.header("authorization"),
        Some(&*format!("Bearer {TOKEN}"))
    );
    assert_eq!(data_push(&app, &mut events)["fetched"], json!({"temp": 22}));
    assert_eq!(refresh(&app), "throttled");

    // Missing secret: no request, cache kept.
    assert_eq!(
        app.ok("delete_widget_secret", json!({"name": "api_token"})),
        json!(true)
    );
    assert_eq!(
        app.ok("delete_widget_secret", json!({"name": "api_token"})),
        json!(false)
    );
    clock.advance(Duration::from_secs(60));
    assert_eq!(refresh(&app), "secret-missing");
    assert_eq!(
        app.ok("get_items", json!({"key": "fetched:weather#w1"})),
        json!(r#"{"temp":22}"#)
    );

    // Secrets only in header values.
    let mut in_url = config(&api.url("/w?k={{secret.api_token}}"));
    let e = app
        .call(
            "set_widget_config",
            json!({"config": in_url.clone(), "widgetId": "weather"}),
        )
        .unwrap_err();
    assert!(e.to_string().contains("secret-outside-headers"), "{e}");
    in_url["source"]["url"] = json!(api.url("/weather"));
    in_url["small"]["content"] = json!("{{secret.api_token}}");
    let e = app
        .call(
            "set_widget_config",
            json!({"config": in_url, "widgetId": "weather"}),
        )
        .unwrap_err();
    assert!(e.to_string().contains("secret-outside-headers"), "{e}");
    let stored = app.ok("get_widget_config", json!({"widgetId": "weather"}));
    assert_eq!(stored["source"]["url"], json!(api.url("/weather")));

    // A refused host never gets a request (nor the header). Storing the secret again makes
    // the shown placement that names it fetch at once.
    app.ok(
        "set_widget_secret",
        json!({"name": "api_token", "value": TOKEN}),
    );
    assert_eq!(api.next().path, "/weather");
    data_push(&app, &mut events);
    app.ok(
        "set_widget_config",
        json!({"config": config("http://localhost.evil.example/w"), "widgetId": "weather"}),
    );
    clock.advance(Duration::from_secs(60));
    assert_eq!(refresh(&app), "no-source");

    events.extend(app.drain_events());
    assert!(
        api.pending().is_empty(),
        "no request beyond the two fetches"
    );
    assert!(
        !visible(&app, &events).contains(TOKEN),
        "the secret leaked into a file, an event, the trace or the store"
    );
}

/// Given two shown widgets, `weather` whose header names `api_token` and `plain` whose
/// source names no secret, both fetched,
/// When the app stores a new `api_token` (no time passes),
/// Then `weather` fetches again at once with the new value and `plain` does not;
/// When the app deletes it,
/// Then `weather` reports `secret-missing` without a request and keeps its cache.
#[test]
fn changing_a_secret_refetches_the_placements_that_name_it() {
    let app = App::clean_with_plugin_config(json!({"secretHosts": ["127.0.0.1"]}));
    let _clock = Clock::install(&app);
    let api = SourceServer::start();
    api.answer(200, r#"{"temp":21}"#);
    let mut events = Vec::new();
    let open = |id: &str, label: &str| {
        app.ok(
            "create_widget_window",
            json!({"config": {"label": label, "width": 160, "height": 160, "widgetId": id, "instance": "w1"}}),
        );
    };

    app.ok(
        "set_widget_secret",
        json!({"name": "api_token", "value": TOKEN}),
    );
    app.ok(
        "set_widget_config",
        json!({"config": config(&api.url("/weather")), "widgetId": "weather"}),
    );
    let mut plain = config(&api.url("/plain"));
    plain["source"]["headers"] = json!({"Accept": "application/json"});
    app.ok(
        "set_widget_config",
        json!({"config": plain, "widgetId": "plain"}),
    );
    open("weather", "wwin");
    assert_eq!(api.next().path, "/weather");
    data_push(&app, &mut events);
    open("plain", "pwin");
    assert_eq!(api.next().path, "/plain");
    data_push(&app, &mut events);

    let rotated = format!("{TOKEN}-2");
    app.ok(
        "set_widget_secret",
        json!({"name": "api_token", "value": rotated}),
    );
    let req = api.next();
    assert_eq!(req.path, "/weather");
    assert_eq!(
        req.header("authorization"),
        Some(&*format!("Bearer {rotated}"))
    );
    assert_eq!(data_push(&app, &mut events)["fetched"], json!({"temp": 21}));

    app.ok("delete_widget_secret", json!({"name": "api_token"}));
    let push = data_push(&app, &mut events);
    assert_eq!(push["widgetId"], "weather");
    assert_eq!(push["sourceError"], "secret-missing");
    assert_eq!(
        app.ok("get_items", json!({"key": "fetched:weather#w1"})),
        json!(r#"{"temp":21}"#)
    );
    assert!(api.pending().is_empty(), "{:?}", api.pending());
}

/// Given a secret header and a `source` API that answers `302` to a second server,
/// When the host fetches,
/// Then it does not follow the redirect: the second server gets no request (so never the
/// header), the page gets `sourceError: "fetch-failed"` and nothing is cached.
#[test]
fn a_redirect_never_carries_the_secret_elsewhere() {
    let app = App::clean_with_plugin_config(json!({"secretHosts": ["127.0.0.1"]}));
    let _clock = Clock::install(&app);
    let api = SourceServer::start();
    let elsewhere = SourceServer::start();
    elsewhere.answer(200, r#"{"temp":99}"#);
    api.redirect(&elsewhere.url("/steal"));
    let mut events = Vec::new();

    app.ok(
        "set_widget_secret",
        json!({"name": "api_token", "value": TOKEN}),
    );
    app.ok(
        "set_widget_config",
        json!({"config": config(&api.url("/weather")), "widgetId": "weather"}),
    );
    app.ok(
        "create_widget_window",
        json!({"config": {"label": "w1win", "width": 160, "height": 160, "widgetId": "weather", "instance": "w1"}}),
    );

    let req = api.next();
    assert_eq!(
        req.header("authorization"),
        Some(&*format!("Bearer {TOKEN}"))
    );
    let push = data_push(&app, &mut events);
    // The server records a request before answering it, so a followed redirect would be
    // in `elsewhere` by the time the fetch finished and pushed.
    let followed = elsewhere.pending();
    assert!(followed.is_empty(), "the redirect target got {followed:?}");
    assert_eq!(push["sourceError"], "fetch-failed", "{push}");
    assert!(push.get("fetched").is_none());
    assert_eq!(
        app.ok("get_items", json!({"key": "fetched:weather#w1"})),
        Value::Null
    );
}

/// Given an app whose tauri.conf lists only `localhost` in `plugins.widgets.secretHosts`, a
/// stored secret, and JavaScript that points a secret header at `127.0.0.1` (not listed),
/// When the widget window opens and later the user refreshes,
/// Then the API gets no request, the page gets `sourceError: "secret-host-not-allowed"`,
/// refresh answers the same kind and nothing is cached;
/// When the config drops the secret header,
/// Then the same host is fetched (the list only gates secrets).
#[test]
fn secrets_go_only_to_listed_hosts() {
    let app = App::clean_with_plugin_config(json!({"secretHosts": ["localhost"]}));
    let clock = Clock::install(&app);
    let api = SourceServer::start();
    api.answer(200, r#"{"temp":21}"#);
    let mut events = Vec::new();

    app.ok(
        "set_widget_secret",
        json!({"name": "api_token", "value": TOKEN}),
    );
    app.ok(
        "set_widget_config",
        json!({"config": config(&api.url("/weather")), "widgetId": "weather"}),
    );
    app.ok(
        "create_widget_window",
        json!({"config": {"label": "w1win", "width": 160, "height": 160, "widgetId": "weather", "instance": "w1"}}),
    );
    let push = data_push(&app, &mut events);
    assert_eq!(push["sourceError"], "secret-host-not-allowed", "{push}");
    clock.advance(Duration::from_secs(60));
    assert_eq!(refresh(&app), "secret-host-not-allowed");
    let push = data_push(&app, &mut events);
    assert_eq!(push["sourceError"], "secret-host-not-allowed", "{push}");
    assert!(api.pending().is_empty(), "{:?}", api.pending());
    assert_eq!(
        app.ok("get_items", json!({"key": "fetched:weather#w1"})),
        Value::Null
    );

    let mut plain = config(&api.url("/weather"));
    plain["source"]["headers"] = json!({"Accept": "application/json"});
    app.ok(
        "set_widget_config",
        json!({"config": plain, "widgetId": "weather"}),
    );
    let req = api.next();
    assert_eq!(req.header("authorization"), None);
    assert_eq!(data_push(&app, &mut events)["fetched"], json!({"temp": 21}));
    events.extend(app.drain_events());
    assert!(!visible(&app, &events).contains(TOKEN));
}

/// Given a source without secrets on an allowed host (`http://127.0.0.1`) that answers
/// `302` to a host the plugin refuses as a source (`http://[::1]`, standing in for a LAN
/// or plain-http address),
/// When the host fetches,
/// Then it follows no redirect: the second server gets nothing, the page gets
/// `sourceError: "fetch-failed"` and nothing is cached.
#[test]
fn a_redirect_never_leaves_the_allowed_hosts() {
    let app = App::clean();
    let _clock = Clock::install(&app);
    let api = SourceServer::start();
    let lan = SourceServer::start_v6();
    lan.answer(200, r#"{"temp":99}"#);
    api.redirect(&lan.url("/internal"));
    let mut events = Vec::new();

    let mut plain = config(&api.url("/weather"));
    plain["source"]["headers"] = json!({"Accept": "application/json"});
    app.ok(
        "set_widget_config",
        json!({"config": plain, "widgetId": "weather"}),
    );
    app.ok(
        "create_widget_window",
        json!({"config": {"label": "w1win", "width": 160, "height": 160, "widgetId": "weather", "instance": "w1"}}),
    );
    assert_eq!(api.next().path, "/weather");
    let push = data_push(&app, &mut events);
    let followed = lan.pending();
    assert!(followed.is_empty(), "the redirect target got {followed:?}");
    assert_eq!(push["sourceError"], "fetch-failed", "{push}");
    assert_eq!(
        app.ok("get_items", json!({"key": "fetched:weather#w1"})),
        Value::Null
    );
}

/// Given a shown placement whose API holds its answer to the first fetch,
/// When the user refreshes 60 s later and that second fetch is answered first, then the
/// first one,
/// Then the second response stays stored and was the last push: the late first response is
/// dropped (logged as a stale fetch), and one `Fetch` job is pending for the placement.
#[test]
fn a_late_answer_to_an_older_fetch_is_dropped() {
    let app = App::clean();
    let clock = Clock::install(&app);
    let logs = crate::common::log::subscribe();
    let api = SourceServer::start();
    let mut plain = config(&api.url("/late"));
    plain["source"]["headers"] = json!({"Accept": "application/json"});
    app.ok(
        "set_widget_config",
        json!({"config": plain, "widgetId": "late"}),
    );
    api.answer(200, r#"{"temp":1}"#);
    api.hold_next();
    app.ok(
        "create_widget_window",
        json!({"config": {"label": "latewin", "width": 160, "height": 160, "widgetId": "late", "instance": "w1"}}),
    );
    assert_eq!(api.next().path, "/late", "the first fetch, held");

    clock.advance(Duration::from_secs(60));
    api.answer(200, r#"{"temp":2}"#);
    let refreshed = app.ok(
        "refresh_widget_source",
        json!({"widgetId": "late", "instance": "w1"}),
    );
    assert_eq!(refreshed, "started");
    assert_eq!(api.next().path, "/late", "the second fetch");
    let mut events = Vec::new();
    assert_eq!(data_push(&app, &mut events)["fetched"], json!({"temp": 2}));

    api.release();
    // The first fetch ends either way: a push (stored) or the stale-fetch log line.
    let late = poll_until(Duration::from_secs(10), || {
        let push = app
            .drain_events()
            .into_iter()
            .find(|e| e.name == "widget-data-push" && e.payload["widgetId"] == "late");
        if let Some(e) = push {
            return Some(Err(e.payload));
        }
        logs.try_iter()
            .find(|l| l.message.contains("stale fetch") && l.message.contains("late#w1"))
            .map(Ok)
    })
    .expect("the first fetch never ended");
    assert!(late.is_ok(), "the late answer was pushed: {late:?}");
    assert_eq!(
        app.ok("get_items", json!({"key": "fetched:late#w1"})),
        json!(r#"{"temp":2}"#)
    );
    let fetches: Vec<_> = tauri_plugin_widgets::test_support::pending(app.app.handle())
        .into_iter()
        .filter(|(k, _)| matches!(k, JobKey::Fetch(_, w, _) if w == "late"))
        .collect();
    assert_eq!(fetches.len(), 1, "{fetches:?}");
}

/// Given a widget window whose API holds its answer to the first fetch,
/// When the window closes (its placement stops fetching) and opens again, and the new
/// window's fetch is answered first, then the first one,
/// Then the new window's response stays stored: generations never restart, so the closed
/// window's late answer is stale.
#[test]
fn a_late_answer_of_a_closed_window_is_dropped() {
    let app = App::clean();
    let logs = crate::common::log::subscribe();
    let api = SourceServer::start();
    let mut plain = config(&api.url("/reopen"));
    plain["source"]["headers"] = json!({"Accept": "application/json"});
    app.ok(
        "set_widget_config",
        json!({"config": plain, "widgetId": "reopen"}),
    );
    let window = json!({"config": {"label": "reopenwin", "width": 160, "height": 160, "widgetId": "reopen", "instance": "r1"}});
    api.answer(200, r#"{"temp":1}"#);
    api.hold_next();
    app.ok("create_widget_window", window.clone());
    assert_eq!(api.next().path, "/reopen", "the first fetch, held");
    app.ok("close_widget_window", json!({"label": "reopenwin"}));

    api.answer(200, r#"{"temp":2}"#);
    app.ok("create_widget_window", window);
    assert_eq!(api.next().path, "/reopen", "the new window's fetch");
    let mut events = Vec::new();
    assert_eq!(data_push(&app, &mut events)["fetched"], json!({"temp": 2}));

    api.release();
    let late = poll_until(Duration::from_secs(10), || {
        let push = app
            .drain_events()
            .into_iter()
            .find(|e| e.name == "widget-data-push" && e.payload["widgetId"] == "reopen");
        if let Some(e) = push {
            return Some(Err(e.payload));
        }
        logs.try_iter()
            .find(|l| l.message.contains("stale fetch") && l.message.contains("reopen#r1"))
            .map(Ok)
    })
    .expect("the first fetch never ended");
    assert!(late.is_ok(), "the late answer was pushed: {late:?}");
    assert_eq!(
        app.ok("get_items", json!({"key": "fetched:reopen#r1"})),
        json!(r#"{"temp":2}"#)
    );
}

/// Given a Rust listener of `widget-update` that asks for a source refresh (which takes the
/// fetcher's `slots` lock) from inside the event,
/// When a widget window's host fetch stores its response (under `slots`, ADR 0012 core 3),
/// Then the store's `widget-update` goes out after `slots` is let go: the fetch is pushed
/// and the listener's refresh returns, on the fetch's own thread too.
#[test]
fn a_listener_of_the_fetch_write_may_call_the_fetcher() {
    use std::sync::mpsc::channel;
    use tauri::{Listener, Manager};
    let app = App::clean();
    let api = SourceServer::start();
    api.answer(200, r#"{"temp":21}"#);
    let source = json!({
        "source": {"url": api.url("/weather"), "refreshMinutes": 15},
        "small": {"type": "text", "content": "{{data.temp}}"}
    });
    app.ok(
        "set_widget_config",
        json!({"config": source, "widgetId": "weather"}),
    );
    let (tx, refreshed) = channel();
    let handle = app.app.handle().clone();
    app.app.listen_any("widget-update", move |_| {
        let w = handle.state::<tauri_plugin_widgets::Widget<tauri::test::MockRuntime>>();
        let got = w.refresh_widget_source(DEFAULT_GROUP, "weather", Some("w1"));
        let _ = tx.send((std::thread::current().id(), got.is_ok()));
    });
    app.ok(
        "create_widget_window",
        json!({"config": {"label": "w1win", "width": 160, "height": 160, "widgetId": "weather", "instance": "w1"}}),
    );

    let mut events = Vec::new();
    assert_eq!(data_push(&app, &mut events)["fetched"], json!({"temp": 21}));
    let calls: Vec<_> = refreshed.try_iter().collect();
    assert!(calls.iter().all(|(_, ok)| *ok), "{calls:?}");
    let here = std::thread::current().id();
    assert!(
        calls.iter().any(|(t, _)| *t != here),
        "the fetch's own write reached the listener: {calls:?}"
    );
}

/// Windows: given two widgets whose `source` points at a loopback API and no Board widget
/// pinned,
/// When their configs are stored (each writes its Board card) and the tap poll ticks,
/// Then nothing was fetched: refreshing `weather` starts its first attempt;
/// When the provider lists a Board instance of `pinned` and the poll ticks,
/// Then the host fetches it;
/// When the instance is unpinned and the poll ticks,
/// Then no fetch of it is scheduled.
#[cfg(target_os = "windows")]
#[test]
fn only_a_pinned_board_widget_fetches() {
    let app = App::clean();
    let _clock = Clock::install(&app);
    let api = SourceServer::start();
    api.answer(200, r#"{"temp":3}"#);
    let mut cfg = config(&api.url("/weather"));
    cfg["source"]["headers"] = json!({"Accept": "application/json"});
    for id in ["weather", "pinned"] {
        app.ok("set_widget_config", json!({"config": cfg, "widgetId": id}));
    }
    app.widget().poll_once();
    let first = app.ok("refresh_widget_source", json!({"widgetId": "weather"}));
    assert_eq!(first, "started", "a Board card write fetched");
    api.next();

    let board = |v: &str| app.ok("set_items", json!({"key": "board_widgets", "value": v}));
    board(r#"[{"widgetId":"pinned","instance":"B1"}]"#);
    app.widget().poll_once();
    assert_eq!(api.next().path, "/weather");

    board("[]");
    app.widget().poll_once();
    let fetches: Vec<_> = tauri_plugin_widgets::test_support::pending(app.app.handle())
        .into_iter()
        .filter(|(k, _)| matches!(k, JobKey::Fetch(_, w, _) if w == "pinned"))
        .collect();
    assert!(fetches.is_empty(), "{fetches:?}");
    assert!(api.pending().is_empty(), "{:?}", api.pending());
}

/// Given a window opened without an instance (its placement is its label, as the example
/// app and the `createWidgetWindow` docs do) whose `source` was fetched,
/// When the app calls `refreshWidgetSource(widgetId)` 60 s later, without an instance,
/// Then the shown placement fetches again and its page gets the new response; nothing is
/// stored for an unshown placement (the refresh used to fetch `fetched:{id}`, which the
/// window never reads, so it kept the old data).
#[test]
fn a_refresh_without_instance_refreshes_the_shown_windows() {
    let app = App::clean();
    let clock = Clock::install(&app);
    let api = SourceServer::start();
    let mut plain = config(&api.url("/plain"));
    plain["source"]["headers"] = json!({"Accept": "application/json"});
    app.ok(
        "set_widget_config",
        json!({"config": plain, "widgetId": "plain"}),
    );
    api.answer(200, r#"{"temp":1}"#);
    app.ok(
        "create_widget_window",
        json!({"config": {"label": "plainwin", "width": 160, "height": 160, "widgetId": "plain"}}),
    );
    assert_eq!(api.next().path, "/plain");
    let mut events = Vec::new();
    assert_eq!(data_push(&app, &mut events)["fetched"], json!({"temp": 1}));

    clock.advance(Duration::from_secs(60));
    api.answer(200, r#"{"temp":2}"#);
    let refreshed = app.ok("refresh_widget_source", json!({"widgetId": "plain"}));
    assert_eq!(refreshed, "started");
    assert_eq!(api.next().path, "/plain");
    let push = data_push(&app, &mut events);
    assert_eq!(
        (&push["instance"], &push["fetched"]),
        (&json!("plainwin"), &json!({"temp": 2}))
    );
    assert_eq!(
        app.ok("get_items", json!({"key": "fetched:plain"})),
        Value::Null
    );
}
