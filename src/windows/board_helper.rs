//! The app exe as the Widgets Board provider's helper. With the app closed the provider
//! starts `app.exe --tauri-widgets-board` (path from [`crate::board::HOST_KEY`]) and writes
//! one request on stdin:
//! - `{"op":"tap","key","instance","verb","payload","set"}`: a `set` tap ([`crate::board::tap`]);
//! - `{"op":"render","key"}`: the card of now ([`crate::board::card`]: next entry, timer tick).
//!
//! The helper runs it under the store lock and exits before any Tauri code runs: exit 0
//! done, 1 failed, 2 bad request. The provider pushes the card when the store file changes.

use crate::desktop::store::{windows_store_path, windows_store_rmw};
use serde_json::Value;

/// The argument the provider starts the app with.
pub const ARG: &str = "--tauri-widgets-board";

/// Called first in the plugin's `init()`: with [`ARG`], run the request and exit.
pub(crate) fn run_if_requested() {
    if std::env::args().nth(1).as_deref() != Some(ARG) {
        return;
    }
    let mut input = String::new();
    let code = match std::io::Read::read_to_string(&mut std::io::stdin(), &mut input) {
        Ok(_) => match serde_json::from_str::<Value>(&input) {
            Ok(req) => run(&req),
            Err(_) => 2,
        },
        Err(_) => 2,
    };
    std::process::exit(code);
}

fn run(req: &Value) -> i32 {
    let key = req["key"].as_str().unwrap_or_default();
    if key.is_empty() {
        return 2;
    }
    let tap = match req["op"].as_str() {
        Some("render") => None,
        Some("tap") => Some(crate::board::BoardTap {
            key: key.into(),
            instance: req["instance"].as_str().unwrap_or_default().into(),
            verb: req["verb"].as_str().unwrap_or_default().into(),
            payload: req.get("payload").filter(|p| !p.is_null()).cloned(),
            set: req["set"].as_object().cloned().unwrap_or_default(),
        }),
        _ => return 2,
    };
    let Ok(Some(path)) = windows_store_path(None) else {
        return 1;
    };
    let locale = crate::desktop::windows_locale();
    let now = crate::store::now_ms();
    let mut applied = false;
    let done = windows_store_rmw(&path, |map| {
        let images = serde_json::from_str::<Value>(
            crate::store::read_value(map, crate::board::HOST_KEY)
                .as_deref()
                .unwrap_or("{}"),
        )
        .ok()
        .and_then(|h| h["images"].as_str().map(String::from))
        .map(|dir| crate::images::ImageStore::new(dir, 0));
        let delta = match &tap {
            Some(t) => crate::board::tap(map, t, now, &locale, images.as_ref()),
            None => crate::board::card(map, key, now, &locale, images.as_ref()),
        };
        applied = delta.is_some();
        delta
            .unwrap_or_default()
            .into_iter()
            .filter(|(k, v)| map.get(k) != v.as_ref())
            .collect()
    });
    match done {
        // No stored config under `key` (a bundled card): the provider queues the tap itself.
        Ok(()) if !applied => 1,
        Ok(()) => 0,
        Err(e) => {
            eprintln!("tauri-widgets-board: {e}");
            1
        }
    }
}

/// Host start: tell the provider where the helper is (this exe) and where store images
/// live, written only when it changed.
pub(crate) fn publish_host(images_dir: Option<std::path::PathBuf>) {
    let Ok(exe) = std::env::current_exe() else {
        return;
    };
    let Ok(Some(path)) = windows_store_path(None) else {
        return;
    };
    let host = serde_json::json!({
        "exe": exe,
        "images": images_dir.map(|d| d.join(crate::images::DIR_NAME)),
    })
    .to_string();
    let _ = windows_store_rmw(&path, |map| {
        if crate::store::read_value(map, crate::board::HOST_KEY).as_deref() == Some(host.as_str()) {
            Vec::new()
        } else {
            vec![(
                crate::board::HOST_KEY.into(),
                Some(crate::store::StoredValue::small(&host)),
            )]
        }
    });
}
