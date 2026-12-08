//! Story: the app preloads images over IPC, the desktop renderer reads them through the
//! plugin's `widgetview` protocol, the app clears them (ADR 0008 §3).
#![cfg(not(any(target_os = "android", target_os = "ios")))]

use crate::common::*;

use base64::Engine as _;
use tauri::http::Uri;
use tauri::Manager;

/// A 1×1 PNG.
const PNG: &str =
    "iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAYAAAAfFcSJAAAADUlEQVR42mP8z8BQDwAEhQGAhKmMIQAAAABJRU5ErkJggg==";

fn png_bytes() -> Vec<u8> {
    base64::engine::general_purpose::STANDARD
        .decode(PNG)
        .unwrap()
}

/// `widgetview://localhost/images/<key>[?group=…]` through the protocol handler: status,
/// content type, body.
fn get(app: &App, path: &str) -> (u16, Option<String>, Vec<u8>) {
    let uri: Uri = format!("widgetview://localhost{path}").parse().unwrap();
    let r = app.widget().image_response(&uri);
    let ct = r
        .headers()
        .get("content-type")
        .map(|v| v.to_str().unwrap().to_string());
    (r.status().as_u16(), ct, r.into_body())
}

/// Where the store lives: next to the App Group data file on macOS (the extension reads
/// it there), `<app data>/widget-images` elsewhere.
fn store_dir(app: &App) -> std::path::PathBuf {
    if cfg!(target_os = "macos") {
        sandbox().join("group/widget-images")
    } else {
        app.app.path().app_data_dir().unwrap().join("widget-images")
    }
}

/// Local HTTP server answering one request with `body`; returns the URL.
fn serve_once(body: Vec<u8>, content_type: &'static str) -> String {
    use std::io::{Read as _, Write as _};
    let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let port = listener.local_addr().unwrap().port();
    std::thread::spawn(move || {
        let (mut s, _) = listener.accept().unwrap();
        let mut req = Vec::new();
        let mut buf = [0u8; 1024];
        while !req.windows(4).any(|w| w == b"\r\n\r\n") {
            match s.read(&mut buf) {
                Ok(0) | Err(_) => break,
                Ok(k) => req.extend_from_slice(&buf[..k]),
            }
        }
        let head = format!(
            "HTTP/1.1 200 OK\r\nContent-Type: {content_type}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
            body.len()
        );
        let _ = s.write_all(head.as_bytes());
        let _ = s.write_all(&body);
    });
    format!("http://127.0.0.1:{port}/cover.png")
}

