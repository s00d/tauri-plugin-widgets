//! Stories of the render-time resolver (`src/resolve.rs`): one chain per feature, each step
//! checked through the public API.

use serde_json::{json, Value};
use tauri_plugin_widgets::resolve::{
    active_layouts, merge_data, next_change_ms, next_wake_ms, pick_locale_table, resolve,
    resolve_fields, source_request, upcoming_changes, ResolveContext, DEFAULT_REFRESH_MINUTES,
    MAX_SOURCE_BYTES, MAX_TEMPLATE_DEPTH,
};

fn ctx<'a>(now: u64, locale: &'a str, data: Option<&'a Value>) -> ResolveContext<'a> {
    ResolveContext {
        now_ms: now,
        locale,
        data,
        ..Default::default()
    }
}

/// `small.content` of `cfg` resolved with `data`.
fn small_text(cfg: &Value, data: &Value) -> Value {
    resolve(cfg, &ctx(0, "en", Some(data)))["small"]["content"].clone()
}

/// Given a config with base layouts and scheduled entries (out of order),
/// When the clock passes each `at`,
/// Then the latest past entry replaces only the families it carries, the redraw schedule
/// follows, and a `source` joins the wake-up times `refreshMinutes` after the last fetch.
#[test]
fn timeline() {
    let cfg = json!({
        "version": 2,
        "small": {"type": "text", "content": "s"},
        "medium": {"type": "text", "content": "m"},
        "entries": [
            {"at": 300, "small": {"type": "text", "content": "c"}},
            {"at": 100, "small": {"type": "text", "content": "a"}},
            {"at": 200, "small": {"type": "text", "content": "b"},
                        "medium": {"type": "text", "content": "m2"}}
        ]
    });
    let texts = |now: u64| {
        let l = active_layouts(&cfg, now);
        assert!(!l.contains_key("large"));
        (
            l["small"]["content"].clone(),
            l["medium"]["content"].clone(),
        )
    };
    // Before the first entry: base layouts, next change at the first `at`.
    assert_eq!(texts(99), (json!("s"), json!("m")));
    assert_eq!(next_change_ms(&cfg, 99), Some(100));
    assert_eq!(upcoming_changes(&cfg, 0, 2), vec![100, 200]);
    // Exactly at `at` the entry is active and no longer upcoming; an entry without
    // `medium` keeps the base one.
    assert_eq!(texts(100), (json!("a"), json!("m")));
    assert_eq!(upcoming_changes(&cfg, 100, 10), vec![200, 300]);
    // The latest past entry wins, whatever the array order.
    assert_eq!(texts(250), (json!("b"), json!("m2")));
    assert_eq!(upcoming_changes(&cfg, 150, 10), vec![200, 300]);
    // After the last entry nothing is scheduled; it replaces only what it carries.
    assert_eq!(texts(300), (json!("c"), json!("m")));
    assert_eq!(next_change_ms(&cfg, 300), None);
    // The output keeps `version` and the families only.
    assert_eq!(
        resolve(&cfg, &ctx(250, "en", None)),
        json!({"version": 2, "small": {"type": "text", "content": "b"},
               "medium": {"type": "text", "content": "m2"}})
    );
    assert_eq!(
        resolve(&json!({}), &ctx(0, "en", None)),
        json!({"version": 1})
    );

    // Wake-ups: entries plus a source due `refreshMinutes` after the last fetch.
    let cfg =
        json!({"entries": [{"at": 5_000}], "source": {"url": "https://a", "refreshMinutes": 15}});
    assert_eq!(
        next_wake_ms(&cfg, 1_000, None),
        Some(1_000),
        "never fetched: now"
    );
    assert_eq!(
        next_wake_ms(&cfg, 1_000, Some(0)),
        Some(5_000),
        "entry first"
    );
    assert_eq!(
        next_wake_ms(&cfg, 6_000, Some(0)),
        Some(900_000),
        "then the source"
    );
    assert_eq!(
        next_wake_ms(&cfg, 2_000_000, Some(0)),
        Some(2_000_000),
        "overdue: now"
    );
    assert_eq!(next_wake_ms(&json!({}), 0, None), None);
    assert_eq!(
        next_wake_ms(&json!({"entries": [{"at": 9}]}), 0, Some(0)),
        Some(9)
    );
}

