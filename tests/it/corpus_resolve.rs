//! Corpus: the shared resolve fixtures (`tests/fixtures/resolve/*.json`) and the parsing
//! fixtures (`tests/fixtures/parsing/*.json`: bad values -> the documented default). The
//! Swift, Kotlin and TypeScript ports run the same files; each case is `config` + `ctx` ->
//! `expected` (plus `nextChangeMs` and `source` when given).

use serde_json::{json, Map, Value};
use std::path::{Path, PathBuf};
use tauri_plugin_widgets::models::{
    resolve_activity_with, ActivityContent, WidgetConfig, WidgetElement,
};
use tauri_plugin_widgets::resolve::{
    fill_tap, merge_data, next_change_ms, resolve, source_request, ResolveContext,
};

/// Port names a fixture's `platforms` may list.
const PORTS: [&str; 4] = ["rust", "ts", "swift", "kotlin"];

/// Fixture format v3: `platforms` lists the ports that run a case (all four when absent).
/// `Err` for an unknown port name, an empty list or the old `skip` field.
fn fixture_runs(case: &Value, port: &str) -> Result<bool, String> {
    if case.get("skip").is_some() {
        return Err("`skip` is gone: list the ports in `platforms`".into());
    }
    let Some(p) = case.get("platforms") else {
        return Ok(true);
    };
    let names: Vec<&str> = p
        .as_array()
        .map(|a| a.iter().filter_map(Value::as_str).collect())
        .unwrap_or_default();
    if names.is_empty() || names.len() != p.as_array().map_or(0, Vec::len) {
        return Err(format!("`platforms` must be a non-empty list of {PORTS:?}"));
    }
    if let Some(bad) = names.iter().find(|n| !PORTS.contains(n)) {
        return Err(format!("unknown port `{bad}` in `platforms`"));
    }
    Ok(names.contains(&port))
}

/// The selection rules every port applies to a fixture before running it.
#[test]
fn fixture_selection_rules() {
    assert_eq!(fixture_runs(&json!({}), "rust"), Ok(true));
    assert_eq!(
        fixture_runs(&json!({"platforms": ["rust"]}), "rust"),
        Ok(true)
    );
    assert_eq!(
        fixture_runs(&json!({"platforms": ["ts"]}), "rust"),
        Ok(false)
    );
    assert!(fixture_runs(&json!({"platforms": []}), "rust").is_err());
    assert!(fixture_runs(&json!({"platforms": ["kt"]}), "rust").is_err());
    assert!(fixture_runs(&json!({"platforms": "rust"}), "rust").is_err());
    assert!(fixture_runs(&json!({"skip": {"rust": "n/a"}}), "rust").is_err());
}

fn run_case(path: &Path, case: &Value) {
    check_case(path, case, &case["config"], "raw");
    // The store gate (`set_widget_config` takes a typed `WidgetConfig`) accepts every
    // fixture, and what it stores resolves the same (ADR 0001: bad values -> defaults).
    let typed: WidgetConfig = serde_json::from_value(case["config"].clone())
        .unwrap_or_else(|e| panic!("{}: typed gate rejects it: {e}", path.display()));
    let stored = serde_json::to_value(&typed).unwrap();
    check_case(path, case, &stored, "typed gate");
}

/// Each family root read and written back by the typed [`WidgetElement`].
fn typed_layouts(mut out: Value) -> Value {
    for (_, v) in out.as_object_mut().into_iter().flatten() {
        if let Ok(el) = serde_json::from_value::<WidgetElement>(v.clone()) {
            *v = serde_json::to_value(el).unwrap();
        }
    }
    out
}

fn check_case(path: &Path, case: &Value, config: &Value, label: &str) {
    let path = &path.with_extension(format!("json ({label})"));
    let c = &case["ctx"];
    let data = merge_data([config.get("data"), c.get("data")]);
    let state = merge_data([config.get("state"), c.get("state")]);
    let rc = ResolveContext {
        now_ms: c["nowMs"].as_u64().unwrap(),
        locale: c["locale"].as_str().unwrap_or(""),
        instance: c.get("instance").and_then(Value::as_str),
        data: data.as_ref(),
        state: state.as_ref(),
        env: c.get("env"),
        is_preview: c["isPreview"] == true,
    };
    let (got, want) = (resolve(config, &rc), case["expected"].clone());
    // Typed models write their defaults (`total: 1`) into what they store; compare both
    // sides as the typed model reads them.
    let (got, want) = if label == "raw" {
        (got, want)
    } else {
        (typed_layouts(got), typed_layouts(want))
    };
    assert_eq!(got, want, "{}", path.display());
    let next = next_change_ms(config, rc.now_ms);
    assert_eq!(
        next.map(Value::from).unwrap_or(Value::Null),
        case.get("nextChangeMs").cloned().unwrap_or(Value::Null),
        "{} nextChangeMs",
        path.display()
    );
    if let Some(want) = case.get("source") {
        let got = source_request(config, &rc).map(|s| {
            json!({
                "url": s.url, "method": s.method, "body": s.body,
                "refreshMinutes": s.refresh_minutes,
                "headers": s.headers.into_iter()
                    .map(|(k, v)| (k, Value::String(v))).collect::<Map<_, _>>(),
            })
        });
        assert_eq!(
            got.unwrap_or(Value::Null),
            *want,
            "{} source",
            path.display()
        );
    }
}