/// Given a fresh app,
/// When it preloads a base64 PNG under `Logo`, a downloaded PNG, a PNG served as `text/html`,
/// an SVG, a non-image and
/// two sources at once,
/// Then each item answers its size or its error kind, the files sit in the platform's store
/// folder under lowercase keys, the renderer's `/images/<key>` serves them in any key case
/// with their type (404 for unknown keys, invalid keys and foreign groups), an invalid key
/// rejects a whole call, and clearing one key and then all removes them.
#[test]
fn preload_read_clear() {
    let app = App::clean();
    let mut items = vec![
        json!({"key": "Logo", "data": format!("data:image/png;base64,{PNG}")}),
        json!({"key": "junk", "data": base64::engine::general_purpose::STANDARD.encode(b"<html>")}),
        json!({"key": "two", "data": PNG, "url": "https://example.invalid/x.png"}),
    ];
    if cfg!(feature = "image-prefetch") {
        items.push(json!({"key": "cover", "url": serve_once(png_bytes(), "image/png")}));
        // Declared as a page: not read, whatever the body.
        items.push(
            json!({"key": "page", "url": serve_once(png_bytes(), "text/html; charset=utf-8")}),
        );
    }
    if cfg!(feature = "rasterize") {
        items.push(json!({"key": "icon", "svg":
            "<svg xmlns='http://www.w3.org/2000/svg' width='10' height='4'><rect width='10' height='4' fill='red'/></svg>"}));
    }
    let res = app.ok("preload_images", json!({"images": items}));
    let n = png_bytes().len();
    assert_eq!(res[0], json!({"key": "logo", "bytes": n}));
    assert_eq!(res[1], json!({"key": "junk", "error": "not-an-image"}));
    assert_eq!(res[2], json!({"key": "two", "error": "invalid-source"}));
    if cfg!(feature = "image-prefetch") {
        assert_eq!(res[3], json!({"key": "cover", "bytes": n}));
        assert_eq!(res[4], json!({"key": "page", "error": "not-an-image"}));
    }

    let dir = store_dir(&app);
    assert_eq!(std::fs::read(dir.join("logo")).unwrap(), png_bytes());
    assert_eq!(
        get(&app, "/images/logo"),
        (200, Some("image/png".into()), png_bytes())
    );
    assert_eq!(get(&app, "/images/LOGO").2, png_bytes(), "keys fold case");
    assert_eq!(
        get(&app, &format!("/images/logo?group={DEFAULT_GROUP}")).0,
        200
    );
    assert_eq!(get(&app, "/images/missing").0, 404);
    assert_eq!(get(&app, "/images/..%2Flogo").0, 404);
    assert_eq!(get(&app, "/images/logo?group=bad/group").0, 404);
    if cfg!(feature = "rasterize") {
        // 10×4 SVG → PNG at 3×: IHDR width / height.
        let (status, ct, body) = get(&app, "/images/icon");
        assert_eq!((status, ct.as_deref()), (200, Some("image/png")));
        let dim = |at: usize| u32::from_be_bytes(body[at..at + 4].try_into().unwrap());
        assert_eq!((dim(16), dim(20)), (30, 12));
    }

    let bad = app.call(
        "preload_images",
        json!({"images": [{"key": "ok", "data": PNG}, {"key": "../x", "data": PNG}]}),
    );
    assert!(bad.is_err(), "an invalid key rejects the call");
    assert_eq!(get(&app, "/images/ok").0, 404, "nothing of it was written");
    assert!(app.call("clear_images", json!({"keys": ["a b"]})).is_err());

    assert_eq!(
        app.ok("clear_images", json!({"keys": ["LOGO", "missing"]})),
        1
    );
    assert_eq!(get(&app, "/images/logo").0, 404);
    let left =
        usize::from(cfg!(feature = "image-prefetch")) + usize::from(cfg!(feature = "rasterize"));
    assert_eq!(app.ok("clear_images", json!({})), left);
    let names: Vec<String> = std::fs::read_dir(&dir)
        .unwrap()
        .map(|e| e.unwrap().file_name().to_string_lossy().into_owned())
        .filter(|n| !n.starts_with('.'))
        .collect();
    assert!(names.is_empty(), "{names:?}");
}

/// Given a fresh app,
/// When it preloads or clears images, with and without `skipReload`,
/// Then each call that changed the store reloads the widgets once (`widget-reload`, like
/// `setWidgetData`), `skipReload` keeps them as they are, and a call that wrote or removed
/// nothing reloads nothing.
#[test]
fn store_changes_reload_widgets_unless_skipped() {
    let app = App::clean();
    let reloads = || {
        app.drain_events()
            .iter()
            .filter(|e| e.name == "widget-reload")
            .count()
    };
    reloads();
    let png = json!([{"key": "a", "data": PNG}]);
    app.ok("preload_images", json!({"images": png}));
    assert_eq!(reloads(), 1, "a write reloads");
    assert_eq!(
        get(&app, &format!("/images/a?group={DEFAULT_GROUP}&v=2")).0,
        200,
        "the renderer's reload counter is ignored"
    );
    app.ok("preload_images", json!({"images": png, "skipReload": true}));
    assert_eq!(reloads(), 0, "skipReload");
    app.ok(
        "preload_images",
        json!({"images": [{"key": "b", "data": "AAAA"}]}),
    );
    assert_eq!(reloads(), 0, "nothing written");
    assert_eq!(
        app.ok("clear_images", json!({"keys": ["a"], "skipReload": true})),
        1
    );
    assert_eq!(reloads(), 0, "skipReload on clear");
    app.ok("preload_images", json!({"images": png, "skipReload": true}));
    assert_eq!(app.ok("clear_images", json!({"keys": ["a"]})), 1);
    assert_eq!(reloads(), 1, "a removal reloads");
    assert_eq!(app.ok("clear_images", json!({})), 0);
    assert_eq!(reloads(), 0, "nothing removed");
}