/// Given string tables for several locales,
/// When a device locale picks one (exact, language, default, `en`, first) and a key is
/// missing in it,
/// Then the default table and finally the key itself fill the gap.
#[test]
fn localization() {
    let cfg = json!({
        "defaultLocale": "de",
        "strings": {"en": {}, "de": {}, "pt-BR": {}, "ru": {}}
    });
    assert_eq!(pick_locale_table(&cfg, "pt_BR").as_deref(), Some("pt-BR"));
    assert_eq!(pick_locale_table(&cfg, "pt-PT").as_deref(), Some("pt-BR"));
    assert_eq!(pick_locale_table(&cfg, "ru-RU").as_deref(), Some("ru"));
    assert_eq!(pick_locale_table(&cfg, "fr").as_deref(), Some("de"));
    assert_eq!(pick_locale_table(&cfg, "").as_deref(), Some("de"));
    let no_default = json!({"strings": {"fr": {}, "en": {}}});
    assert_eq!(pick_locale_table(&no_default, "ja").as_deref(), Some("en"));
    let first = json!({"strings": {"fr": {}, "de": {}}});
    assert_eq!(pick_locale_table(&first, "ja").as_deref(), Some("de"));
    assert_eq!(pick_locale_table(&json!({}), "en"), None);
    assert_eq!(pick_locale_table(&json!({"strings": {}}), "en"), None);

    let cfg = json!({
        "defaultLocale": "en",
        "strings": {"en": {"a": "A", "b": "B"}, "ru": {"a": "А"}},
        "small": {"type": "text", "content": "{{t.a}}{{t.b}}{{t.c}}"}
    });
    assert_eq!(
        resolve(&cfg, &ctx(0, "ru", None))["small"]["content"],
        "АBc"
    );
    assert_eq!(
        resolve(&cfg, &ctx(0, "en", None))["small"]["content"],
        "ABc"
    );
}

/// Given data and state of every JSON type,
/// When placeholders print them and `bind` sets fields from them,
/// Then numbers print JS-like (big integers exact), unknown roots and `index` outside a
/// repeat stay visible, `bind` keeps the JSON type and `set` is left for the renderer.
#[test]
fn placeholders_and_bind() {
    let data = json!({"t": 72.0, "f": 1.5, "b": true, "n": null, "list": ["x", "y"],
        "o": {"k": 1}, "u": u64::MAX, "i": 9_007_199_254_740_993_i64});
    let text = |content: &str| json!({"small": {"type": "text", "content": content}});
    assert_eq!(
        small_text(&text("{{data.t}}|{{data.f}}|{{data.b}}|{{data.n}}|{{data.list.1}}|{{data.o}}|{{data.missing}}|{{data.list.9}}|{{ data.t }}"), &data),
        r#"72|1.5|true||y|{"k":1}|||72"#
    );
    assert_eq!(
        small_text(&text("{{data.u}} {{data.i}}"), &data),
        "18446744073709551615 9007199254740993"
    );
    assert_eq!(
        small_text(&text("{{oops}} {{index}} {{data.x"), &data),
        "{{oops}} {{index}} {{data.x"
    );

    // State reads like data; `set` stays for the renderer.
    let state = json!({"on": true, "n": 2, "list": ["a"]});
    let c = ResolveContext {
        state: Some(&state),
        ..ctx(0, "en", Some(&data))
    };
    let cfg = json!({"small": {"type": "vstack", "children": [
        {"type": "text", "content": "{{state.n}}|{{state.x}}|{{statex}}"},
        {"type": "toggle", "isOn": false, "bind": {"isOn": "state.on"}, "set": {"on": "$toggle"}},
        {"type": "text", "content": "hidden", "when": {"path": "state.on", "eq": false}},
        {"type": "text", "content": "lit", "bind": {"content": "index"}},
        {"type": "progress", "value": 0.1, "bind": {"value": "data.missing"}},
        {"type": "repeat", "each": "state.list", "template":
            {"type": "progress", "value": 0.5, "label": "{{oops}}", "bind": {"value": "index"}}}
    ]}});
    let out = resolve(&cfg, &c);
    let ch = out["small"]["children"].as_array().unwrap();
    assert_eq!(ch.len(), 5, "the `when` child is dropped");
    assert_eq!(ch[0]["content"], "2||{{statex}}");
    assert_eq!(ch[1]["isOn"], true);
    assert_eq!(ch[1]["set"]["on"], "$toggle");
    // Outside a repeat `index` is not a root: bound as visible text.
    assert_eq!(ch[2]["content"], "{{index}}");
    assert_eq!(ch[3]["value"], 0.1, "missing bound value keeps the literal");
    // Inside a repeat `index` binds as a number; unknown roots still stay visible.
    assert_eq!(ch[4]["value"], json!(0));
    assert_eq!(ch[4]["label"], "{{oops}}");
}

