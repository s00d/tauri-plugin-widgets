//! Corpus: controls (ADR 0010). `tests/fixtures/controls/*.json` — `config` + `ctx` →
//! what the control shows (`resolve_control`), the files the TypeScript, Swift and Kotlin
//! ports run too; `tests/fixtures/controls/manifest/*.json` — a manifest → its error kind or
//! its per-platform warnings, the files the CLI's `validate` runs too.

use serde_json::{json, Value};
use std::path::PathBuf;
use tauri_plugin_widgets::capabilities::{surface_warnings, WidgetPlatform};
use tauri_plugin_widgets::models::ControlsManifest;
use tauri_plugin_widgets::resolve::{merge_data, resolve_control, ResolveContext};

const PORTS: [&str; 4] = ["rust", "ts", "swift", "kotlin"];

fn files(dir: &str) -> Vec<PathBuf> {
    let root = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("tests/fixtures/controls")
        .join(dir);
    let mut out: Vec<PathBuf> = std::fs::read_dir(&root)
        .unwrap()
        .map(|e| e.unwrap().path())
        .filter(|p| p.extension().and_then(|e| e.to_str()) == Some("json"))
        .collect();
    out.sort();
    assert!(!out.is_empty(), "no fixtures in {}", root.display());
    out
}

fn read(p: &PathBuf) -> Value {
    serde_json::from_str(&std::fs::read_to_string(p).unwrap())
        .unwrap_or_else(|e| panic!("{}: {e}", p.display()))
}

/// Given each display fixture, when the control resolves with the fixture's context (data
/// and state merged over the control's own, as a renderer does), then title, value, symbol,
/// toggle state and tint are the expected ones.
#[test]
fn display_fixtures_match() {
    let mut ran = 0;
    for path in files("") {
        let case = read(&path);
        if let Some(p) = case.get("platforms") {
            let names: Vec<&str> = p
                .as_array()
                .unwrap()
                .iter()
                .filter_map(Value::as_str)
                .collect();
            assert!(
                names.iter().all(|n| PORTS.contains(n)),
                "{}: bad platforms",
                path.display()
            );
            if !names.contains(&"rust") {
                continue;
            }
        }
        let (config, c) = (&case["config"], &case["ctx"]);
        let data = merge_data([config.get("data"), c.get("data")]);
        let state = merge_data([config.get("state"), c.get("state")]);
        let ctx = ResolveContext {
            now_ms: 0,
            locale: c["locale"].as_str().unwrap_or(""),
            instance: c.get("instance").and_then(Value::as_str),
            data: data.as_ref(),
            state: state.as_ref(),
            env: c.get("env"),
            is_preview: false,
        };
        let got = serde_json::to_value(resolve_control(config, &ctx)).unwrap();
        assert_eq!(got, case["expected"], "{}", path.display());
        ran += 1;
    }
    assert!(ran > 0);
}

/// Given each manifest fixture, when it is validated and checked for platform limits, then
/// an invalid one fails with the expected error kind and a valid one warns exactly the
/// expected (platform, slot) pairs.
#[test]
fn manifest_fixtures_match() {
    for path in files("manifest") {
        let case = read(&path);
        let manifest: ControlsManifest = serde_json::from_value(case["manifest"].clone())
            .unwrap_or_else(|e| panic!("{}: {e}", path.display()));
        match (manifest.validate(), case.get("error")) {
            (Err(e), Some(kind)) => assert_eq!(e.kind(), kind, "{}", path.display()),
            (Ok(()), None) => {
                let got: Vec<Value> = surface_warnings(
                    &manifest.controls,
                    &manifest.quick_actions,
                    &WidgetPlatform::all(),
                )
                .into_iter()
                .map(|w| json!({"platform": w.platform.as_str(), "slot": w.element}))
                .collect();
                assert_eq!(Value::Array(got), case["warnings"], "{}", path.display());
            }
            (got, want) => panic!("{}: got {got:?}, want error {want:?}", path.display()),
        }
    }
}

/// Given the placed controls an Apple host reads (`ControlCenter.currentControls()` as
/// `[{key, kind, token?}]`, `key` = `ControlInfo.id`) and the extension's placement record
/// (`control_placements`: key → instance, written where the configuration intent decodes),
/// when they are mapped for `getActiveControls` / `getControlPushTokens`, then only
/// `<bundle>.control.<id>` kinds count (ids may contain dots; so may the bundle id, even a
/// `.control.` segment: the id follows the last one), each placement gets the instance
/// recorded for its key (two placements of one control, two instances), tokens are kept per
/// placement, and broken JSON is no controls / no instances.
#[test]
fn placed_control_kinds_map_to_ids() {
    use tauri_plugin_widgets::surfaces::{placed_controls, ActiveControl, ControlPushToken};
    let json = r#"[{"key":"k1","kind":"com.x.app.widget.control.lights","token":"00ab"},
                  {"key":"k2","kind":"com.x.app.widget.control.a.b"},
                  {"key":"k3","kind":"com.x.app.widget.control.door","token":"cd"},
                  {"key":"k4","kind":"com.x.app.widget.control.door"},
                  {"key":"k5","kind":"com.x.app.widget.weather","token":"ff"},
                  {"key":"k6","kind":"com.x.app.widget.control."},
                  {"key":"k7","kind":"com.control.app.widget.control.fan"}]"#;
    let record = r#"{"k3":"garage-1","k4":"garage-2","gone":"x"}"#;
    let (active, tokens) = placed_controls(json, Some(record));
    let at = |id: &str, instance: Option<&str>| ActiveControl {
        id: id.into(),
        instance: instance.map(Into::into),
    };
    assert_eq!(
        active,
        [
            at("lights", None),
            at("a.b", None),
            at("door", Some("garage-1")),
            at("door", Some("garage-2")),
            at("fan", None)
        ]
    );
    assert_eq!(
        tokens,
        [
            ControlPushToken {
                id: "lights".into(),
                instance: None,
                token: "00ab".into()
            },
            ControlPushToken {
                id: "door".into(),
                instance: Some("garage-1".into()),
                token: "cd".into()
            }
        ]
    );
    assert_eq!(placed_controls(json, None).0[2], at("door", None));
    assert_eq!(
        placed_controls(json, Some("not json")).0[3],
        at("door", None)
    );
    assert_eq!(placed_controls("not json", Some(record)), (vec![], vec![]));
}
