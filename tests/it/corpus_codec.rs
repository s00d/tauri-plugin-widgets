//! Corpus: the one stored-value format (ADR 0015) over `tests/fixtures/codec/`, the
//! contract of every port (Rust, push crate, Swift `TauriCodec`, the iOS plugin's
//! `TauriPluginCodec`, Kotlin `WidgetCodec`, C# `WidgetCodec`).
//!
//! - `vectors.json`: the limits, then cases `{name, stored, store, activity, text}`; a case
//!   with `plain` (or `repeat`) is also what a writer packs, and Rust's pack is `stored` byte
//!   for byte (the push crate's too). `UPDATE_SNAPSHOTS=1` rewrites it from [`cases`].
//! - `by-*.json`: the same plains packed by each other port (its regen mode): the reference
//!   decoder here reads every one back.
//! - `example-stored.json`: three example configs as Rust stores them.
//! - `legacy-0.8.0/`, `mixed/`: store files as 0.8.0 wrote them, and during rollout.

use base64::Engine as _;
use serde_json::{json, Value};
use tauri_plugin_widgets::codec::{self, Unpacked};
use tauri_plugin_widgets::store::{parse_store_map, StoredValue};

const STORE_MAX: usize = 4 * 1024 * 1024;
const ACTIVITY_MAX: usize = 65536;

fn dir() -> std::path::PathBuf {
    std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/codec")
}

fn read(name: &str) -> Value {
    let raw = std::fs::read_to_string(dir().join(name)).unwrap_or_else(|e| panic!("{name}: {e}"));
    serde_json::from_str(raw.strip_prefix('\u{feff}').unwrap_or(&raw)).unwrap()
}

fn update() -> bool {
    std::env::var_os("UPDATE_SNAPSHOTS").is_some()
}

fn write(name: &str, v: &Value) {
    let path = dir().join(name);
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    std::fs::write(path, serde_json::to_string_pretty(v).unwrap() + "\n").unwrap();
}

/// Raw deflate + base64, the way a foreign writer (or a hand-made broken value) builds it.
fn z(bytes: &[u8]) -> String {
    base64::engine::general_purpose::STANDARD
        .encode(miniz_oxide::deflate::compress_to_vec(bytes, 9))
}

/// The text a case reads as: `text`, else `repeat.s` × `repeat.n`.
fn expected_text(case: &Value) -> Option<String> {
    if let Some(t) = case.get("text").and_then(Value::as_str) {
        return Some(t.to_owned());
    }
    let r = case.get("repeat")?;
    Some(r["s"].as_str()?.repeat(r["n"].as_u64()? as usize))
}

/// The written plain of a case (what every port packs): `plain` or `repeat`.
fn written_plain(case: &Value) -> Option<String> {
    match case.get("plain").and_then(Value::as_str) {
        Some(p) => Some(p.to_owned()),
        None => case.get("repeat").and_then(|_| expected_text(case)),
    }
}