/// Given children guarded by `when` with every operator on both sides of its boundary,
/// When the stack resolves,
/// Then exactly the true ones stay: missing values are false, strings are truthy unless
/// empty, arrays / objects compare deeply with numbers by value.
#[test]
fn conditions() {
    let data = json!({"n": 3, "s": "ok", "e": "", "arr": [1, 2], "obj": {"a": 1}});
    let t = |name: &str, when: Value| json!({"type": "text", "content": name, "when": when});
    let cfg = json!({"small": {"type": "vstack", "children": [
        t("gte-above", json!({"path": "data.n", "gte": 2})),
        t("lt-equal-no", json!({"path": "data.n", "lt": 3})),
        t("lt-above", json!({"path": "data.n", "lt": 4})),
        t("lte-equal", json!({"path": "data.n", "lte": 3})),
        t("lte-below-no", json!({"path": "data.n", "lte": 2})),
        t("ne-equal-no", json!({"path": "data.s", "ne": "ok"})),
        t("ne-missing-no", json!({"path": "data.x", "ne": "ok"})),
        t("in-no", json!({"path": "data.s", "in": ["x"]})),
        t("in-missing-no", json!({"path": "data.x", "in": ["ok"]})),
        t("str-truthy", json!({"path": "data.s"})),
        t("str-empty-no", json!({"path": "data.e"})),
        t("arr-num-eq", json!({"path": "data.arr", "eq": [1.0, 2.0]})),
        t("arr-prefix-no", json!({"path": "data.arr", "eq": [1]})),
        t("arr-other-no", json!({"path": "data.arr", "eq": [1, 3]})),
        t("obj-num-eq", json!({"path": "data.obj", "eq": {"a": 1.0}})),
        t("obj-superset-no", json!({"path": "data.obj", "eq": {"a": 1, "b": 2}})),
        t("obj-other-no", json!({"path": "data.obj", "eq": {"b": 1}})),
    ]}});
    let got: Vec<Value> = resolve(&cfg, &ctx(0, "en", Some(&data)))["small"]["children"]
        .as_array()
        .unwrap()
        .iter()
        .map(|c| c["content"].clone())
        .collect();
    assert_eq!(
        got,
        [
            "gte-above",
            "lt-above",
            "lte-equal",
            "str-truthy",
            "arr-num-eq",
            "obj-num-eq"
        ]
    );
}

