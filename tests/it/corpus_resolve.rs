//! Corpus: the shared resolve fixtures (`tests/fixtures/resolve/*.json`). The Swift, Kotlin
//! and TypeScript ports run the same files; each case is `config` + `ctx` -> `expected`
//! (plus `nextChangeMs` and `source` when given).

use serde_json::{json, Map, Value};
use std::path::PathBuf;
use tauri_plugin_widgets::resolve::{
    merge_data, next_change_ms, resolve, source_request, ResolveContext,
};

/// Fixture format v2: whether this port runs a case. `platforms` lists the ports that
/// run it (all when absent); `skip: {port: reason}` skips one with a reason.
/// `Err` when the port neither runs it nor has a reason.
fn fixture_runs(case: &Value, port: &str) -> Result<bool, String> {
    let reason = case
        .get("skip")
        .and_then(|s| s.get(port))
        .and_then(Value::as_str)
        .filter(|r| !r.trim().is_empty());
    if reason.is_some() {
        return Ok(false);
    }
    match case.get("platforms").and_then(Value::as_array) {
        None => Ok(true),
        Some(p) if p.iter().any(|x| x == port) => Ok(true),
        Some(_) => Err(format!("not in `platforms` and no `skip.{port}` reason")),
    }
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
        fixture_runs(
            &json!({"platforms": ["ts"], "skip": {"rust": "n/a"}}),
            "rust"
        ),
        Ok(false)
    );
    assert!(fixture_runs(&json!({"platforms": ["ts"]}), "rust").is_err());
    assert!(fixture_runs(&json!({"platforms": ["ts"], "skip": {"rust": " "}}), "rust").is_err());
    assert_eq!(
        fixture_runs(&json!({"skip": {"swift": "x"}}), "rust"),
        Ok(true)
    );
}

/// Every fixture is either run (and matches) or skipped with a reason.
#[test]
fn fixtures_match() {
    let dir = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/resolve");
    let mut files: Vec<PathBuf> = std::fs::read_dir(&dir)
        .unwrap()
        .map(|e| e.unwrap().path())
        .filter(|p| p.extension().and_then(|e| e.to_str()) == Some("json"))
        .collect();
    files.sort();
    let (mut ran, mut skipped, mut unaccounted) = (Vec::new(), Vec::new(), Vec::new());
    for path in &files {
        let name = path.file_name().unwrap().to_string_lossy().to_string();
        let case: Value = serde_json::from_str(&std::fs::read_to_string(path).unwrap())
            .unwrap_or_else(|e| panic!("{}: {e}", path.display()));
        match fixture_runs(&case, "rust") {
            Ok(true) => {}
            Ok(false) => {
                skipped.push(name);
                continue;
            }
            Err(e) => {
                unaccounted.push(format!("{name}: {e}"));
                continue;
            }
        }
        let c = &case["ctx"];
        let config = &case["config"];
        let data = merge_data([config.get("data"), c.get("data")]);
        let state = merge_data([config.get("state"), c.get("state")]);
        let rc = ResolveContext {
            now_ms: c["nowMs"].as_u64().unwrap(),
            locale: c["locale"].as_str().unwrap_or(""),
            instance: c.get("instance").and_then(Value::as_str),
            data: data.as_ref(),
            state: state.as_ref(),
            env: c.get("env"),
        };
        assert_eq!(resolve(config, &rc), case["expected"], "{}", path.display());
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
        ran.push(name);
    }
    // Executed-case manifest (`cargo test -- --nocapture` shows it).
    println!("resolve fixtures ran: {}", ran.join(", "));
    println!("resolve fixtures skipped: {}", skipped.join(", "));
    assert!(
        unaccounted.is_empty(),
        "fixtures neither run nor skipped with a reason: {unaccounted:?}"
    );
    assert_eq!(ran.len() + skipped.len(), files.len());
    assert!(
        ran.len() >= 5,
        "expected resolve fixtures, ran {}",
        ran.len()
    );
}