/// Every case: what a writer packs, legacy plains, and broken envelopes.
fn cases() -> Vec<Value> {
    let pack = |name: &str, plain: &str, activity: &str| {
        json!({"name": name, "plain": plain, "stored": codec::pack(plain, STORE_MAX).unwrap(),
               "store": "inflated", "activity": activity, "text": plain})
    };
    let repeat = |name: &str, n: usize, store: &str, activity: &str| {
        let plain = "a".repeat(n);
        json!({"name": name, "repeat": {"s": "a", "n": n},
               "stored": format!("{{\"n\":{n},\"z\":\"{}\"}}", z(plain.as_bytes())),
               "store": store, "activity": activity})
    };
    let legacy = |name: &str, stored: &str| json!({"name": name, "stored": stored, "store": "plain", "activity": "plain", "text": stored});
    let broken = |name: &str, stored: String| json!({"name": name, "stored": stored, "store": "error", "activity": "error"});
    let tiny = codec::pack("{}", STORE_MAX).unwrap();
    let tiny_z = tiny
        .split("\"z\":\"")
        .nth(1)
        .unwrap()
        .trim_end_matches("\"}")
        .to_owned();
    vec![
        pack("empty", "", "inflated"),
        pack("tiny", "{}", "inflated"),
        pack("number", "12", "inflated"),
        pack("not json", "hello world", "inflated"),
        pack(
            "utf-8 multi-byte (n counts bytes)",
            "{\"t\":\"héllo ✓ 😀 привет\"}",
            "inflated",
        ),
        pack(
            "slash and \\u escapes",
            "{\"url\":\"https://a.b/c\",\"e\":\"\\u00e9\\n\\\"\"}",
            "inflated",
        ),
        pack(
            "envelope-shaped plain is stored as an envelope",
            "{\"n\":1,\"z\":\"x\"}",
            "inflated",
        ),
        pack(
            "a config",
            &json!({"version": 1, "small": {"type": "vstack", "children": (0..40).map(|i| json!({"type": "text", "content": format!("row {i} {{{{data.v{i}}}}}")})).collect::<Vec<_>>()}}).to_string(),
            "inflated",
        ),
        repeat("n at the activity cap", ACTIVITY_MAX, "inflated", "inflated"),
        repeat("n one over the activity cap", ACTIVITY_MAX + 1, "inflated", "error"),
        repeat("n at the store cap", STORE_MAX, "inflated", "error"),
        repeat("n one over the store cap", STORE_MAX + 1, "error", "error"),
        json!({"name": "key order and whitespace", "stored": format!(" {{ \"z\" : \"{tiny_z}\" , \"n\" : 2 }}"),
               "store": "inflated", "activity": "inflated", "text": "{}"}),
        json!({"name": "escaped slash in z", "stored": format!("{{\"n\":11,\"z\":\"{}\"}}", z(b"hello world").replace('/', "\\/")),
               "store": "inflated", "activity": "inflated", "text": "hello world"}),
        legacy("legacy config (0.8.0)", "{\"version\":1,\"small\":{\"type\":\"text\",\"content\":\"hi\"}}"),
        legacy("legacy nonce (0.8.0)", "42"),
        legacy("legacy empty (0.8.0)", ""),
        legacy("legacy not json (0.8.0)", "group.demo"),
        legacy("a third key is not an envelope", "{\"n\":2,\"z\":\"q1YCAA==\",\"x\":1}"),
        legacy("one key is not an envelope", "{\"n\":2}"),
        legacy("a cut-off envelope is not JSON", "{\"n\":2,\"z\":\"q1Y"),
        broken("z not base64", "{\"n\":2,\"z\":\"!!!!\"}".into()),
        broken("inflates longer than n", format!("{{\"n\":1,\"z\":\"{tiny_z}\"}}")),
        broken("inflates shorter than n", format!("{{\"n\":3,\"z\":\"{tiny_z}\"}}")),
        broken("n negative", format!("{{\"n\":-1,\"z\":\"{tiny_z}\"}}")),
        broken("n fractional", format!("{{\"n\":2.5,\"z\":\"{tiny_z}\"}}")),
        broken("n a string", format!("{{\"n\":\"2\",\"z\":\"{tiny_z}\"}}")),
        broken("n null", format!("{{\"n\":null,\"z\":\"{tiny_z}\"}}")),
        broken("z not a string", "{\"n\":2,\"z\":5}".into()),
        broken("not UTF-8", format!("{{\"n\":2,\"z\":\"{}\"}}", z(&[0xff, 0xfe]))),
        broken(
            "zlib header, not raw deflate",
            format!(
                "{{\"n\":11,\"z\":\"{}\"}}",
                base64::engine::general_purpose::STANDARD
                    .encode(miniz_oxide::deflate::compress_to_vec_zlib(b"hello world", 9))
            ),
        ),
    ]
}

fn outcome(u: &Unpacked<'_>) -> (&'static str, Option<String>) {
    match u {
        Unpacked::Plain(s) => ("plain", Some(s.to_string())),
        Unpacked::Inflated(s) => ("inflated", Some(s.clone())),
        Unpacked::Broken(_) => ("error", None),
    }
}

/// The vectors are Rust's (regen mode), every case decodes as listed under both caps, and
/// Rust packs every written plain to exactly `stored`.
#[test]
fn vectors_decode_as_listed() {
    let want = json!({
        "limits": {"maxStoredValueBytes": STORE_MAX, "maxInflatedBytes": ACTIVITY_MAX},
        "cases": cases(),
    });
    if update() {
        write("vectors.json", &want);
    }
    let v = read("vectors.json");
    assert_eq!(
        v, want,
        "UPDATE_SNAPSHOTS=1 rewrites tests/fixtures/codec/vectors.json"
    );
    assert_eq!(STORE_MAX, codec::MAX_STORED_VALUE_BYTES);
    assert_eq!(
        ACTIVITY_MAX,
        tauri_plugin_widgets::models::MAX_INFLATED_BYTES
    );
    for case in v["cases"].as_array().unwrap() {
        let name = case["name"].as_str().unwrap();
        let stored = case["stored"].as_str().unwrap();
        for (max, field) in [(STORE_MAX, "store"), (ACTIVITY_MAX, "activity")] {
            let (kind, text) = outcome(&codec::unpack(stored, max));
            assert_eq!(kind, case[field].as_str().unwrap(), "{name} ({field})");
            if kind != "error" {
                assert_eq!(text, expected_text(case), "{name} ({field})");
            }
        }
        if let Some(plain) = written_plain(case) {
            match codec::pack(&plain, STORE_MAX) {
                Ok(p) => assert_eq!(p, stored, "{name}: pack"),
                Err(_) => assert_eq!(case["store"], "error", "{name}: refused"),
            }
        }
    }
    // A writer refuses a value over the cap, it never truncates.
    assert!(StoredValue::encode(&"a".repeat(STORE_MAX + 1)).is_err());
    assert!(StoredValue::encode(&"a".repeat(STORE_MAX)).is_ok());
}

