//! Model: the id validators (`group`, `widgetId`, `instance`) and the group resolution
//! against reference models, for arbitrary input (path chars, dot segments, blanks, the
//! Apple `group.` / Team ID prefixes). Blank / other / invalid groups over IPC are in
//! `model_ipc`. `PROPTEST_CASES` overrides the case count.

use proptest::prelude::*;
use proptest::test_runner::Config;
use tauri_plugin_widgets::group::{
    resolve_group_with, validate_group, validate_instance_id, validate_widget_id,
};

const APPLE: bool = cfg!(any(target_os = "macos", target_os = "ios"));

fn safe_charset(s: &str) -> bool {
    s.chars()
        .all(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '_' | '-'))
}

/// Reference model of `validate_group`.
fn group_ok(g: &str) -> bool {
    // Windows device names before the first `.` (the group is a store file name there).
    let stem = g.split('.').next().unwrap_or("").to_ascii_lowercase();
    let device = ["con", "prn", "aux", "nul"].contains(&stem.as_str())
        || (stem.len() == 4
            && (stem.starts_with("com") || stem.starts_with("lpt"))
            && stem.as_bytes()[3].is_ascii_digit());
    let base = !g.is_empty() && safe_charset(g) && g != "." && g != ".." && !device;
    if !APPLE {
        return base;
    }
    let rest = g.strip_prefix("group.").or_else(|| {
        g.strip_prefix("ABCDE12345.")
            .filter(|_| cfg!(target_os = "macos"))
    });
    base && rest.is_some_and(|rest| !rest.is_empty() && rest != "." && rest != "..")
}

/// Reference model of `resolve_group_with`: a blank request means none; the request or
/// else the default must be a valid group; on Apple a request other than the default is
/// refused (one App Group per app).
fn resolve_model(requested: Option<&str>, default: Option<&str>) -> Option<String> {
    let requested = requested.map(str::trim).filter(|s| !s.is_empty());
    let group = requested.or(default)?;
    if !group_ok(group) || (APPLE && default.is_some_and(|d| d != group)) {
        return None;
    }
    Some(group.to_string())
}

/// Ids built from the safe charset, path characters, blanks and the `group.` / Team ID
/// prefixes (a lower-case "team" is not one).
fn ident() -> impl Strategy<Value = String> {
    (
        prop::option::of(prop_oneof![
            Just("group."),
            Just("ABCDE12345."),
            Just("abcde12345."),
            Just("con"),
            Just("NUL."),
            Just("com1"),
            Just("lpt9.")
        ]),
        "[a-z0-9._/\\\\# -]{0,6}",
        prop::option::of(Just(" ")),
    )
        .prop_map(|(p, body, pad)| format!("{}{}{}", p.unwrap_or(""), body, pad.unwrap_or("")))
}

/// A default group: usually the plugin's (valid), sometimes an arbitrary id.
fn default_group() -> impl Strategy<Value = Option<String>> {
    prop::option::of(prop_oneof![
        2 => Just("group.com.a".to_string()),
        1 => ident(),
    ])
}

proptest! {
    #![proptest_config(Config {
        cases: std::env::var("PROPTEST_CASES").ok().and_then(|c| c.parse().ok()).unwrap_or(512),
        failure_persistence: None,
        ..Config::default()
    })]

    /// The three validators agree with their reference models.
    #[test]
    fn validators_match_reference_models(s in ident()) {
        prop_assert_eq!(validate_group(&s).is_ok(), group_ok(&s), "group {:?}", s);
        prop_assert_eq!(validate_widget_id(&s).is_ok(), !s.is_empty() && safe_charset(&s), "widgetId {:?}", s);
        let trimmed = s.trim();
        let want = if trimmed.is_empty() { Some(None) } else if safe_charset(trimmed) { Some(Some(trimmed)) } else { None };
        prop_assert_eq!(validate_instance_id(Some(&s)).ok(), want, "instance {:?}", s);
        prop_assert_eq!(validate_instance_id(None).ok(), Some(None));
    }

    /// Group resolution agrees with its reference model, including what IPC cannot reach
    /// (the plugin always configures a default group): no default and no request → no
    /// group.
    #[test]
    fn group_resolution_matches_the_model(
        requested in prop::option::of(ident()),
        default in default_group(),
    ) {
        let got = resolve_group_with(requested.as_deref(), default.as_deref()).ok();
        prop_assert_eq!(got, resolve_model(requested.as_deref(), default.as_deref()),
            "requested {:?} default {:?}", requested, default);
    }
}

/// Given ids with path characters, When they are validated, Then the error names the
/// offending value (what the developer has to fix).
#[test]
fn rejections_name_the_bad_value() {
    let e = validate_widget_id("a/b").unwrap_err().to_string();
    assert!(e.contains("\"a/b\""), "{e}");
    let e = validate_instance_id(Some("a#b")).unwrap_err().to_string();
    assert!(e.contains("\"a#b\""), "{e}");
    let e = resolve_group_with(Some("group.com.b"), Some("group.com.a"));
    if APPLE {
        let e = e.unwrap_err().to_string();
        assert!(e.contains("\"group.com.b\""), "{e}");
    }
}
