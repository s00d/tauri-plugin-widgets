//! Stories: remote images in a config are fetched by the host (WidgetKit cannot fetch), off
//! the `setWidgetConfig` command: the config is stored at once without the image, a
//! scheduler job fetches it, and the config is stored again with it.
#![cfg(all(
    feature = "image-prefetch",
    not(any(target_os = "android", target_os = "ios"))
))]

use std::sync::mpsc::Receiver;
use std::time::Duration;

use crate::common::log::{subscribe, Line};
use crate::common::source::SourceServer;
use crate::common::*;
use tauri_plugin_widgets::test_support::run_due;

/// Guard against a hung fetch only; never a wait for a result.
const STUCK: Duration = Duration::from_secs(10);

/// The log line the fetch of `url` ends with (it lands after the re-applies).
fn landed(logs: &Receiver<Line>, url: &str) -> String {
    loop {
        let line = logs
            .recv_timeout(STUCK)
            .expect("the image fetch never landed");
        if line.message.contains("image fetched") && line.message.contains(url) {
            return line.message;
        }
    }
}

fn image_of(app: &App, widget: &str) -> Value {
    app.ok("get_widget_config", json!({ "widgetId": widget }))["small"]["children"][0].clone()
}

/// Given a config with an image (nested in a stack) at a loopback http URL,
/// When the app sets the config,
/// Then the command returns before any request: the store holds the image without `data`;
/// When the queued fetch job runs and the image arrives,
/// Then the config is stored again: the image carries the bytes as a `data:` URI, keeps its
/// `url`, and the windows get the new config.
#[test]
fn remote_image_is_fetched_off_the_command_then_stored() {
    let app = App::clean();
    let api = SourceServer::start();
    api.answer_png("PNGBYTES");
    let url = api.url("/pic.png");
    let config = json!({"version": 1, "small": {"type": "vstack", "children": [
        {"type": "image", "url": url}
    ]}});
    app.ok(
        "set_widget_config",
        json!({ "widgetId": "prefetch-ok", "config": config, "skipReload": true }),
    );
    assert!(api.pending().is_empty(), "fetched on the command path");
    let img = image_of(&app, "prefetch-ok");
    assert_eq!(img["url"], json!(url));
    assert!(img.get("data").is_none(), "{img}");
    app.drain_events();

    run_due(app.app.handle());
    assert_eq!(api.next().path, "/pic.png");
    let push = app
        .wait_event("widget-config-push", STUCK, |p| {
            p["widgetId"] == "prefetch-ok"
                && p["config"]["small"]["children"][0]["data"].is_string()
        })
        .expect("no config push with the fetched image");
    let img = image_of(&app, "prefetch-ok");
    assert_eq!(img, push["config"]["small"]["children"][0]);
    assert_eq!(img["url"], json!(url));
    assert_eq!(img["data"], json!("data:image/png;base64,UE5HQllURVM="));
    assert!(api.pending().is_empty(), "one fetch per URL");
}

/// Given a config A with an image whose fetch is queued,
/// When the app sets a newer config B (no image) before the fetch lands,
/// Then the landed image does not bring A back: B stays stored, and the URL is fetched once.
#[test]
fn a_newer_config_is_not_overwritten_by_the_landed_image() {
    let app = App::clean();
    let logs = subscribe();
    let api = SourceServer::start();
    api.answer_png("PNGBYTES");
    let url = api.url("/late.png");
    let a = json!({"version": 1, "small": {"type": "vstack", "children": [
        {"type": "image", "url": url}, {"type": "text", "content": "A"}
    ]}});
    let b = json!({"version": 1, "small": {"type": "text", "content": "B"}});
    for config in [&a, &b] {
        app.ok(
            "set_widget_config",
            json!({ "widgetId": "prefetch-race", "config": config, "skipReload": true }),
        );
    }
    assert!(api.pending().is_empty(), "fetched on the command path");

    run_due(app.app.handle());
    assert_eq!(api.next().path, "/late.png");
    let line = landed(&logs, &url);
    assert!(line.contains("0 re-applied"), "{line}");
    let stored = app.ok("get_widget_config", json!({ "widgetId": "prefetch-race" }));
    assert_eq!(stored["small"]["type"], "text", "{stored}");
    assert_eq!(stored["small"]["content"], "B", "{stored}");
    assert!(api.pending().is_empty(), "one fetch per URL");
}

/// Given images the host must not fetch (a non-http URL; an image whose `data` is set),
/// When the app sets the config,
/// Then both are stored as sent.
#[test]
fn non_http_and_filled_images_are_left_alone() {
    let app = App::new();
    let config = json!({"version": 1,
        "small": {"type": "image", "url": "data:image/png;base64,QQ==", "size": 16},
        "medium": {"type": "image", "url": "https://example.invalid/a.png",
                   "data": "data:image/png;base64,QQ=="}});
    app.ok(
        "set_widget_config",
        json!({ "widgetId": "prefetch-skip", "config": config, "skipReload": true }),
    );
    let cfg = app.ok("get_widget_config", json!({ "widgetId": "prefetch-skip" }));
    assert_eq!(cfg["small"]["url"], json!("data:image/png;base64,QQ=="));
    assert!(cfg["small"].get("data").is_none(), "{cfg}");
    assert_eq!(cfg["medium"]["url"], json!("https://example.invalid/a.png"));
    assert_eq!(cfg["medium"]["data"], json!("data:image/png;base64,QQ=="));
}