/// Runs every fixture of `tests/fixtures/<dir>` that lists `rust`; fails on a bad
/// `platforms`, and when the count run differs from the count listing this port.
fn run_dir(dir: &str, run: fn(&Path, &Value)) {
    let root = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("tests/fixtures")
        .join(dir);
    let mut files: Vec<PathBuf> = std::fs::read_dir(&root)
        .unwrap()
        .map(|e| e.unwrap().path())
        .filter(|p| p.extension().and_then(|e| e.to_str()) == Some("json"))
        .collect();
    files.sort();
    let (mut listed, mut ran, mut bad) = (0, Vec::new(), Vec::new());
    for path in &files {
        let name = path.file_name().unwrap().to_string_lossy().to_string();
        let case: Value = serde_json::from_str(&std::fs::read_to_string(path).unwrap())
            .unwrap_or_else(|e| panic!("{}: {e}", path.display()));
        match fixture_runs(&case, "rust") {
            Ok(true) => listed += 1,
            Ok(false) => continue,
            Err(e) => {
                bad.push(format!("{name}: {e}"));
                continue;
            }
        }
        run(path, &case);
        ran.push(name);
    }
    println!(
        "{dir} fixtures ran (rust): {} of {}",
        ran.len(),
        files.len()
    );
    assert!(bad.is_empty(), "bad `platforms`: {bad:?}");
    assert_eq!(
        ran.len(),
        listed,
        "{dir}: fixtures listing rust were not run"
    );
    assert!(!ran.is_empty(), "no {dir} fixtures ran");
}

/// Given the shared resolve fixtures, when each resolves, then output, next change and
/// source match the expected JSON of every port.
#[test]
fn fixtures_match() {
    run_dir("resolve", run_case);
}

/// Given configs with invalid, out-of-range or wrong-type values, when each resolves, then
/// every port falls back to the same documented default.
#[test]
fn parsing_fixtures_match() {
    run_dir("parsing", run_case);
}

/// Given a widget drawn once (`tests/fixtures/tap/`), when keys are tapped several times
/// before it redraws, then each tap fills `{{state.…}}` from the state the earlier taps
/// left ([`fill_tap`]), as every port's tap path does.
#[test]
fn tap_fixtures_match() {
    run_dir("tap", run_tap_case);
}

fn run_tap_case(path: &Path, case: &Value) {
    let c = &case["ctx"];
    let config = &case["config"];
    // The stored layer (`ctx.state`) over the config's defaults, as the host store: a `null`
    // removes the key from the layer and the default shows again.
    let mut layer = c.get("state").cloned().unwrap_or(json!({}));
    let merged =
        |layer: &Value| merge_data([config.get("state"), Some(layer)]).unwrap_or(json!({}));
    let state = merged(&layer);
    let rc = ResolveContext {
        now_ms: c["nowMs"].as_u64().unwrap(),
        locale: c["locale"].as_str().unwrap_or(""),
        state: Some(&state),
        ..Default::default()
    };
    let drawn = resolve(config, &rc);
    let mut actions = Vec::new();
    for ptr in case["taps"].as_array().unwrap() {
        let el = drawn.pointer(ptr.as_str().unwrap()).unwrap();
        let state = merged(&layer);
        let tap = fill_tap(el, Some(&state));
        if let Some(a) = tap.get("action") {
            actions.push(
                json!({"action": a, "payload": tap.get("payload").cloned().unwrap_or(Value::Null)}),
            );
        }
        if let Some(set) = tap.get("set").and_then(Value::as_object) {
            tauri_plugin_widgets::store::apply_state_patch(
                layer.as_object_mut().unwrap(),
                state.as_object().unwrap(),
                set,
            );
        }
    }
    assert_eq!(
        Value::Array(actions),
        case["expectedActions"],
        "{} actions",
        path.display()
    );
    assert_eq!(
        merged(&layer),
        case["expectedState"],
        "{} state",
        path.display()
    );
}

/// Given configs with and without `extraLarge` (`tests/fixtures/sizes/`), when a card is
/// picked for each size, then `extraLarge` falls back to `large` and the other sizes reach
/// `extraLarge` only last, as in the Swift, Kotlin and TypeScript renderers.
#[test]
fn size_fixtures_match() {
    run_dir("sizes", |path, file| {
        for (i, c) in file["cases"].as_array().unwrap().iter().enumerate() {
            let cfg: WidgetConfig = serde_json::from_value(c["config"].clone()).unwrap();
            let size = c["size"].as_str().unwrap();
            let got = tauri_plugin_widgets::adaptive_card::pick_layout(&cfg, size)
                .map(|el| serde_json::to_value(el).unwrap()["content"].clone());
            assert_eq!(
                got,
                Some(c["expected"].clone()),
                "{} case {i} ({size})",
                path.display()
            );
        }
    });
}

/// Given stored activity templates (`tests/fixtures/activity/`), when a request names one,
/// then the template resolves in its own scope (strings, templates, root `when`) and the
/// request's own fields win, as in the Swift and Kotlin ports.
#[test]
fn activity_fixtures_match() {
    run_dir("activity", run_activity_case);
}

fn run_activity_case(path: &Path, case: &Value) {
    let content: ActivityContent = serde_json::from_value(case["content"].clone()).unwrap();
    let template = case["template"].to_string();
    let got =
        resolve_activity_with(content, |_| Some(template.clone()), &Default::default()).unwrap();
    assert_eq!(
        serde_json::to_value(got).unwrap(),
        case["expected"],
        "{}",
        path.display()
    );
}
