//! Corpus: every config fixture under `tests/fixtures/*/` normalizes for the platforms
//! without a native renderer (no panics).

use std::fs;
use std::path::PathBuf;
use tauri_plugin_widgets::capabilities::WidgetPlatform;
use tauri_plugin_widgets::models::WidgetConfig;
use tauri_plugin_widgets::normalize::normalize;

#[test]
fn fixtures_normalize_without_panic() {
    let root = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures");
    let mut n = 0;
    for entry in fs::read_dir(&root).unwrap() {
        let entry = entry.unwrap();
        if !entry.path().is_dir() {
            continue;
        }
        for f in fs::read_dir(entry.path()).unwrap() {
            let f = f.unwrap().path();
            if f.extension().and_then(|e| e.to_str()) != Some("json") {
                continue;
            }
            let raw = fs::read_to_string(&f).unwrap();
            let Ok(cfg) = serde_json::from_str::<WidgetConfig>(&raw) else {
                continue; // event before/after blobs etc.
            };
            let _ = normalize(&cfg, WidgetPlatform::Desktop);
            let _ = normalize(&cfg, WidgetPlatform::Windows);
            n += 1;
        }
    }
    assert!(n > 10, "expected to normalize many fixtures, got {n}");
}

/// `tests/fixtures/validate/secret-*.json` (ADR 0008 §4, shared with the CLI validator,
/// Swift and Kotlin): the validator's error kind, and what the fetcher sends — the filled
/// `{url, headers}`, nothing, `secret-missing` or `secret-host-not-allowed` (the
/// fixture's `secretHosts` is the app's `plugins.widgets.secretHosts`). Through `set_widget_config` too: a
/// rejected config fails with the kind.
#[test]
fn secret_fixtures_validate_and_fill() {
    use serde_json::{json, Value};
    use tauri_plugin_widgets::normalize::{
        check_secret_refs, secret_ref_outside_headers, SECRET_OUTSIDE_HEADERS,
    };
    use tauri_plugin_widgets::resolve::ResolveContext;
    use tauri_plugin_widgets::secrets::{fill_source_request, Filled};

    let dir = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/validate");
    let mut n = 0;
    for f in fs::read_dir(&dir).unwrap() {
        let f = f.unwrap().path();
        let name = f.file_name().unwrap().to_string_lossy().into_owned();
        if !name.starts_with("secret-") {
            continue;
        }
        let fx: Value = serde_json::from_str(&fs::read_to_string(&f).unwrap()).unwrap();
        let config = &fx["config"];

        let kind = secret_ref_outside_headers(config).map(|_| SECRET_OUTSIDE_HEADERS);
        assert_eq!(kind, fx["validate"].as_str(), "{name}: validate");
        let typed: WidgetConfig = serde_json::from_value(config.clone()).unwrap();
        let checked = check_secret_refs(&typed).err().map(|e| e.to_string());
        assert_eq!(
            checked
                .as_deref()
                .map(|e| e.starts_with(SECRET_OUTSIDE_HEADERS)),
            kind.map(|_| true),
            "{name}: check_secret_refs {checked:?}"
        );

        let ctx_json = &fx["ctx"];
        let ctx = ResolveContext {
            locale: ctx_json["locale"].as_str().unwrap_or(""),
            instance: ctx_json["instance"].as_str(),
            env: ctx_json.get("env"),
            ..Default::default()
        };
        let secrets = fx["secrets"].as_object().unwrap();
        let hosts: Vec<String> =
            serde_json::from_value(fx["secretHosts"].clone()).unwrap_or_default();
        let got = match fill_source_request(config, &ctx, &hosts, |k| {
            secrets.get(k).and_then(Value::as_str).map(String::from)
        }) {
            Filled::Request { request, .. } => json!({
                "url": request.url,
                "headers": request
                    .headers
                    .into_iter()
                    .map(|(k, v)| (k, Value::String(v)))
                    .collect::<serde_json::Map<_, _>>(),
            }),
            Filled::NoRequest => Value::Null,
            Filled::SecretMissing => json!("secret-missing"),
            Filled::SecretHostNotAllowed => json!("secret-host-not-allowed"),
        };
        assert_eq!(got, fx["fetch"], "{name}: fetch");
        n += 1;
    }
    assert!(n >= 14, "secret fixtures read: {n}");
}