/// Given templates (one with interpolated args, one calling itself) and a Live Activity
/// template,
/// When they resolve,
/// Then args are interpolated as text, self-recursion stops at the depth cap, and
/// `resolve_fields` keeps only the activity's fields that survive `when`.
#[test]
fn templates() {
    let data = json!({"a": 5, "eta": 5, "late": false});
    let cfg = json!({
        "templates": {
            "row": {"type": "text", "content": "{{arg.v}}"},
            "r": {"type": "vstack", "children": [{"type": "use", "template": "r"}]}
        },
        "small": {"type": "use", "template": "row", "args": {"v": "{{data.a}}x}}"}},
        "medium": {"type": "use", "template": "r"}
    });
    let out = resolve(&cfg, &ctx(0, "en", Some(&data)));
    // Not one exact `{{expr}}`: the arg is interpolated as text.
    assert_eq!(out["small"]["content"], "5x}}");
    let (mut depth, mut cur) = (0, &out["medium"]);
    while cur["type"] == "vstack" {
        depth += 1;
        cur = &cur["children"][0];
    }
    assert_eq!(depth, MAX_TEMPLATE_DEPTH);

    let tpl = json!({
        "title": "ETA {{data.eta}}",
        "lockScreen": {"type": "text", "content": "{{data.eta}} min"},
        "minimal": {"type": "text", "content": "x", "when": {"path": "data.late"}},
        "strings": {"en": {"a": "b"}}
    });
    assert_eq!(
        resolve_fields(&tpl, &ctx(0, "en", Some(&data))),
        json!({"title": "ETA 5", "lockScreen": {"type": "text", "content": "5 min"}})
    );
}

/// Given data layers and a `source` block,
/// When the layers merge and the fetch request is built from them,
/// Then later layers win (a scalar replaces everything), only `https://` or loopback
/// `http://` is fetched, `POST` (with its body) only when asked, refresh clamped to 15..1440.
#[test]
fn data_source() {
    let a = json!({"x": 1, "y": 1});
    let b = json!({"y": 2});
    assert_eq!(
        merge_data([Some(&a), None, Some(&b)]),
        Some(json!({"x": 1, "y": 2}))
    );
    let scalar = json!(5);
    assert_eq!(merge_data([Some(&a), Some(&scalar)]), Some(json!(5)));
    assert_eq!(merge_data([Some(&scalar), Some(&b)]), Some(json!({"y": 2})));
    assert_eq!(merge_data([None, None]), None);

    let c = ctx(0, "ru", None);
    let get = |src: Value| source_request(&json!({ "source": src }), &c);
    assert!(get(json!({"url": "http://example.com"})).is_none());
    assert!(get(json!({"url": "ftp://x"})).is_none());
    assert!(get(json!({})).is_none());
    for bad in [
        "http://localhost.evil.com/a",
        "http://localhost@evil.com/a",
        "http://127.0.0.1.nip.io/a",
        "http://localhost:80x/a",
        "http://evil.com/?localhost",
    ] {
        assert!(get(json!({ "url": bad })).is_none(), "{bad}");
    }
    for ok in [
        "http://LOCALHOST/a",
        "http://localhost",
        "http://127.0.0.1:8080?x=1",
        "http://127.0.0.1/a",
    ] {
        assert!(get(json!({ "url": ok })).is_some(), "{ok}");
    }
    let r = get(json!({"url": "http://localhost:1/a"})).unwrap();
    assert_eq!(r.method, "GET");
    assert_eq!(r.refresh_minutes, DEFAULT_REFRESH_MINUTES);
    let r = get(json!({"url": "https://a/{{locale}}", "method": "post", "body": "{{locale}}", "refreshMinutes": 1})).unwrap();
    assert_eq!(
        (
            r.url.as_str(),
            r.method.as_str(),
            r.body.as_deref(),
            r.refresh_minutes
        ),
        ("https://a/ru", "POST", Some("ru"), 15)
    );
    let r = get(json!({"url": "https://a", "body": "x", "refreshMinutes": 99999})).unwrap();
    assert_eq!((r.body, r.refresh_minutes), (None, 1440));
    for m in ["GET", "put"] {
        let r = get(json!({"url": "https://a", "method": m, "body": "x"})).unwrap();
        assert_eq!((r.method.as_str(), r.body), ("GET", None), "{m}");
    }
    // Renderers refuse responses above 256 KiB.
    assert_eq!(MAX_SOURCE_BYTES, 262_144);
}