/// Every other port's encoder, read by the reference decoder: each `by-*.json` holds the
/// written plains of `vectors.json` packed by that port, and each reads back exactly.
#[test]
fn every_port_encoder_decodes_here() {
    let v = read("vectors.json");
    let plains: Vec<(String, String, String)> = v["cases"]
        .as_array()
        .unwrap()
        .iter()
        .filter_map(|c| {
            Some((
                c["name"].as_str()?.to_owned(),
                written_plain(c)?,
                c["store"].as_str()?.to_owned(),
            ))
        })
        .collect();
    for port in [
        "by-swift.json",
        "by-ios-plugin.json",
        "by-kotlin.json",
        "by-dotnet.json",
    ] {
        let by = read(port);
        let by = by.as_object().unwrap_or_else(|| panic!("{port}"));
        for (name, plain, store) in &plains {
            match by.get(name) {
                // A port refuses the over-cap value as Rust does.
                None => assert_eq!(store, "error", "{port}: {name} missing"),
                Some(stored) => {
                    let stored = stored.as_str().unwrap();
                    assert!(stored.starts_with("{\"n\":"), "{port}: {name}: {stored}");
                    assert_eq!(
                        outcome(&codec::unpack(stored, STORE_MAX)),
                        ("inflated", Some(plain.clone())),
                        "{port}: {name}"
                    );
                }
            }
        }
    }
}

/// Three example configs as Rust stores them: they read back to the resolve fixture's
/// config (the other ports read the same file).
#[test]
fn example_configs_read_back() {
    let names = ["crypto", "analog-clock", "weather"];
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/resolve");
    let config = |n: &str| -> Value {
        let raw = std::fs::read_to_string(root.join(format!("example-{n}.json"))).unwrap();
        serde_json::from_str::<Value>(&raw).unwrap()["config"].clone()
    };
    if update() {
        let out: serde_json::Map<String, Value> = names
            .iter()
            .map(|n| {
                let plain = config(n).to_string();
                (
                    n.to_string(),
                    json!(codec::pack(&plain, STORE_MAX).unwrap()),
                )
            })
            .collect();
        write("example-stored.json", &Value::Object(out));
    }
    let stored = read("example-stored.json");
    for n in names {
        let s = stored[n].as_str().unwrap();
        let text = codec::text(s, STORE_MAX).unwrap();
        assert_eq!(
            serde_json::from_str::<Value>(&text).unwrap(),
            config(n),
            "{n}"
        );
        assert!(
            s.len() * 4 < text.len(),
            "{n}: {} → {}",
            text.len(),
            s.len()
        );
    }
}

/// A 0.8.0 store (pretty, plain values; also with a BOM) reads unchanged; a rollout store
/// (plain and envelopes side by side) reads every value as `expected.json` lists, and its
/// broken envelope is an error, never its raw text.
#[test]
fn legacy_and_mixed_stores_read() {
    for (file, expected) in [
        (
            "legacy-0.8.0/widget_data.json",
            "legacy-0.8.0/expected.json",
        ),
        (
            "legacy-0.8.0/widget_data.bom.json",
            "legacy-0.8.0/expected.json",
        ),
        ("mixed/widget_data.json", "mixed/expected.json"),
    ] {
        let raw = std::fs::read_to_string(dir().join(file)).unwrap();
        let map = parse_store_map(&raw).unwrap();
        let want = read(expected);
        let want = want.as_object().unwrap();
        assert_eq!(map.len(), want.len(), "{file}");
        for (k, w) in want {
            let got = map[k].text();
            match w.get("text").and_then(Value::as_str) {
                Some(t) => assert_eq!(got.unwrap(), t, "{file}: {k}"),
                None => assert!(got.is_err(), "{file}: {k} must be an error"),
            }
        }
    }
}
