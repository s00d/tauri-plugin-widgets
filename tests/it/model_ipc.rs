//! Model test of the plugin through its external entry: random sequences of the IPC
//! commands a JavaScript app sends (valid and invalid arguments), run against the real
//! plugin on Tauri's MockRuntime and against a small reference model (maps of items,
//! configs, data, instances, state layers, templates, running activities, receipts).
//!
//! Each step compares the KIND of the response (the shape of the `Ok` value, or that it is
//! an error; never error text) and the events it emits; after every step the observable
//! state (`get_widget_state`, `get_widget_config`, stored data / instances,
//! `list_activities`, the activity island, diagnostics, active widgets, the trace feed)
//! must equal the model's, and the activity-limit warnings the step logged (captured with
//! `common::log`, slot names only) must be the ones the model predicts. The app runs on a
//! test clock: `Advance` moves it (a delayed dismissal runs), and the pending jobs are
//! part of the state. A re-entrant lifecycle listener may be on (every event once, every
//! inner sync returns). Separate models: the per-page gate (`queued_envelopes_…`), the
//! host fetch (`fetches_…`), controls. A failure prints the shrunk action sequence: that
//! list is the bug scenario.
//! `PROPTEST_CASES` overrides the case count.
#![cfg(not(any(target_os = "android", target_os = "ios")))]

use crate::common::*;

use std::cell::Cell;
use std::collections::{BTreeMap, BTreeSet};

use proptest::prelude::*;
use proptest::test_runner::{Config, TestError, TestRunner};
use serde_json::Map;
use tauri::Manager;
use tauri_plugin_widgets::resolve::{resolve, ResolveContext};

// ---- actions ------------------------------------------------------------------------

/// A widget id: one of two valid ids of the case, or one with path characters.
#[derive(Clone, Copy, Debug)]
enum Id {
    W(u8),
    Bad,
}

/// A placement: none, one of two valid ids, blank (treated as none) or invalid.
#[derive(Clone, Copy, Debug)]
enum Inst {
    None,
    P(u8),
    Blank,
    Bad,
}

/// `group` argument: omitted, blank (default), another valid group, invalid.
#[derive(Clone, Copy, Debug)]
enum Grp {
    Default,
    Blank,
    Other,
    Bad,
}

#[derive(Clone, Debug)]
enum Cfg {
    /// `small: text(content)` bound to `data.p` (the literal stays without it), optional
    /// `state` defaults and an optional `preview` layer `{p}` (ADR 0008 §1).
    Valid {
        content: u8,
        state: Option<BTreeMap<String, Value>>,
        preview: Option<u8>,
    },
    /// Unknown element type: stored as sent (`WidgetElement::Unknown`, a newer element).
    UnknownElement,
    /// Not an object.
    NotObject,
}

#[derive(Clone, Debug)]
enum Data {
    Null,
    Obj(i64),
    /// Over the 256 KiB limit.
    Oversize,
}

#[derive(Clone, Debug)]
enum Instances {
    Ok(u8),
    Empty,
    TooMany,
    BlankId,
    BadId,
    LongTitle,
}

#[derive(Clone, Debug)]
enum Op {
    Toggle,
    Inc,
    Dec,
    Null,
    Set(Value),
}

#[derive(Clone, Debug)]
enum Patch {
    Null,
    Ops(Vec<(String, Op)>),
    NotObject,
}

#[derive(Clone, Debug)]
enum Tpl {
    Null,
    /// `{title: "Tpl {{data.name}}", body}` or, without title, `{icon}`.
    Obj {
        title: bool,
    },
    NotObject,
}

#[derive(Clone, Copy, Debug)]
enum Choice {
    Valid,
    Bad,
}

#[derive(Clone, Debug)]
struct Content {
    /// Activity id; `None` = invalid (`bad id`).
    act: Option<u8>,
    /// `None` = blank title.
    title: Option<u8>,
    /// `Some(None)` = invalid template name.
    template: Option<Option<u8>>,
    progress: Option<f64>,
    actions: usize,
    visibility: Option<Choice>,
    category: Option<Choice>,
    big_body: bool,
    timestamp: Option<u64>,
    name: u8,
    slots: Slots,
}

/// The `small` slot: none, a row of `n` elements, or one text big enough to push the
/// request over the 4 KiB budget.
#[derive(Clone, Copy, Debug)]
enum Small {
    None,
    Ok(u8),
    Big,
}

/// Where the buttons of [`Slots::buttons`] go.
#[derive(Clone, Copy, Debug)]
enum BtnSlot {
    Small,
    IslandTrailing,
}

/// Presentation slots of a request: element counts (0 = slot left out), buttons, depth.
#[derive(Clone, Copy, Debug)]
struct Slots {
    compact: u8,
    minimal: u8,
    center: u8,
    small: Small,
    buttons: (BtnSlot, u8),
    /// `lockScreen` nested 9 deep (`true`) or 8 deep (`false`).
    lock: Option<bool>,
}

/// `create_widget_window` `url`: none (built-in renderer), an app page, or blank.
#[derive(Clone, Copy, Debug)]
enum WinUrl {
    None,
    Page,
    Blank,
}

/// A config file on disk for `set_widget_config_from_path`.
#[derive(Clone, Copy, Debug)]
enum CfgFile {
    /// Same config as `Cfg::Valid { content, state: None, preview: None }`.
    Preset(u8),
    Missing,
    Dir,
    BadJson,
    NotObject,
    /// A valid config outside the app's resource / data dirs: refused like a missing file.
    Outside,
}

/// `sinceMs` of `get_widget_trace`.
#[derive(Clone, Copy, Debug)]
enum Since {
    None,
    /// The newest entry's `ts` the app saw so far.
    Last,
    Future,
}

#[derive(Clone, Copy, Debug)]
enum Query {
    WidgetPushToken(Grp),
    PushToStartToken,
    /// `get_activity_push_token`; `None` = an invalid id.
    ActivityPushToken(Option<u8>),
    CanPromote,
    OpenPromotionSettings,
    /// `check_activity_permission` / `request_activity_permission` (true = request).
    ActivityPermission(bool),
    RequestWidget,
    ReloadAll,
    ReloadKind,
    RegisterWidgets,
    /// `get_watch_status`: off iOS and Android every field is false and `lastError` null.
    WatchStatus,
}

#[derive(Clone, Copy, Debug)]
enum SecretName {
    Ok(u8),
    /// Not `[A-Za-z0-9_]`.
    Bad,
    /// 65 characters.
    Long,
}

#[derive(Clone, Copy, Debug)]
enum SecretValue {
    Ok(u8),
    Empty,
    /// 4097 bytes.
    Big,
    /// CR / LF inside: it would start another HTTP header.
    Control,
}

#[derive(Clone, Debug)]
enum Action {
    SetItems {
        key: u8,
        value: u8,
        group: Grp,
    },
    GetItems {
        key: u8,
        group: Grp,
    },
    SetConfig {
        id: Id,
        inst: Inst,
        config: Cfg,
        skip_reload: bool,
    },
    GetConfig {
        id: Id,
        inst: Inst,
    },
    SetData {
        id: Id,
        inst: Inst,
        data: Data,
    },
    SetInstances {
        id: Id,
        list: Instances,
    },
    SetState {
        id: Id,
        inst: Inst,
        patch: Patch,
    },
    GetState {
        id: Id,
        inst: Inst,
    },
    RegisterTemplate {
        name: Option<u8>,
        layout: Tpl,
    },
    Start(Content),
    Update(Content),
    End {
        act: Option<u8>,
        final_content: Option<Content>,
        policy: Option<Choice>,
        dismiss_after_ms: Option<u64>,
    },
    ListActivities,
    Island {
        expanded: Option<bool>,
        focus: Option<u8>,
    },
    Query(Query),
    Poll(Grp),
    /// `widget_action`: a tap the built-in renderer forwards (emits `widget-action`).
    Tap {
        action: u8,
        payload: Option<u8>,
        widget: Option<Id>,
        group: Grp,
    },
    Receipt {
        widget: u8,
        inst: u8,
        bad_group: bool,
    },
    /// `create_widget_window` under label `label` (0..2); `None` = a label the plugin
    /// refuses (the window is not built, nothing is kept, ADR 0012 core 5).
    OpenWindow {
        label: Option<u8>,
        id: Id,
        inst: Inst,
        url: WinUrl,
        group: Grp,
    },
    /// `close_widget_window`; `None` = a label never opened.
    CloseWindow {
        label: Option<u8>,
    },
    ConfigFromPath {
        id: Id,
        inst: Inst,
        file: CfgFile,
        skip_reload: bool,
    },
    Trace {
        group: Grp,
        since: Since,
    },
    FlushTrace,
    Diagnostics(Grp),
    ActiveWidgets(Grp),
    /// `set_widget_secret` (ADR 0008 §4): write-only, never echoed anywhere.
    SetSecret {
        name: SecretName,
        value: SecretValue,
        group: Grp,
    },
    DeleteSecret {
        name: SecretName,
        group: Grp,
    },
    /// A command with required arguments left out.
    MissingArgs(&'static str),
    /// The app clock moves on by this many ms: the jobs due run (a delayed dismissal).
    Advance(u64),
    /// The app listens to `widget-lifecycle` with a Rust listener that syncs the lifecycle
    /// again from inside the event (ADR 0012 core 1); it stays for the rest of the case.
    ListenerReenters,
}

/// One step: the action, optionally with an unknown extra argument (must be ignored).
#[derive(Clone, Debug)]
struct Step {
    action: Action,
    extra: bool,
}

/// `env` is an ordinary state key: it stays in the state, never shadows the `env` root.
const STATE_KEYS: [&str; 4] = ["a", "b", "c", "env"];
const NEEDS_ARGS: [&str; 13] = [
    "create_widget_window",
    "close_widget_window",
    "set_widget_config_from_path",
    "set_items",
    "get_items",
    "set_widget_config",
    "get_widget_config",
    "set_widget_instances",
    "start_activity",
    "update_activity",
    "end_activity",
    "register_activity_template",
    "reload_timelines",
];

fn id() -> impl Strategy<Value = Id> {
    prop_oneof![6 => (0u8..2).prop_map(Id::W), 1 => Just(Id::Bad)]
}

fn inst() -> impl Strategy<Value = Inst> {
    prop_oneof![
        4 => Just(Inst::None),
        4 => (0u8..2).prop_map(Inst::P),
        1 => Just(Inst::Blank),
        1 => Just(Inst::Bad),
    ]
}

fn grp() -> impl Strategy<Value = Grp> {
    prop_oneof![
        6 => Just(Grp::Default),
        1 => Just(Grp::Blank),
        1 => Just(Grp::Other),
        1 => Just(Grp::Bad),
    ]
}

fn value() -> impl Strategy<Value = Value> {
    prop_oneof![
        (-3i64..3).prop_map(Value::from),
        any::<bool>().prop_map(Value::from),
        "[a-z]{0,2}".prop_map(Value::from),
        Just(json!(0.5)),
        Just(json!(i64::MAX)),
        Just(json!(u64::MAX)),
        Just(json!([1])),
    ]
}

fn state_key() -> impl Strategy<Value = String> {
    prop::sample::select(&STATE_KEYS[..]).prop_map(String::from)
}

fn cfg() -> impl Strategy<Value = Cfg> {
    prop_oneof![
        8 => (0u8..3, prop::option::of(prop::collection::btree_map(state_key(), value(), 0..3)), prop::option::of(0u8..3))
            .prop_map(|(content, state, preview)| Cfg::Valid { content, state, preview }),
        1 => Just(Cfg::UnknownElement),
        1 => Just(Cfg::NotObject),
    ]
}

fn choice() -> impl Strategy<Value = Option<Choice>> {
    prop_oneof![6 => Just(None), 2 => Just(Some(Choice::Valid)), 1 => Just(Some(Choice::Bad))]
}

fn content() -> impl Strategy<Value = Content> {
    (
        prop_oneof![8 => (0u8..3).prop_map(Some), 1 => Just(None)],
        prop_oneof![6 => (0u8..3).prop_map(Some), 1 => Just(None)],
        prop_oneof![6 => Just(None), 3 => (0u8..2).prop_map(|t| Some(Some(t))), 1 => Just(Some(None))],
        prop_oneof![4 => Just(None), 3 => (0u8..=4).prop_map(|p| Some(p as f64 / 4.0)), 1 => Just(Some(1.25)), 1 => Just(Some(-0.25))],
        prop_oneof![8 => 0usize..=3, 1 => Just(4usize)],
        choice(),
        choice(),
        prop::bool::weighted(0.1),
        prop::option::of(0u64..4),
        (0u8..2, slots()),
    )
        .prop_map(
            |(act, title, template, progress, actions, visibility, category, big_body, timestamp, (name, slots))| Content {
                act,
                title,
                template,
                progress,
                actions,
                visibility,
                category,
                big_body,
                timestamp,
                name,
                slots,
            },
        )
}

fn slots() -> impl Strategy<Value = Slots> {
    let count = || prop::sample::select(&[0u8, 0, 0, 1, 2, 3, 4, 5, 12, 13][..]);
    let small = prop_oneof![
        4 => Just(Small::None),
        3 => count().prop_map(Small::Ok),
        1 => Just(Small::Big),
    ];
    let buttons = (
        prop_oneof![Just(BtnSlot::Small), Just(BtnSlot::IslandTrailing)],
        prop_oneof![2 => Just(0u8), 3 => 1u8..=5],
    );
    let lock = prop_oneof![2 => Just(None), 1 => any::<bool>().prop_map(Some)];
    (count(), count(), count(), small, buttons, lock).prop_map(
        |(compact, minimal, center, small, buttons, lock)| Slots {
            compact,
            minimal,
            center,
            small,
            buttons,
            lock,
        },
    )
}

fn secret_name() -> impl Strategy<Value = SecretName> {
    prop_oneof![
        6 => (0u8..2).prop_map(SecretName::Ok),
        1 => Just(SecretName::Bad),
        1 => Just(SecretName::Long),
    ]
}

fn action() -> impl Strategy<Value = Action> {
    let op = prop_oneof![
        Just(Op::Toggle),
        Just(Op::Inc),
        Just(Op::Dec),
        Just(Op::Null),
        value().prop_map(Op::Set),
    ];
    let patch = prop_oneof![
        1 => Just(Patch::Null),
        8 => prop::collection::vec((state_key(), op), 1..3).prop_map(Patch::Ops),
        1 => Just(Patch::NotObject),
    ];
    let data = prop_oneof![
        2 => Just(Data::Null),
        6 => (-2i64..3).prop_map(Data::Obj),
        1 => Just(Data::Oversize),
    ];
    let list = prop_oneof![
        6 => (0u8..3).prop_map(Instances::Ok),
        1 => Just(Instances::Empty),
        1 => Just(Instances::TooMany),
        1 => Just(Instances::BlankId),
        1 => Just(Instances::BadId),
        1 => Just(Instances::LongTitle),
    ];
    let tpl = prop_oneof![
        1 => Just(Tpl::Null),
        4 => any::<bool>().prop_map(|title| Tpl::Obj { title }),
        1 => Just(Tpl::NotObject),
    ];
    let query = prop_oneof![
        grp().prop_map(Query::WidgetPushToken),
        Just(Query::PushToStartToken),
        prop_oneof![4 => (0u8..3).prop_map(Some), 1 => Just(None)]
            .prop_map(Query::ActivityPushToken),
        Just(Query::CanPromote),
        Just(Query::OpenPromotionSettings),
        any::<bool>().prop_map(Query::ActivityPermission),
        Just(Query::RequestWidget),
        Just(Query::ReloadAll),
        Just(Query::ReloadKind),
        Just(Query::RegisterWidgets),
        Just(Query::WatchStatus),
    ];
    let act = prop_oneof![8 => (0u8..3).prop_map(Some), 1 => Just(None)];
    prop_oneof![
        3 => (0u8..2, 0u8..3, grp()).prop_map(|(key, value, group)| Action::SetItems { key, value, group }),
        2 => (0u8..2, grp()).prop_map(|(key, group)| Action::GetItems { key, group }),
        4 => (id(), inst(), cfg(), any::<bool>()).prop_map(|(id, inst, config, skip_reload)| Action::SetConfig { id, inst, config, skip_reload }),
        1 => (id(), inst()).prop_map(|(id, inst)| Action::GetConfig { id, inst }),
        3 => (id(), inst(), data).prop_map(|(id, inst, data)| Action::SetData { id, inst, data }),
        2 => (id(), list).prop_map(|(id, list)| Action::SetInstances { id, list }),
        6 => (id(), inst(), patch).prop_map(|(id, inst, patch)| Action::SetState { id, inst, patch }),
        1 => (id(), inst()).prop_map(|(id, inst)| Action::GetState { id, inst }),
        2 => (prop_oneof![6 => (0u8..2).prop_map(Some), 1 => Just(None)], tpl)
            .prop_map(|(name, layout)| Action::RegisterTemplate { name, layout }),
        4 => content().prop_map(Action::Start),
        3 => content().prop_map(Action::Update),
        3 => (act, prop::option::of(content()), choice(), prop_oneof![3 => Just(None), 1 => Just(Some(0u64)), 2 => Just(Some(40u64))])
            .prop_map(|(act, final_content, policy, dismiss_after_ms)| Action::End { act, final_content, policy, dismiss_after_ms }),
        1 => Just(Action::ListActivities),
        2 => (prop::option::of(any::<bool>()), prop::option::of(0u8..3)).prop_map(|(expanded, focus)| Action::Island { expanded, focus }),
        2 => query.prop_map(Action::Query),
        1 => grp().prop_map(Action::Poll),
        1 => (0u8..2, prop::option::of(0u8..2), prop::option::of(id()), grp())
            .prop_map(|(action, payload, widget, group)| Action::Tap { action, payload, widget, group }),
        2 => (0u8..2, 0u8..3, prop::bool::weighted(0.15)).prop_map(|(widget, inst, bad_group)| Action::Receipt { widget, inst, bad_group }),
        2 => (prop_oneof![6 => (0u8..2).prop_map(Some), 1 => Just(None)], id(), inst(), prop_oneof![3 => Just(WinUrl::None), 1 => Just(WinUrl::Page), 1 => Just(WinUrl::Blank)], grp())
            .prop_map(|(label, id, inst, url, group)| Action::OpenWindow { label, id, inst, url, group }),
        1 => prop_oneof![4 => (0u8..2).prop_map(Some), 1 => Just(None)].prop_map(|label| Action::CloseWindow { label }),
        2 => (id(), inst(), prop_oneof![
                6 => (0u8..3).prop_map(CfgFile::Preset),
                1 => Just(CfgFile::Missing),
                1 => Just(CfgFile::Dir),
                1 => Just(CfgFile::BadJson),
                1 => Just(CfgFile::NotObject),
                1 => Just(CfgFile::Outside),
            ], any::<bool>())
            .prop_map(|(id, inst, file, skip_reload)| Action::ConfigFromPath { id, inst, file, skip_reload }),
        1 => (grp(), prop_oneof![Just(Since::None), Just(Since::Last), Just(Since::Future)])
            .prop_map(|(group, since)| Action::Trace { group, since }),
        1 => Just(Action::FlushTrace),
        1 => grp().prop_map(Action::Diagnostics),
        1 => grp().prop_map(Action::ActiveWidgets),
        2 => (secret_name(), prop_oneof![6 => (0u8..3).prop_map(SecretValue::Ok), 1 => Just(SecretValue::Empty), 1 => Just(SecretValue::Big), 1 => Just(SecretValue::Control)], grp())
            .prop_map(|(name, value, group)| Action::SetSecret { name, value, group }),
        1 => (secret_name(), grp()).prop_map(|(name, group)| Action::DeleteSecret { name, group }),
        1 => prop::sample::select(&NEEDS_ARGS[..]).prop_map(Action::MissingArgs),
        3 => prop_oneof![Just(20u64), Just(40u64)].prop_map(Action::Advance),
        1 => Just(Action::ListenerReenters),
    ]
}

fn steps() -> impl Strategy<Value = Vec<Step>> {
    prop::collection::vec(
        (action(), prop::bool::weighted(0.1)).prop_map(|(action, extra)| Step { action, extra }),
        1..30,
    )
}

// ---- argument encoding (what JS sends) -------------------------------------------------

/// Names of one case: everything is prefixed so cases sharing the app (and its store
/// files) never see each other's keys.
struct Names {
    ns: String,
}

impl Names {
    fn widget(&self, n: u8) -> String {
        format!("{}-w{n}", self.ns)
    }
    fn id(&self, id: Id) -> String {
        match id {
            Id::W(n) => self.widget(n),
            Id::Bad => "bad/id".into(),
        }
    }
    fn act(&self, a: Option<u8>) -> String {
        a.map_or_else(|| "bad id".into(), |n| format!("{}-a{n}", self.ns))
    }
    fn tpl(&self, t: Option<u8>) -> String {
        t.map_or_else(|| "bad tpl".into(), |n| format!("{}-t{n}", self.ns))
    }
    fn key(&self, k: u8) -> String {
        format!("{}-k{k}", self.ns)
    }
    fn receipt_inst(&self, n: u8) -> String {
        format!("{}-r{n}", self.ns)
    }
    fn label(&self, l: Option<u8>) -> String {
        l.map_or_else(
            || format!("{}-never", self.ns),
            |n| format!("{}-win{n}", self.ns),
        )
    }
}

fn inst_arg(args: &mut Value, inst: Inst) {
    match inst {
        Inst::None => {}
        Inst::P(n) => args["instance"] = json!(format!("p{n}")),
        Inst::Blank => args["instance"] = json!("  "),
        Inst::Bad => args["instance"] = json!("a b"),
    }
}

fn secret_name_arg(name: SecretName) -> String {
    match name {
        SecretName::Ok(k) => format!("s{k}"),
        SecretName::Bad => "s-1".into(),
        SecretName::Long => "s".repeat(65),
    }
}

/// A secret value of this case, rejected ones included: none may ever show up in a
/// response, event, log line, store file, trace or diagnostics. Test values only.
fn secret_value(n: &Names, v: SecretValue) -> String {
    let mark = format!("{}-P4SECRET", n.ns);
    match v {
        SecretValue::Ok(k) => format!("{mark}-{k}"),
        SecretValue::Empty => String::new(),
        SecretValue::Big => format!("{mark}-big{}", "x".repeat(4096)),
        SecretValue::Control => format!("{mark}-ctl\r\nX-Evil: 1"),
    }
}

fn group_arg(args: &mut Value, g: Grp) {
    match g {
        Grp::Default => {}
        Grp::Blank => args["group"] = json!(" "),
        Grp::Other => args["group"] = json!("group.other.test"),
        Grp::Bad => args["group"] = json!("bad/group"),
    }
}

fn config_json(c: &Cfg) -> Value {
    match c {
        Cfg::Valid {
            content,
            state,
            preview,
        } => {
            let mut v = json!({"version": 1, "small": {
                "type": "text", "content": format!("c{content}"), "bind": {"content": "data.p"},
            }});
            if let Some(s) = state {
                v["state"] = json!(s);
            }
            if let Some(p) = preview {
                v["preview"] = json!({"p": format!("p{p}")});
            }
            v
        }
        Cfg::UnknownElement => json!({"version": 1, "small": {"type": "nope"}}),
        Cfg::NotObject => json!("config"),
    }
}

fn data_json(d: &Data) -> Value {
    match d {
        Data::Null => Value::Null,
        Data::Obj(n) => json!({ "n": n }),
        Data::Oversize => json!({ "big": "x".repeat(256 * 1024) }),
    }
}

fn instances_json(l: &Instances) -> Value {
    let item = |id: String, title: String| json!({ "id": id, "title": title });
    match l {
        Instances::Ok(n) => (0..*n)
            .map(|i| item(format!("i{i}"), format!("T{i}")))
            .collect(),
        Instances::Empty => json!([]),
        Instances::TooMany => (0..201)
            .map(|i| item(format!("i{i}"), "t".into()))
            .collect(),
        Instances::BlankId => json!([item(" ".into(), "x".into())]),
        Instances::BadId => json!([item("a/b".into(), "x".into())]),
        Instances::LongTitle => json!([item("i".into(), "x".repeat(201))]),
    }
}

fn op_json(op: &Op) -> Value {
    match op {
        Op::Toggle => json!("$toggle"),
        Op::Inc => json!("$inc"),
        Op::Dec => json!("$dec"),
        Op::Null => Value::Null,
        Op::Set(v) => v.clone(),
    }
}

/// The patch object as sent (duplicate keys: the last one wins, like a JS object).
fn patch_map(ops: &[(String, Op)]) -> Map<String, Value> {
    ops.iter().map(|(k, op)| (k.clone(), op_json(op))).collect()
}

fn template_json(t: &Tpl) -> Value {
    match t {
        Tpl::Null => Value::Null,
        Tpl::Obj { title: true } => json!({"title": "Tpl {{data.name}}", "body": "tb"}),
        Tpl::Obj { title: false } => json!({"icon": "bolt"}),
        Tpl::NotObject => json!([1]),
    }
}

fn choice_str(c: Choice, valid: &str) -> &str {
    match c {
        Choice::Valid => valid,
        Choice::Bad => "nope",
    }
}

fn content_json(n: &Names, c: &Content) -> Value {
    let mut v = json!({
        "id": n.act(c.act),
        "title": c.title.map_or_else(|| "  ".to_string(), |t| format!("T{t}")),
    });
    if let Some(t) = c.template {
        v["template"] = json!(n.tpl(t));
        v["data"] = json!({ "name": format!("n{}", c.name) });
    }
    if let Some(p) = c.progress {
        v["progress"] = json!(p);
    }
    if c.actions > 0 {
        v["actions"] = (0..c.actions)
            .map(|i| json!({"id": format!("x{i}"), "label": "L"}))
            .collect();
    }
    if let Some(vis) = c.visibility {
        v["visibility"] = json!(choice_str(vis, "private"));
    }
    if let Some(cat) = c.category {
        v["category"] = json!(choice_str(cat, "workout"));
    }
    if c.big_body {
        v["body"] = json!(crate::common::incompressible(5000));
    }
    if let Some(ts) = c.timestamp {
        v["timestamp"] = json!(ts);
    }
    slots_json(&mut v, &c.slots);
    v
}

/// Text of the elements of the `small` slot: never part of the stored layout.
const SMALL_MARK: &str = "sm";

/// An `hstack` of `nodes` elements in all (texts `mark`) plus `buttons` buttons; `None`
/// when both are 0.
fn row(nodes: u8, buttons: u8, mark: &str) -> Option<Value> {
    if nodes == 0 && buttons == 0 {
        return None;
    }
    let texts = (1..nodes).map(|_| json!({"type": "text", "content": mark}));
    let buttons =
        (0..buttons).map(|i| json!({"type": "button", "label": "b", "action": format!("b{i}")}));
    Some(json!({"type": "hstack", "children": texts.chain(buttons).collect::<Vec<_>>()}))
}

fn nested(depth: usize) -> Value {
    (1..depth).fold(
        json!({"type": "text", "content": "d"}),
        |inner, _| json!({"type": "vstack", "children": [inner]}),
    )
}

fn slots_json(v: &mut Value, s: &Slots) {
    let (to, b) = s.buttons;
    let small_buttons = if matches!(to, BtnSlot::Small) { b } else { 0 };
    let trailing_buttons = b - small_buttons;
    let small = match s.small {
        Small::None => row(0, small_buttons, SMALL_MARK),
        Small::Ok(n) => row(n, small_buttons, SMALL_MARK),
        Small::Big => Some(json!({"type": "text", "content": crate::common::incompressible(4500)})),
    };
    let slots = [
        ("compactLeading", row(s.compact, 0, "c")),
        ("minimal", row(s.minimal, 0, "m")),
        ("islandCenter", row(s.center, 0, "i")),
        ("islandTrailing", row(0, trailing_buttons, "t")),
        ("small", small),
        (
            "lockScreen",
            s.lock.map(|deep| nested(if deep { 9 } else { 8 })),
        ),
    ];
    for (k, el) in slots {
        if let Some(el) = el {
            v[k] = el;
        }
    }
}

/// Writes the config files for `set_widget_config_from_path` into `dir` (the app's data
/// dir, which every case wipes: called after each `App::clean`).
fn write_cfg_files(dir: &std::path::Path) {
    std::fs::create_dir_all(dir).unwrap();
    for c in 0..3 {
        let cfg = config_json(&Cfg::Valid {
            content: c,
            state: None,
            preview: None,
        });
        std::fs::write(dir.join(format!("c{c}.json")), cfg.to_string()).unwrap();
    }
    std::fs::write(dir.join("bad.json"), "{").unwrap();
    std::fs::write(dir.join("notobj.json"), "\"config\"").unwrap();
    std::fs::create_dir_all(dir.join("dir.json")).unwrap();
}

/// Where [`write_cfg_files`] puts them: `<app data>/cfg` (the same dir for every app of
/// this process), set by the first case.
static CFG_DIR: std::sync::OnceLock<std::path::PathBuf> = std::sync::OnceLock::new();

/// A valid config outside every dir the command may read (a temp dir of its own).
fn outside_cfg() -> &'static std::path::Path {
    static DIR: std::sync::OnceLock<tempfile::TempDir> = std::sync::OnceLock::new();
    DIR.get_or_init(|| {
        let dir = tempfile::tempdir().unwrap();
        write_cfg_files(dir.path());
        dir
    })
    .path()
}

fn file_path(f: CfgFile) -> String {
    let name = match f {
        CfgFile::Preset(c) => format!("c{c}.json"),
        CfgFile::Missing => "missing.json".into(),
        CfgFile::Dir => "dir.json".into(),
        CfgFile::BadJson => "bad.json".into(),
        CfgFile::NotObject => "notobj.json".into(),
        CfgFile::Outside => return outside_cfg().join("c0.json").to_string_lossy().into_owned(),
    };
    CFG_DIR
        .get()
        .unwrap()
        .join(name)
        .to_string_lossy()
        .into_owned()
}

// ---- reference model --------------------------------------------------------------------

type Placement = (String, Option<String>);

#[derive(Clone, Debug, PartialEq)]
struct ConfigV {
    /// `None`: an unknown element (no `content`).
    content: Option<String>,
    state: Option<Map<String, Value>>,
    /// `preview.p`: stored and returned as is, never drawn outside a preview.
    preview: Option<String>,
}

impl ConfigV {
    /// What `get_widget_config` shows. A normal render (no `isPreview`) keeps the literal:
    /// `data.p` exists only in the preview layer.
    fn view(&self) -> Value {
        json!({
            "content": self.content, "state": self.state, "preview": self.preview,
            "render": self.content,
        })
    }
}

#[derive(Default)]
struct Model {
    /// (other group, key) → value.
    items: BTreeMap<(bool, String), String>,
    configs: BTreeMap<Placement, ConfigV>,
    /// `None` = cleared (stored as "").
    data: BTreeMap<Placement, Option<Value>>,
    instances: BTreeMap<String, Value>,
    state: BTreeMap<Placement, Map<String, Value>>,
    /// Registered template name → whether it has a title. Removed when unregistered.
    templates: BTreeMap<String, bool>,
    running: BTreeSet<String>,
    /// Island entries, oldest first (the last one is the pill).
    island: Vec<String>,
    last_ts: BTreeMap<String, u64>,
    /// Running activity id → title of the last applied content (its stored layout keeps
    /// it, a template's unresolved); the layout goes at `end`.
    titles: BTreeMap<String, String>,
    /// Receipt instance → widget id of its latest receipt.
    receipts: BTreeMap<String, String>,
    /// Every accepted receipt's instance, in order (the trace's receipt history).
    receipt_log: Vec<String>,
    /// Labels of windows the app ever opened (MockRuntime never reports one destroyed).
    labels: BTreeSet<String>,
    /// Built-in renderer windows: label → (widget id, placement id, in the app's own group).
    windows: BTreeMap<String, (String, String, bool)>,
    /// The trace feed, as [`trace_view`] shows it.
    trace: Vec<Value>,
    /// (own group, secret name) → value.
    secrets: BTreeMap<(bool, String), String>,
    /// The app clock, in ms since the case started.
    now: u64,
    /// Ended activities kept on the island until their dismissal: id → when it is due.
    ending: BTreeMap<String, u64>,
}

/// Whether the plugin journals (debug builds, or `WIDGET_DEBUG`).
fn trace_on() -> bool {
    cfg!(debug_assertions)
        || matches!(
            std::env::var("WIDGET_DEBUG").ok().as_deref(),
            Some("1" | "true" | "TRUE")
        )
}

/// `Ok(true)` for the app's own group, `Ok(false)` for another valid one, `Err` when the
/// group is rejected (Apple has one App Group).
fn own_group(g: Grp) -> Result<bool, ()> {
    match g {
        Grp::Default | Grp::Blank => Ok(true),
        Grp::Other if APPLE => Err(()),
        Grp::Other => Ok(false),
        Grp::Bad => Err(()),
    }
}

/// Request checks of an activity (before any template): id, title, actions, progress,
/// choices and the 4 KiB budget (`big_body`, a big `small`).
fn request_valid(c: &Content) -> bool {
    c.act.is_some()
        && !matches!(c.template, Some(None))
        && (c.template.is_some() || c.title.is_some())
        && c.actions <= 3
        && c.progress.is_none_or(|p| (0.0..=1.0).contains(&p))
        && !matches!(c.visibility, Some(Choice::Bad))
        && !matches!(c.category, Some(Choice::Bad))
        && !c.big_body
        && !matches!(c.slots.small, Small::Big)
}

/// Slots a valid request is warned about, in the order the plugin checks them: per slot
/// elements over its budget (compact 3, island regions 12), depth over 8, more than 4
/// buttons / toggles / links. The default layout never trips a limit.
fn warned_slots(s: &Slots) -> Vec<String> {
    let row = |nodes: u8, buttons: u8| {
        (nodes > 0 || buttons > 0).then(|| {
            let total = nodes.max(1) as usize + buttons as usize;
            (total, if total > 1 { 2 } else { 1 }, buttons as usize)
        })
    };
    let (to, b) = s.buttons;
    let small_buttons = if matches!(to, BtnSlot::Small) { b } else { 0 };
    let small = match s.small {
        Small::None => row(0, small_buttons),
        Small::Ok(n) => row(n, small_buttons),
        Small::Big => Some((1, 1, 0)),
    };
    let lock = s
        .lock
        .map(|deep| if deep { 9 } else { 8 })
        .map(|d| (d, d, 0));
    let shapes = [
        ("lockScreen", lock, None),
        ("small", small, None),
        ("compactLeading", row(s.compact, 0), Some(3)),
        ("minimal", row(s.minimal, 0), Some(3)),
        ("islandTrailing", row(0, b - small_buttons), Some(12)),
        ("islandCenter", row(s.center, 0), Some(12)),
    ];
    let mut out = Vec::new();
    for (slot, shape, max_nodes) in shapes {
        let Some((nodes, depth, interactive)) = shape else {
            continue;
        };
        let over = [
            max_nodes.is_some_and(|m| nodes > m),
            depth > 8,
            interactive > 4,
        ];
        out.extend(over.iter().filter(|o| **o).map(|_| slot.to_string()));
    }
    out
}

/// The activity-limit warnings a step logs: activity id → warned slots.
fn expected_warnings(n: &Names, a: &Action) -> BTreeMap<String, Vec<String>> {
    let c = match a {
        Action::Start(c) | Action::Update(c) => Some(c),
        Action::End {
            act: Some(act),
            final_content: Some(c),
            policy,
            ..
        } if c.act == Some(*act) && !matches!(policy, Some(Choice::Bad)) => Some(c),
        _ => None,
    };
    c.filter(|c| request_valid(c))
        .map(|c| (n.act(c.act), warned_slots(&c.slots)))
        .into_iter()
        .collect()
}

/// `Err(())` when the group is rejected; else whether it is another group's store.
fn group_ok(g: Grp) -> Result<bool, ()> {
    match g {
        Grp::Default | Grp::Blank => Ok(false),
        Grp::Other if APPLE => Err(()),
        // Windows keeps one widget_data.json (what Widgets Board reads): every group shares it.
        Grp::Other if cfg!(windows) => Ok(false),
        Grp::Other => Ok(true),
        Grp::Bad => Err(()),
    }
}

/// Valid placement, or `Err` for an invalid widget id / instance.
fn placement(n: &Names, id: Id, inst: Inst) -> Result<Placement, ()> {
    let Id::W(w) = id else { return Err(()) };
    let inst = match inst {
        Inst::None | Inst::Blank => None,
        Inst::P(p) => Some(format!("p{p}")),
        Inst::Bad => return Err(()),
    };
    Ok((n.widget(w), inst))
}

fn scoped((w, i): &Placement) -> String {
    match i {
        Some(i) => format!("{w}#{i}"),
        None => w.clone(),
    }
}

/// `$inc` / `$dec`: integers stay integers while they fit `i64`, otherwise the float sum;
/// anything else starts from 0.
fn step_num(cur: Option<&Value>, d: i64) -> Value {
    match cur.and_then(Value::as_number) {
        Some(n) => match n.as_i64() {
            Some(i) => i
                .checked_add(d)
                .map_or_else(|| Value::from(i as f64 + d as f64), Value::from),
            None => Value::from(n.as_f64().unwrap() + d as f64),
        },
        None => Value::from(d),
    }
}

impl Model {
    fn defaults(&self, p: &Placement) -> Option<Map<String, Value>> {
        let own = p.1.as_ref().and_then(|_| self.configs.get(p));
        own.or_else(|| self.configs.get(&(p.0.clone(), None)))
            .and_then(|c| c.state.clone())
    }

    fn merged(&self, p: &Placement) -> Map<String, Value> {
        let mut out = self.defaults(p).unwrap_or_default();
        let widget = (p.0.clone(), None);
        let mut layers = vec![self.state.get(&widget)];
        if p.1.is_some() {
            layers.push(self.state.get(p));
        }
        for l in layers.into_iter().flatten() {
            out.extend(l.clone());
        }
        out
    }

    /// The content a surface receives, or `Err` when the request is rejected:
    /// validation first (a templated request as sent), then the stored template.
    fn prepare(&self, n: &Names, c: &Content) -> Result<(String, String), ()> {
        if !request_valid(c) {
            return Err(());
        }
        let id = n.act(c.act);
        let own = c.title.map(|t| format!("T{t}"));
        let title = match c.template {
            Some(t) => {
                let has_title = *self.templates.get(&n.tpl(t)).ok_or(())?;
                own.unwrap_or_else(|| {
                    // Stored unresolved: the renderer fills `{{data.name}}` (ADR 0012).
                    if has_title {
                        "Tpl {{data.name}}".to_string()
                    } else {
                        String::new()
                    }
                })
            }
            None => own.unwrap_or_default(),
        };
        Ok((id, title))
    }

    /// Apply the step to the model and return the expected (projected) response, or
    /// `None` when the step is not observable deterministically (it is then not run).
    fn apply(&mut self, n: &Names, a: &Action) -> Option<Result<Value, ()>> {
        use Action::*;
        Some(match a {
            SetItems { key, value, group } => group_ok(*group).map(|other| {
                self.items.insert((other, n.key(*key)), format!("v{value}"));
                json!(true)
            }),
            GetItems { key, group } => {
                group_ok(*group).map(|other| json!(self.items.get(&(other, n.key(*key)))))
            }
            SetConfig {
                id,
                inst,
                config,
                skip_reload,
            } => {
                let Ok(p) = placement(n, *id, *inst) else {
                    return Some(Err(()));
                };
                let v = match config {
                    Cfg::Valid {
                        content,
                        state,
                        preview,
                    } => ConfigV {
                        content: Some(format!("c{content}")),
                        state: state
                            .as_ref()
                            .map(|s| json!(s).as_object().unwrap().clone()),
                        preview: preview.map(|p| format!("p{p}")),
                    },
                    Cfg::UnknownElement => ConfigV {
                        content: None,
                        state: None,
                        preview: None,
                    },
                    Cfg::NotObject => return Some(Err(())),
                };
                Ok(self.set_config(p, v, *skip_reload))
            }
            ConfigFromPath {
                id,
                inst,
                file,
                skip_reload,
            } => placement(n, *id, *inst).and_then(|p| match file {
                CfgFile::Preset(c) => Ok(self.set_config(
                    p,
                    ConfigV {
                        content: Some(format!("c{c}")),
                        state: None,
                        preview: None,
                    },
                    *skip_reload,
                )),
                _ => Err(()),
            }),
            GetConfig { id, inst } => {
                placement(n, *id, *inst).map(|p| match self.configs.get(&p) {
                    Some(c) => c.view(),
                    None => Value::Null,
                })
            }
            SetData { id, inst, data } => placement(n, *id, *inst).and_then(|p| {
                let v = match data {
                    Data::Null => None,
                    Data::Obj(_) => Some(data_json(data)),
                    Data::Oversize => return Err(()),
                };
                self.data.insert(p, v);
                Ok(json!(true))
            }),
            SetInstances { id, list } => placement(n, *id, Inst::None).and_then(|(w, _)| {
                if !matches!(list, Instances::Ok(_) | Instances::Empty) {
                    return Err(());
                }
                self.instances.insert(w, instances_json(list));
                Ok(json!(true))
            }),
            SetState { id, inst, patch } => placement(n, *id, *inst).and_then(|p| {
                match patch {
                    Patch::NotObject => return Err(()),
                    Patch::Null => {
                        self.state.remove(&p);
                    }
                    Patch::Ops(ops) => {
                        let cur = self.merged(&p);
                        let layer = self.state.entry(p.clone()).or_default();
                        for (k, v) in patch_map(ops) {
                            let now = cur.get(&k);
                            let next = match v.as_str() {
                                _ if v.is_null() => {
                                    layer.remove(&k);
                                    continue;
                                }
                                Some("$toggle") => Value::Bool(now != Some(&Value::Bool(true))),
                                Some("$inc") => step_num(now, 1),
                                Some("$dec") => step_num(now, -1),
                                _ => v,
                            };
                            layer.insert(k, next);
                        }
                    }
                }
                Ok(Value::Object(self.merged(&p)))
            }),
            GetState { id, inst } => {
                placement(n, *id, *inst).map(|p| Value::Object(self.merged(&p)))
            }
            RegisterTemplate { name, layout } => {
                if name.is_none() {
                    return Some(Err(()));
                }
                let key = n.tpl(*name);
                match layout {
                    Tpl::Null => {
                        self.templates.remove(&key);
                    }
                    Tpl::Obj { title } => {
                        self.templates.insert(key, *title);
                    }
                    Tpl::NotObject => return Some(Err(())),
                }
                Ok(json!(true))
            }
            Start(c) => self.prepare(n, c).map(|(id, title)| {
                self.write_activity(&id);
                if !self.running.contains(&id) {
                    self.last_ts.remove(&id);
                    // An ending one starts again in its island place; its dismissal goes.
                    if self.ending.remove(&id).is_none() {
                        self.island.push(id.clone());
                    }
                    self.running.insert(id.clone());
                }
                if let Some(ts) = c.timestamp {
                    self.last_ts.insert(id.clone(), ts);
                }
                self.titles.insert(id.clone(), title);
                json!({"id": id, "surface": "desktop"})
            }),
            Update(c) => self
                .prepare(n, c)
                .and_then(|(id, title)| self.update(&id, title, c.timestamp)),
            End {
                act,
                final_content,
                policy,
                dismiss_after_ms,
            } => {
                let delay = dismiss_after_ms.filter(|ms| *ms > 0);
                let id = act.map(|_| n.act(*act)).ok_or(());
                let final_ok = match final_content {
                    Some(c) if c.act != *act => Err(()),
                    Some(c) => self.prepare(n, c).map(|t| Some((t.1, c.timestamp))),
                    None => Ok(None),
                };
                match (id, policy, final_ok) {
                    (Ok(id), None | Some(Choice::Valid), Ok(fin)) => {
                        if let Some((title, ts)) = fin {
                            let _ = self.update(&id, title, ts);
                        }
                        let was = self.running.remove(&id);
                        if was {
                            self.last_ts.remove(&id);
                            self.titles.remove(&id);
                            match delay {
                                // Off the list now, on the island until the job dismisses it.
                                Some(ms) => {
                                    self.ending.insert(id, self.now + ms);
                                }
                                None => self.island.retain(|x| *x != id),
                            }
                        }
                        Ok(json!(was))
                    }
                    _ => Err(()),
                }
            }
            ListActivities => Ok(json!(self.running)),
            Island { expanded, focus } => {
                // Expanding starts the hover poller's collapse timer (story:
                // tests/it/story_island.rs); the model keeps the island collapsed.
                if *expanded == Some(true) && !self.island.is_empty() {
                    return None;
                }
                if self.island.is_empty() {
                    Ok(Value::Null)
                } else {
                    if let Some(f) = focus {
                        let id = n.act(Some(*f));
                        if let Some(i) = self.island.iter().position(|x| *x == id) {
                            let e = self.island.remove(i);
                            self.island.push(e);
                        }
                    }
                    Ok(self.island_view())
                }
            }
            Query(q) => match q {
                self::Query::WidgetPushToken(g) => group_ok(*g).map(|_| Value::Null),
                self::Query::PushToStartToken => Ok(Value::Null),
                // Desktop has no APNs token.
                self::Query::ActivityPushToken(a) => a.map(|_| Value::Null).ok_or(()),
                self::Query::CanPromote => Ok(json!(true)),
                self::Query::OpenPromotionSettings => Ok(json!(false)),
                // Desktop activities are windows: nothing to grant.
                self::Query::ActivityPermission(_) => Ok(json!("granted")),
                self::Query::RequestWidget => Err(()),
                self::Query::ReloadAll | self::Query::ReloadKind | self::Query::RegisterWidgets => {
                    Ok(json!(true))
                }
                self::Query::WatchStatus => Ok(json!({
                    "supported": false, "paired": false, "watchAppInstalled": false,
                    "mirroring": false, "lastError": null,
                })),
            },
            Poll(g) => group_ok(*g).map(|_| json!([])),
            // A group the app refuses is `Invalid` (ADR 0012 structure 16).
            Tap { group, .. } => own_group(*group).map(|_| json!(true)),
            Receipt {
                widget,
                inst,
                bad_group,
            } => {
                if *bad_group {
                    Err(())
                } else {
                    let i = n.receipt_inst(*inst);
                    self.receipts.insert(i.clone(), n.widget(*widget));
                    self.receipt_log.push(i.clone());
                    self.push_trace(json!({"kind": "render", "instance": i}));
                    Ok(json!(true))
                }
            }
            OpenWindow {
                label,
                id,
                inst,
                url,
                group,
            } => {
                let Ok((widget, inst)) = placement(n, *id, *inst) else {
                    return Some(Err(()));
                };
                let Some(label) = label else {
                    return Some(Err(()));
                };
                // The built-in renderer (no url) reads a group: resolved like everywhere.
                if (!matches!(url, WinUrl::Page) || !matches!(group, Grp::Default))
                    && own_group(*group).is_err()
                {
                    return Some(Err(()));
                }
                let label = n.label(Some(*label));
                self.labels.insert(label.clone());
                if !matches!(url, WinUrl::Page) {
                    let placement = inst.unwrap_or_else(|| label.clone());
                    // A window is listed in its own group only (`getActiveWidgets(group)`, ADR 0008).
                    let own = own_group(*group) == Ok(true);
                    self.windows.insert(label, (widget, placement, own));
                }
                Ok(json!(true))
            }
            CloseWindow { label } => {
                let label = n.label(*label);
                self.windows.remove(&label);
                Ok(json!(self.labels.contains(&label)))
            }
            Trace { group, since } => own_group(*group).map(|own| {
                let events = match since {
                    Since::Future => vec![],
                    // `Last`: a non-empty suffix (see `same`).
                    Since::None | Since::Last => self.trace.clone(),
                };
                json!({"events": events, "receipts": if own { self.receipt_history() } else { vec![] }})
            }),
            FlushTrace => Ok(json!(true)),
            Diagnostics(g) => own_group(*g).map(|own| {
                if own {
                    json!(self.receipts)
                } else {
                    json!({})
                }
            }),
            ActiveWidgets(g) => own_group(*g).map(|own| json!(self.active(own))),
            SetSecret { name, value, group } => own_group(*group).and_then(|own| {
                let (SecretName::Ok(k), SecretValue::Ok(_)) = (name, value) else {
                    return Err(());
                };
                self.secrets
                    .insert((own, format!("s{k}")), secret_value(n, *value));
                Ok(Value::Null)
            }),
            DeleteSecret { name, group } => own_group(*group).and_then(|own| {
                let SecretName::Ok(k) = name else {
                    return Err(());
                };
                Ok(json!(self.secrets.remove(&(own, format!("s{k}"))).is_some()))
            }),
            MissingArgs(_) => Err(()),
            Advance(ms) => {
                self.now += ms;
                let now = self.now;
                let due: Vec<String> = self
                    .ending
                    .iter()
                    .filter(|(_, at)| **at <= now)
                    .map(|(id, _)| id.clone())
                    .collect();
                for id in due {
                    self.ending.remove(&id);
                    self.island.retain(|x| *x != id);
                }
                Ok(Value::Null)
            }
            ListenerReenters => Ok(Value::Null),
        })
    }

    /// `set_widget_config` of a valid config: the response, and the trace's config + reload.
    fn set_config(&mut self, p: Placement, v: ConfigV, skip_reload: bool) -> Value {
        let written = self.configs.get(&p) != Some(&v);
        self.push_trace(json!({"kind": "configSet", "widgetId": scoped(&p), "changed": written}));
        self.push_trace(json!({"kind": "reload", "performed": written && !skip_reload}));
        self.configs.insert(p, v);
        let reload = match (written, skip_reload) {
            (true, false) => "ok",
            _ => "skipped",
        };
        json!({
            "written": written,
            "reload": reload,
            "skip": (!written).then_some("unchanged"),
        })
    }

    /// An activity's layout written as the config of `activity.<id>` (no reload). Whether
    /// the bytes changed depends on the whole layout: not predicted.
    fn write_activity(&mut self, id: &str) {
        self.push_trace(json!({"kind": "configSet", "widgetId": format!("activity.{id}")}));
        self.push_trace(json!({"kind": "reload", "performed": false}));
    }

    fn push_trace(&mut self, e: Value) {
        if trace_on() {
            self.trace.push(e);
        }
    }

    fn receipt_history(&self) -> Vec<String> {
        let mut v = self.receipt_log.clone();
        v.sort();
        v
    }

    /// `(widgetId, placement)` of the active widgets of a group (`own`: the app's): its open
    /// windows, plus the receipts of the app's own group.
    fn active(&self, own: bool) -> BTreeSet<(String, String)> {
        let mut out: BTreeSet<_> = self
            .windows
            .values()
            .filter(|(_, _, o)| *o == own)
            .map(|(w, p, _)| (w.clone(), p.clone()))
            .collect();
        if own {
            out.extend(self.receipts.iter().map(|(i, w)| (w.clone(), i.clone())));
        }
        out
    }

    fn update(&mut self, id: &str, title: String, ts: Option<u64>) -> Result<Value, ()> {
        if !self.running.contains(id) {
            return Err(());
        }
        if let Some(ts) = ts {
            if self.last_ts.get(id).is_some_and(|last| ts < *last) {
                return Ok(json!(false));
            }
            self.last_ts.insert(id.into(), ts);
        }
        self.write_activity(id);
        self.titles.insert(id.into(), title);
        Ok(json!(true))
    }

    /// What the island shows: the pill first, then up to three minimal activities.
    fn island_view(&self) -> Value {
        let ids: Vec<&String> = self.island.iter().rev().take(4).collect();
        json!({"expanded": false, "ids": ids})
    }
}

// ---- the system ---------------------------------------------------------------------------

/// `last_ts`: the newest trace entry's `ts` the app saw (for `Since::Last`).
fn args_of(n: &Names, a: &Action, last_ts: u64) -> (&'static str, Value) {
    use Action::*;
    let mut args = json!({});
    let cmd = match a {
        SetItems { key, value, group } => {
            args = json!({"key": n.key(*key), "value": format!("v{value}")});
            group_arg(&mut args, *group);
            "set_items"
        }
        GetItems { key, group } => {
            args = json!({"key": n.key(*key)});
            group_arg(&mut args, *group);
            "get_items"
        }
        SetConfig {
            id,
            inst,
            config,
            skip_reload,
        } => {
            args = json!({"widgetId": n.id(*id), "config": config_json(config), "skipReload": skip_reload});
            inst_arg(&mut args, *inst);
            "set_widget_config"
        }
        GetConfig { id, inst } => {
            args = json!({"widgetId": n.id(*id)});
            inst_arg(&mut args, *inst);
            "get_widget_config"
        }
        SetData { id, inst, data } => {
            args = json!({"widgetId": n.id(*id), "data": data_json(data), "skipReload": true});
            inst_arg(&mut args, *inst);
            "set_widget_data"
        }
        SetInstances { id, list } => {
            args = json!({"widgetId": n.id(*id), "instances": instances_json(list)});
            "set_widget_instances"
        }
        SetState { id, inst, patch } => {
            let patch = match patch {
                Patch::Null => Value::Null,
                Patch::Ops(ops) => Value::Object(patch_map(ops)),
                Patch::NotObject => json!([1]),
            };
            args = json!({"widgetId": n.id(*id), "patch": patch, "skipReload": true});
            inst_arg(&mut args, *inst);
            "set_widget_state"
        }
        GetState { id, inst } => {
            args = json!({"widgetId": n.id(*id)});
            inst_arg(&mut args, *inst);
            "get_widget_state"
        }
        RegisterTemplate { name, layout } => {
            args = json!({"name": n.tpl(*name), "layout": template_json(layout)});
            "register_activity_template"
        }
        Start(c) => {
            args = json!({"content": content_json(n, c)});
            "start_activity"
        }
        Update(c) => {
            args = json!({"content": content_json(n, c)});
            "update_activity"
        }
        End {
            act,
            final_content,
            policy,
            dismiss_after_ms,
        } => {
            args = json!({"id": n.act(*act)});
            if let Some(c) = final_content {
                args["content"] = content_json(n, c);
            }
            if let Some(p) = policy {
                args["dismissalPolicy"] = json!(choice_str(*p, "immediate"));
            }
            if let Some(ms) = dismiss_after_ms {
                args["dismissAfterMs"] = json!(ms);
            }
            "end_activity"
        }
        ListActivities => "list_activities",
        Island { expanded, focus } => {
            args = json!({"expanded": expanded, "focus": focus.map(|f| n.act(Some(f)))});
            "activity_island"
        }
        Query(q) => match q {
            self::Query::WidgetPushToken(g) => {
                group_arg(&mut args, *g);
                "get_widget_push_token"
            }
            self::Query::PushToStartToken => "get_activity_push_to_start_token",
            self::Query::ActivityPushToken(a) => {
                args = json!({"id": n.act(*a)});
                "get_activity_push_token"
            }
            self::Query::CanPromote => "can_promote_activities",
            self::Query::OpenPromotionSettings => "open_activity_promotion_settings",
            self::Query::ActivityPermission(false) => "check_activity_permission",
            self::Query::ActivityPermission(true) => "request_activity_permission",
            self::Query::RequestWidget => "request_widget",
            self::Query::ReloadAll => "reload_all_timelines",
            self::Query::ReloadKind => {
                args = json!({"ofKind": n.widget(0)});
                "reload_timelines"
            }
            self::Query::RegisterWidgets => {
                args = json!({"widgets": [n.widget(0)]});
                "set_register_widget"
            }
            self::Query::WatchStatus => "get_watch_status",
        },
        Poll(g) => {
            group_arg(&mut args, *g);
            "poll_pending_actions"
        }
        Tap {
            action,
            payload,
            widget,
            group,
        } => {
            args = json!({"action": format!("tap{action}"), "payload": payload.map(|p| format!("p{p}"))});
            if let Some(w) = widget {
                args["widgetId"] = json!(n.id(*w));
            }
            group_arg(&mut args, *group);
            "widget_action"
        }
        Receipt {
            widget,
            inst,
            bad_group,
        } => {
            args = json!({"receipt": {
                "widgetId": n.widget(*widget),
                "group": if *bad_group { "bad/group" } else { DEFAULT_GROUP },
                "instance": n.receipt_inst(*inst),
                "nonce": 0,
                "source": "prefs",
                "ts": 0,
            }});
            "report_receipt"
        }
        OpenWindow {
            label,
            id,
            inst,
            url,
            group,
        } => {
            let label = label.map_or_else(|| "bad label!".to_string(), |l| n.label(Some(l)));
            let mut config =
                json!({"label": label, "width": 160, "height": 160, "widgetId": n.id(*id)});
            inst_arg(&mut config, *inst);
            group_arg(&mut config, *group);
            match url {
                WinUrl::None => {}
                WinUrl::Page => config["url"] = json!("widget.html"),
                WinUrl::Blank => config["url"] = json!(""),
            }
            args = json!({ "config": config });
            "create_widget_window"
        }
        CloseWindow { label } => {
            args = json!({"label": n.label(*label)});
            "close_widget_window"
        }
        ConfigFromPath {
            id,
            inst,
            file,
            skip_reload,
        } => {
            args =
                json!({"path": file_path(*file), "widgetId": n.id(*id), "skipReload": skip_reload});
            inst_arg(&mut args, *inst);
            "set_widget_config_from_path"
        }
        Trace { group, since } => {
            group_arg(&mut args, *group);
            match since {
                Since::None => {}
                Since::Last => args["sinceMs"] = json!(last_ts),
                // Number.MAX_SAFE_INTEGER: far past any entry.
                Since::Future => args["sinceMs"] = json!(9_007_199_254_740_991u64),
            }
            "get_widget_trace"
        }
        FlushTrace => "flush_widget_trace",
        Diagnostics(g) => {
            group_arg(&mut args, *g);
            "get_widget_diagnostics"
        }
        ActiveWidgets(g) => {
            group_arg(&mut args, *g);
            "get_active_widgets"
        }
        SetSecret { name, value, group } => {
            args = json!({"name": secret_name_arg(*name), "value": secret_value(n, *value)});
            group_arg(&mut args, *group);
            "set_widget_secret"
        }
        DeleteSecret { name, group } => {
            args = json!({"name": secret_name_arg(*name)});
            group_arg(&mut args, *group);
            "delete_widget_secret"
        }
        MissingArgs(cmd) => cmd,
        // Not commands: `run_case` does these itself.
        Advance(_) | ListenerReenters => unreachable!(),
    };
    (cmd, args)
}

/// Trace entries as the model keeps them: config writes (`changed` only for widget
/// configs), reloads, renders; transport writes are left out.
fn trace_view(events: &Value) -> Vec<Value> {
    events
        .as_array()
        .unwrap()
        .iter()
        .filter_map(|e| match e["kind"].as_str().unwrap() {
            "write" => None,
            "configSet" if e["widgetId"].as_str().unwrap().starts_with("activity.") => {
                Some(json!({"kind": "configSet", "widgetId": e["widgetId"]}))
            }
            "configSet" => Some(
                json!({"kind": "configSet", "widgetId": e["widgetId"], "changed": e["changed"]}),
            ),
            "reload" => Some(json!({"kind": "reload", "performed": e["performed"]})),
            "render" => Some(json!({"kind": "render", "instance": e["instance"]})),
            k => Some(json!({ "kind": k })),
        })
        .collect()
}

/// `get_widget_diagnostics` as instance → widget id (this case's receipts only).
fn diag_view(n: &Names, v: &Value) -> Value {
    let m: BTreeMap<String, String> = v
        .as_array()
        .unwrap()
        .iter()
        .filter(|r| r["instance"].as_str().unwrap().starts_with(&n.ns))
        .map(|r| {
            (
                r["instance"].as_str().unwrap().into(),
                r["widgetId"].as_str().unwrap().into(),
            )
        })
        .collect();
    json!(m)
}

/// `get_active_widgets` as a set of (widget id, placement) of this case.
fn active_view(n: &Names, v: &Value) -> Value {
    let s: BTreeSet<(String, String)> = v
        .as_array()
        .unwrap()
        .iter()
        .filter(|a| a["widgetId"].as_str().unwrap().starts_with(&n.ns))
        .map(|a| {
            (
                a["widgetId"].as_str().unwrap().into(),
                a["instance"].as_str().unwrap_or("").into(),
            )
        })
        .collect();
    json!(s)
}

/// The part of a response the model predicts.
fn project(n: &Names, a: &Action, v: Value) -> Value {
    match a {
        Action::Trace { .. } => {
            let mut receipts: Vec<String> = v["receipts"]
                .as_array()
                .unwrap()
                .iter()
                .map(|r| r["instance"].as_str().unwrap().to_string())
                .filter(|i| i.starts_with(&n.ns))
                .collect();
            receipts.sort();
            json!({"events": trace_view(&v["events"]), "receipts": receipts})
        }
        Action::Diagnostics(_) => diag_view(n, &v),
        Action::ActiveWidgets(_) => active_view(n, &v),
        Action::SetConfig { .. } | Action::ConfigFromPath { .. } => json!({
            "written": v["written"],
            "reload": v["reload"]["outcome"],
            "skip": v.get("skip").map(|s| s["reason"].clone()),
        }),
        Action::GetConfig { .. } if !v.is_null() => {
            let render = resolve(
                &v,
                &ResolveContext {
                    data: v.get("data"),
                    ..Default::default()
                },
            );
            json!({
                "content": v["small"]["content"], "state": v.get("state"),
                "preview": v.pointer("/preview/p"), "render": render["small"]["content"],
            })
        }
        Action::Start(_) => json!({"id": v["id"], "surface": v["surface"]}),
        Action::Island { .. } if !v.is_null() => json!({
            "expanded": v["expanded"],
            "ids": v["activities"].as_array().unwrap().iter().map(|a| a["id"].clone()).collect::<Vec<_>>(),
        }),
        _ => v,
    }
}

/// The event a successful step must emit: (name, payload check).
fn expected_event(
    n: &Names,
    a: &Action,
    resp: &Value,
    changed_item: bool,
) -> Option<(&'static str, Value)> {
    let group_of = |g: Grp| match g {
        Grp::Other if !APPLE => "group.other.test",
        Grp::Other | Grp::Bad => "",
        _ => DEFAULT_GROUP,
    };
    let inst_of = |i: Inst| match i {
        Inst::P(p) => json!(format!("p{p}")),
        _ => Value::Null,
    };
    match a {
        Action::SetItems { group, .. } if changed_item => {
            Some(("widget-update", json!(group_of(*group))))
        }
        Action::SetConfig {
            id, inst, config, ..
        } => {
            let p = placement(n, *id, *inst).ok()?;
            let content = match config {
                Cfg::Valid { content, .. } => json!(format!("c{content}")),
                Cfg::UnknownElement => Value::Null,
                Cfg::NotObject => return None,
            };
            Some((
                "widget-config-push",
                json!({"widgetId": scoped(&p), "content": content}),
            ))
        }
        Action::ConfigFromPath {
            id,
            inst,
            file: CfgFile::Preset(c),
            ..
        } => Some((
            "widget-config-push",
            json!({"widgetId": scoped(&placement(n, *id, *inst).ok()?), "content": format!("c{c}")}),
        )),
        Action::SetData { id, inst, data, .. } => Some((
            "widget-data-push",
            json!({"widgetId": n.id(*id), "instance": inst_of(*inst), "data": data_json(data)}),
        )),
        Action::SetState { id, inst, .. } => Some((
            "widget-state-changed",
            json!({"widgetId": n.id(*id), "instance": inst_of(*inst), "state": resp}),
        )),
        Action::Tap {
            action,
            payload,
            widget,
            group,
        } => Some((
            "widget-action",
            json!({
                "action": format!("tap{action}"),
                "payload": payload.map(|p| format!("p{p}")),
                "widgetId": widget.map(|w| n.id(w)).unwrap_or_default(),
                "group": group_of(*group),
            }),
        )),
        _ => None,
    }
}

/// The fields of an event payload the expectation names.
fn event_view(name: &str, p: &Value) -> Value {
    match name {
        "widget-config-push" => {
            json!({"widgetId": p["widgetId"], "content": p["config"]["small"]["content"]})
        }
        "widget-data-push" | "widget-state-changed" => {
            let key = if name == "widget-data-push" {
                "data"
            } else {
                "state"
            };
            json!({"widgetId": p["widgetId"], "instance": p["instance"], key: p[key]})
        }
        "widget-action" => {
            json!({"action": p["action"], "payload": p["payload"], "widgetId": p["widgetId"], "group": p["group"]})
        }
        _ => p.clone(),
    }
}

fn get(app: &App, cmd: &str, args: Value) -> Value {
    app.call(cmd, args)
        .unwrap_or_else(|e| panic!("{cmd} failed: {e}"))
}

/// The JSON stored under `key` (`None` when missing, `Some(Null)` when empty).
fn stored(app: &App, key: &str) -> Option<Value> {
    match get(app, "get_items", json!({ "key": key })) {
        Value::Null => None,
        Value::String(s) if s.is_empty() => Some(Value::Null),
        Value::String(s) => Some(serde_json::from_str(&s).unwrap()),
        v => panic!("get_items {key}: {v}"),
    }
}

/// Observable state equals the model's.
/// Trace entries the ring holds at most (transport writes included).
const TRACE_RING: usize = 200;

/// `got` (projected trace) against the model's feed: equal, or, once the ring is full,
/// the newest part of it.
fn trace_matches(got: &[Value], raw_len: usize, want: &[Value]) -> bool {
    if raw_len >= TRACE_RING {
        want.ends_with(got)
    } else {
        got == want
    }
}

/// Observable state equals the model's. Returns the newest trace entry's `ts`.
fn check_invariants(app: &App, n: &Names, m: &Model) -> Result<u64, String> {
    macro_rules! eq {
        ($got:expr, $want:expr, $($what:tt)*) => {{
            let (got, want) = ($got, $want);
            if got != want {
                return Err(format!("{}: got {got:?}, model {want:?}", format!($($what)*)));
            }
        }};
    }
    let placements: Vec<Placement> = (0..2)
        .flat_map(|w| {
            [None, Some("p0".to_string()), Some("p1".to_string())].map(|i| (n.widget(w), i))
        })
        .collect();
    for p in &placements {
        let mut args = json!({"widgetId": p.0});
        if let Some(i) = &p.1 {
            args["instance"] = json!(i);
        }
        eq!(
            get(app, "get_widget_state", args.clone()),
            Value::Object(m.merged(p)),
            "state {p:?}"
        );
        let cfg = project(
            n,
            &Action::GetConfig {
                id: Id::Bad,
                inst: Inst::None,
            },
            get(app, "get_widget_config", args),
        );
        let want = m.configs.get(p).map_or(Value::Null, ConfigV::view);
        eq!(cfg, want, "config {p:?}");
        let key = format!("data:{}", scoped(p));
        eq!(
            stored(app, &key),
            m.data.get(p).map(|d| d.clone().unwrap_or(Value::Null)),
            "stored {key}"
        );
    }
    for w in 0..2 {
        let w = n.widget(w);
        eq!(
            stored(app, &format!("instances:{w}")),
            m.instances.get(&w).cloned(),
            "instances of {w}"
        );
    }
    for t in 0..2 {
        let key = format!("activity-template:{}", n.tpl(Some(t)));
        let registered = stored(app, &key).is_some_and(|v| !v.is_null());
        eq!(
            registered,
            m.templates.contains_key(&n.tpl(Some(t))),
            "{key} registered"
        );
    }
    let dismissals: BTreeSet<String> =
        tauri_plugin_widgets::test_support::pending(app.app.handle())
            .into_iter()
            .filter_map(|(k, _)| match k {
                tauri_plugin_widgets::test_support::JobKey::DismissActivity(id)
                    if id.starts_with(&n.ns) =>
                {
                    Some(id)
                }
                _ => None,
            })
            .collect();
    eq!(
        dismissals,
        m.ending.keys().cloned().collect::<BTreeSet<_>>(),
        "pending dismissals"
    );
    // An activity neither running nor ending has no store keys left (ADR 0012 structure 4).
    for a in 0..3 {
        let id = n.act(Some(a));
        if !m.running.contains(&id) && !m.ending.contains_key(&id) {
            eq!(
                get(
                    app,
                    "get_widget_config",
                    json!({"widgetId": format!("activity.{id}")})
                ),
                Value::Null,
                "config of the gone activity {id}"
            );
        }
    }
    let running: Vec<String> =
        serde_json::from_value(get(app, "list_activities", json!({}))).unwrap();
    let ours: BTreeSet<String> = running
        .into_iter()
        .filter(|id| id.starts_with(&n.ns))
        .collect();
    eq!(json!(ours), json!(m.running), "list_activities");
    let island = get(app, "activity_island", json!({}));
    let want = if m.island.is_empty() {
        Value::Null
    } else {
        m.island_view()
    };
    eq!(
        project(
            n,
            &Action::Island {
                expanded: None,
                focus: None
            },
            island
        ),
        want,
        "island"
    );
    for (id, title) in &m.titles {
        let cfg = get(
            app,
            "get_widget_config",
            json!({"widgetId": format!("activity.{id}")}),
        )
        .to_string();
        let shows = title.is_empty() || cfg.contains(&format!("\"content\":\"{title}\""));
        eq!(shows, true, "activity {id} layout shows {title:?}: {cfg}");
        // `small` is its own slot: never part of the layout.
        let small = cfg.contains(&format!("\"content\":\"{SMALL_MARK}\""));
        eq!(
            small,
            false,
            "activity {id} layout holds the small slot: {cfg}"
        );
    }
    eq!(
        diag_view(n, &get(app, "get_widget_diagnostics", json!({}))),
        json!(m.receipts),
        "diagnostics"
    );
    eq!(
        active_view(n, &get(app, "get_active_widgets", json!({}))),
        json!(m.active(true)),
        "active widgets"
    );
    let trace = get(app, "get_widget_trace", json!({}));
    let raw = trace["events"].as_array().unwrap();
    let got = trace_view(&trace["events"]);
    if !trace_matches(&got, raw.len(), &m.trace) {
        return Err(format!("trace: got {got:?}, model {:?}", m.trace));
    }
    Ok(raw.last().map_or(0, |e| e["ts"].as_u64().unwrap()))
}

/// The response matches the model's. `get_widget_trace` since the newest `ts` seen: the
/// entries of that millisecond, i.e. a non-empty newest part of the feed.
fn same(a: &Action, got: &Result<Value, ()>, want: &Result<Value, ()>) -> bool {
    match (a, got, want) {
        (
            Action::Trace {
                since: Since::Last, ..
            },
            Ok(g),
            Ok(w),
        ) => {
            let (ge, we) = (
                g["events"].as_array().unwrap(),
                w["events"].as_array().unwrap(),
            );
            g["receipts"] == w["receipts"] && we.ends_with(ge) && (we.is_empty() || !ge.is_empty())
        }
        (Action::Trace { .. }, Ok(g), Ok(w)) => {
            let raw = g["events"].as_array().unwrap().len();
            g["receipts"] == w["receipts"]
                && trace_matches(
                    g["events"].as_array().unwrap(),
                    raw,
                    w["events"].as_array().unwrap(),
                )
        }
        _ => got == want,
    }
}

/// The trace file `flush_widget_trace` wrote, as [`trace_view`] shows it.
fn flushed_trace(app: &App) -> Option<Vec<Value>> {
    let dir = app.app.path().app_data_dir().unwrap();
    let raw = std::fs::read_to_string(tauri_plugin_widgets::trace::trace_path(&dir)).ok()?;
    Some(trace_view(&serde_json::from_str(&raw).unwrap()))
}

/// Where a secret value of this case shows up, if anywhere: the IPC answer (errors
/// included), an event, a log line, or a file the plugin wrote (store, receipts, trace,
/// window state) other than the secret store itself.
fn secret_leak(
    n: &Names,
    got: &Result<Value, Value>,
    events: &[Event],
    lines: &[log::Line],
) -> Option<String> {
    let mark = format!("{}-P4SECRET", n.ns);
    let answer = match got {
        Ok(v) | Err(v) => v.to_string(),
    };
    if answer.contains(&mark) {
        return Some("the IPC answer".into());
    }
    if let Some(e) = events
        .iter()
        .find(|e| e.payload.to_string().contains(&mark))
    {
        return Some(format!("event {}", e.name));
    }
    if lines.iter().any(|l| l.message.contains(&mark)) {
        return Some("a log line".into());
    }
    let mut stack = vec![sandbox().to_path_buf()];
    while let Some(dir) = stack.pop() {
        for e in std::fs::read_dir(&dir).into_iter().flatten().flatten() {
            let p = e.path();
            if p.is_dir() {
                stack.push(p);
            } else if !p.to_string_lossy().contains("widget-secrets")
                && String::from_utf8_lossy(&std::fs::read(&p).unwrap_or_default()).contains(&mark)
            {
                return Some(format!("file {}", p.display()));
            }
        }
    }
    None
}

/// Each `widget-lifecycle` event of a step went out once, and every sync the re-entrant
/// listener made from inside one returned (ADR 0012 core 1).
fn lifecycle_once(
    events: &[Event],
    synced: &std::sync::mpsc::Receiver<Result<usize, String>>,
) -> Result<(), String> {
    let mut seen = BTreeSet::new();
    for e in events.iter().filter(|e| e.name == "widget-lifecycle") {
        if !seen.insert(e.payload.to_string()) {
            return Err(format!("widget-lifecycle {} twice", e.payload));
        }
    }
    match synced.try_iter().find(Result::is_err) {
        Some(e) => Err(format!("the listener's own sync failed: {e:?}")),
        None => Ok(()),
    }
}

fn run_case(app: &App, ns: String, steps: &[Step]) -> Result<(), String> {
    use tauri::Listener;
    let n = Names { ns };
    let mut m = Model::default();
    let logs = log::subscribe();
    let clock = crate::common::island::Clock::install(app);
    // What the re-entrant lifecycle listener's own syncs answered.
    let (synced_tx, synced) = std::sync::mpsc::channel();
    let mut listening = false;
    app.drain_events();
    let mut last_ts = 0;
    for (i, s) in steps.iter().enumerate() {
        let before = match &s.action {
            Action::SetItems { key, group, .. } => group_ok(*group)
                .ok()
                .map(|other| m.items.get(&(other, n.key(*key))).cloned()),
            _ => None,
        };
        let Some(want) = m.apply(&n, &s.action) else {
            continue;
        };
        match s.action {
            Action::Advance(ms) => clock.advance(Duration::from_millis(ms)),
            Action::ListenerReenters => {
                if !std::mem::replace(&mut listening, true) {
                    let handle = app.app.handle().clone();
                    let tx = synced_tx.clone();
                    app.app.listen_any("widget-lifecycle", move |_| {
                        let w = handle
                            .state::<tauri_plugin_widgets::Widget<tauri::test::MockRuntime>>();
                        let _ = tx.send(
                            w.sync_lifecycle(DEFAULT_GROUP, None)
                                .map_err(|e| e.to_string()),
                        );
                    });
                }
                app.ok("sync_widget_lifecycle", json!({"listener": "add"}));
            }
            _ => {}
        }
        if matches!(s.action, Action::Advance(_) | Action::ListenerReenters) {
            let events = app.drain_events();
            lifecycle_once(&events, &synced)
                .map_err(|e| format!("step {i} {:?}: {e}", s.action))?;
            last_ts = check_invariants(app, &n, &m)
                .map_err(|e| format!("after step {i} {:?}: {e}", s.action))?;
            continue;
        }
        let (cmd, mut args) = args_of(&n, &s.action, last_ts);
        if s.extra {
            args["extraField"] = json!({"ignored": true});
        }
        let _ = logs.try_iter().count();
        let got = app.call(cmd, args);
        let lines: Vec<log::Line> = logs.try_iter().collect();
        let events = app.drain_events();
        if let Some(leak) = secret_leak(&n, &got, &events, &lines) {
            return Err(format!("step {i} {cmd}: a secret value leaked into {leak}"));
        }
        lifecycle_once(&events, &synced).map_err(|e| format!("step {i} {cmd}: {e}"))?;
        let got = got.map(|v| project(&n, &s.action, v)).map_err(|_| ());
        if !same(&s.action, &got, &want) {
            return Err(format!("step {i} {cmd}: got {got:?}, model {want:?}"));
        }
        let warned = expected_warnings(&n, &s.action);
        for a in 0..3 {
            let id = n.act(Some(a));
            let got = log::activity_limit_slots(lines.iter().cloned(), &id);
            let want = warned.get(&id).cloned().unwrap_or_default();
            if got != want {
                return Err(format!(
                    "step {i} {cmd}: activity {id} warned {got:?}, model {want:?}"
                ));
            }
        }
        if let Ok(resp) = &got {
            let changed = matches!(&s.action, Action::SetItems { value, .. }
                if before.as_ref().is_some_and(|b| b.as_deref() != Some(format!("v{value}").as_str())));
            if let Some((name, want)) = expected_event(&n, &s.action, resp, changed) {
                if !events
                    .iter()
                    .any(|e| e.name == name && event_view(name, &e.payload) == want)
                {
                    return Err(format!("step {i} {cmd}: no {name} {want} in {events:?}"));
                }
            }
            if matches!(s.action, Action::SetItems { .. }) && !changed {
                if let Some(e) = events.iter().find(|e| e.name == "widget-update") {
                    return Err(format!("step {i} {cmd}: unchanged value emitted {e:?}"));
                }
            }
            // The file holds the ring (30 steps never fill it); tracing off writes nothing.
            if matches!(s.action, Action::FlushTrace) && trace_on() {
                let file = flushed_trace(app);
                if file.as_ref() != Some(&m.trace) {
                    return Err(format!(
                        "step {i} {cmd}: flushed {file:?}, model {:?}",
                        m.trace
                    ));
                }
            }
        }
        last_ts =
            check_invariants(app, &n, &m).map_err(|e| format!("after step {i} {cmd}: {e}"))?;
    }
    Ok(())
}

/// Given a running activity ended with a 40 ms delay,
/// When the clock moves 20 ms, then 20 ms more,
/// Then it left `list_activities` at once, stays on the island with a pending dismissal
/// until 40 ms, then both are gone with its store keys (the model's `Advance` path).
#[test]
fn a_delayed_end_follows_the_model() {
    let content = Content {
        act: Some(0),
        title: Some(0),
        template: None,
        progress: None,
        actions: 0,
        visibility: None,
        category: None,
        big_body: false,
        timestamp: None,
        name: 0,
        slots: Slots {
            compact: 0,
            minimal: 0,
            center: 0,
            small: Small::None,
            buttons: (BtnSlot::Small, 0),
            lock: None,
        },
    };
    let step = |action| Step {
        action,
        extra: false,
    };
    let steps = [
        step(Action::Start(content)),
        step(Action::End {
            act: Some(0),
            final_content: None,
            policy: None,
            dismiss_after_ms: Some(40),
        }),
        step(Action::Advance(20)),
        step(Action::Advance(20)),
    ];
    let app = App::clean();
    assert_eq!(run_case(&app, "d".into(), &steps), Ok(()));
}

#[test]
fn plugin_follows_the_model_over_ipc() {
    let cases = std::env::var("PROPTEST_CASES")
        .ok()
        .and_then(|c| c.parse().ok())
        .unwrap_or(16);
    let mut runner = TestRunner::new(Config {
        cases,
        failure_persistence: None,
        ..Config::default()
    });
    let case = Cell::new(0u32);
    let result = runner.run(&steps(), |steps| {
        case.set(case.get() + 1);
        // Each case (and shrink run) on a fresh app over an empty store.
        let app = App::clean_with_permissions(&[
            "widgets:default",
            "widgets:allow-set-widget-config-from-path",
        ]);
        write_cfg_files(CFG_DIR.get_or_init(|| app.data_dir().join("cfg")));
        let result = run_case(&app, format!("c{}", case.get()), &steps);
        // Ending the activities lets the island's hover poller thread finish.
        let running: Vec<String> =
            serde_json::from_value(get(&app, "list_activities", json!({}))).unwrap();
        for id in running {
            get(&app, "end_activity", json!({"id": id}));
        }
        // As at app exit: the macOS action poller stops. Left running it would flush this
        // app's trace into the next case's (same) data dir.
        #[cfg(target_os = "macos")]
        app.app
            .state::<tauri_plugin_widgets::Widget<tauri::test::MockRuntime>>()
            .inner()
            .on_exit();
        result.map_err(proptest::test_runner::TestCaseError::fail)
    });
    match result {
        Ok(()) => {}
        Err(TestError::Fail(why, steps)) => {
            panic!("{why}\nminimal scenario:\n{steps:#?}")
        }
        Err(e) => panic!("{e}"),
    }
}

// ---- local state under concurrent writers (ADR 0011 I1, S5) -------------------------------

/// `invoke` on `window` from any thread (the [`App`] itself stays on the test thread).
fn ipc(window: &tauri::WebviewWindow<tauri::test::MockRuntime>, cmd: &str, args: Value) -> Value {
    use tauri::ipc::{CallbackFn, InvokeBody};
    use tauri::webview::InvokeRequest;
    tauri::test::get_ipc_response(
        window,
        InvokeRequest {
            cmd: format!("plugin:widgets|{cmd}"),
            callback: CallbackFn(0),
            error: CallbackFn(1),
            url: if cfg!(windows) {
                "http://tauri.localhost"
            } else {
                "tauri://localhost"
            }
            .parse()
            .unwrap(),
            body: InvokeBody::Json(args),
            headers: Default::default(),
            invoke_key: tauri::test::INVOKE_KEY.to_string(),
        },
    )
    .map(|b| b.deserialize::<Value>().unwrap())
    .unwrap_or_else(|e| panic!("{cmd}: {e}"))
}

/// Given one placement counter `n` (and on macOS / Windows the widget extension writing the
/// same store under its own lock),
/// When 4 app threads each send 100 `setWidgetState("cnt", {n: "$inc"})` while the
/// extension applies 100 `$inc` of its own, all starting together,
/// Then every increment is kept: `n` is exactly 400 plus the extension's 100.
#[test]
fn concurrent_state_increments_are_all_kept() {
    let app = App::clean();
    #[cfg(any(target_os = "macos", target_os = "windows"))]
    let ext = {
        let ext = crate::model_store::Ext::new();
        ext.reset();
        ext
    };
    let ext_incs: i64 = if cfg!(any(target_os = "macos", target_os = "windows")) {
        100
    } else {
        0
    };
    let start = std::sync::Barrier::new(4 + usize::from(ext_incs > 0));
    std::thread::scope(|s| {
        for _ in 0..4 {
            let (start, window) = (&start, app.window.clone());
            s.spawn(move || {
                start.wait();
                for _ in 0..100 {
                    ipc(
                        &window,
                        "set_widget_state",
                        json!({"widgetId": "cnt", "patch": {"n": "$inc"}, "skipReload": true}),
                    );
                }
            });
        }
        #[cfg(any(target_os = "macos", target_os = "windows"))]
        {
            let (start, ext) = (&start, &ext);
            s.spawn(move || {
                start.wait();
                for _ in 0..100 {
                    ext.inc("state:cnt");
                }
            });
        }
    });
    #[cfg(target_os = "macos")]
    app.widget().flush_store();
    let state = app.ok("get_widget_state", json!({"widgetId": "cnt"}));
    assert_eq!(state["n"], json!(400 + ext_incs), "{state}");
}

// ---- queued envelopes and their streams (ADR 0011 I5, S12) --------------------------------

/// A `streams` entry: one of the two streams, or an unknown name.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
enum Strm {
    Action,
    State,
    Bad,
}

/// A page of the app: its `main` webview or a second one, `aux`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
enum Page {
    Main,
    Aux,
}

impl Page {
    fn label(self) -> &'static str {
        match self {
            Page::Main => "main",
            Page::Aux => "aux",
        }
    }
}

#[derive(Clone, Debug)]
enum QAction {
    /// The native side queues a tap (`state: false`) or a `set` tap's `$state` envelope.
    Queue { state: bool },
    /// The queue holds something that is not a list of envelopes.
    Garbage,
    /// `poll_pending_actions({group, streams})` from `page`; `None` leaves `streams` out
    /// (`["action"]`).
    Poll {
        page: Page,
        group: Grp,
        streams: Option<Vec<Strm>>,
    },
    /// The page reloads (`on_page_load` `Started`): its listeners are gone (ADR 0012 core 8).
    ReloadPage(Page),
}

fn q_action() -> impl Strategy<Value = QAction> {
    let strm = prop_oneof![4 => Just(Strm::Action), 4 => Just(Strm::State), 1 => Just(Strm::Bad)];
    let page = prop_oneof![3 => Just(Page::Main), 1 => Just(Page::Aux)];
    prop_oneof![
        5 => any::<bool>().prop_map(|state| QAction::Queue { state }),
        1 => Just(QAction::Garbage),
        5 => (page.clone(), grp(), prop::option::of(prop::collection::vec(strm, 0..3)))
            .prop_map(|(page, group, streams)| QAction::Poll { page, group, streams }),
        1 => page.prop_map(QAction::ReloadPage),
    ]
}

/// One queued envelope as the model keeps it: its stream and sequence number.
#[derive(Clone, Debug)]
struct QEnv {
    state: bool,
    seq: u64,
}

impl QEnv {
    fn json(&self) -> Value {
        if self.state {
            json!({
                "action": "$state",
                "payload": json!({"widgetId": "qw", "instance": null, "state": {"q": self.seq}}).to_string(),
                "ts": self.seq, "widgetId": "qw", "group": DEFAULT_GROUP,
            })
        } else {
            json!({
                "action": "tap", "payload": format!("t{}", self.seq),
                "ts": self.seq, "widgetId": "qw", "group": DEFAULT_GROUP,
            })
        }
    }
}

#[derive(Default)]
struct QModel {
    queue: Vec<QEnv>,
    /// The streams each page opened since it (re)loaded; the gate is their union.
    open: BTreeMap<Page, BTreeSet<Strm>>,
    seq: u64,
}

/// What one poll must show: the response (tap payloads) and the events it emits, as
/// `(event, tap payload | state q)`.
type Delivery = (Vec<String>, Vec<(&'static str, Value)>);

impl QModel {
    fn poll(
        &mut self,
        page: Page,
        group: Grp,
        streams: &Option<Vec<Strm>>,
    ) -> Result<Delivery, ()> {
        let asked = streams.clone().unwrap_or_else(|| vec![Strm::Action]);
        if asked.contains(&Strm::Bad) {
            return Err(());
        }
        // Opened even when the group is then refused: JavaScript listens.
        self.open
            .entry(page)
            .or_default()
            .extend(asked.iter().copied());
        let other = group_ok(group)?;
        if other {
            return Ok((vec![], vec![]));
        }
        let open = |e: &QEnv| {
            let s = if e.state { &Strm::State } else { &Strm::Action };
            self.open.values().any(|o| o.contains(s))
        };
        let (taken, kept): (Vec<QEnv>, Vec<QEnv>) = self.queue.drain(..).partition(|e| open(e));
        self.queue = kept;
        let wants_taps = asked.contains(&Strm::Action);
        let mut resp = vec![];
        let mut events = vec![];
        for e in taken {
            match (e.state, wants_taps) {
                (true, _) => events.push(("widget-state-changed", json!(e.seq))),
                (false, true) => resp.push(format!("t{}", e.seq)),
                (false, false) => events.push(("widget-action", json!(format!("t{}", e.seq)))),
            }
        }
        Ok((resp, events))
    }
}

/// `(event, tap payload | state q)` of the envelope events a step emitted.
fn delivered(events: &[Event]) -> Vec<(&'static str, Value)> {
    events
        .iter()
        .filter_map(|e| match e.name {
            "widget-state-changed" => Some((e.name, e.payload["state"]["q"].clone())),
            "widget-action" => Some((e.name, e.payload["payload"].clone())),
            _ => None,
        })
        .collect()
}

/// Runs `steps` on a fresh app. The gate runs on a test clock that never moves, so its
/// 10 s fallback never opens a stream here (`story_quick_actions` moves it).
fn run_queue_case(steps: &[QAction]) -> Result<(), String> {
    let app = App::clean();
    let aux = tauri::WebviewWindowBuilder::new(&app.app, "aux", Default::default())
        .build()
        .unwrap();
    // The UserDefaults suites outlive the sandbox: no other test's taps. Only while this
    // app holds the one-app lock (another test's app would lose its store).
    #[cfg(target_os = "macos")]
    crate::model_store::Ext::new().reset();
    // The tap poll is a job on the app's test clock, which nobody moves here: it cannot
    // drain open streams on its own.
    let mut m = QModel::default();
    for (i, a) in steps.iter().enumerate() {
        app.drain_events();
        match a {
            QAction::Queue { state } => {
                m.seq += 1;
                m.queue.push(QEnv {
                    state: *state,
                    seq: m.seq,
                });
                let raw = Value::Array(m.queue.iter().map(QEnv::json).collect()).to_string();
                app.ok("set_items", json!({"key": "pending_actions", "value": raw}));
            }
            QAction::Garbage => {
                m.queue.clear();
                app.ok(
                    "set_items",
                    json!({"key": "pending_actions", "value": "[{\"act"}),
                );
            }
            QAction::ReloadPage(page) => {
                m.open.remove(page);
                // What the plugin's `on_page_load(Started)` hook calls (MockRuntime loads no page).
                app.widget()
                    .page_load_started(page.label(), "tauri://localhost/");
                let events = delivered(&app.drain_events());
                if !events.is_empty() {
                    return Err(format!("step {i} {a:?}: delivered {events:?}"));
                }
            }
            QAction::Poll {
                page,
                group,
                streams,
            } => {
                let mut args = json!({});
                group_arg(&mut args, *group);
                if let Some(s) = streams {
                    args["streams"] = json!(s
                        .iter()
                        .map(|s| match s {
                            Strm::Action => "action",
                            Strm::State => "state",
                            Strm::Bad => "taps",
                        })
                        .collect::<Vec<_>>());
                }
                let window = match page {
                    Page::Main => &app.window,
                    Page::Aux => &aux,
                };
                let got = App::call_in(window, "poll_pending_actions", args);
                let events = delivered(&app.drain_events());
                let want = m.poll(*page, *group, streams);
                let got = got
                    .map(|v| {
                        let resp: Vec<String> = v
                            .as_array()
                            .unwrap()
                            .iter()
                            .map(|e| e["payload"].as_str().unwrap_or_default().to_string())
                            .collect();
                        (resp, events)
                    })
                    .map_err(|_| ());
                if got != want {
                    return Err(format!("step {i} {a:?}: got {got:?}, model {want:?}"));
                }
            }
        }
    }
    Ok(())
}

/// Model of the per-page, per-stream gate over IPC: random queueing (taps, `$state`
/// envelopes, garbage), polls from two pages with any `streams` (left out, unknown names,
/// refused groups) and page reloads. A queued envelope is delivered only while some page
/// has its stream open (a reload closes that page's), exactly once, on its own event; taps
/// come back to the poll that asked for `action`, else as `widget-action`.
#[test]
fn queued_envelopes_follow_their_streams() {
    let cases = std::env::var("PROPTEST_CASES")
        .ok()
        .and_then(|c| c.parse().ok())
        .unwrap_or(24);
    let mut runner = TestRunner::new(Config {
        cases,
        failure_persistence: None,
        ..Config::default()
    });
    let result = runner.run(&prop::collection::vec(q_action(), 1..16), |steps| {
        run_queue_case(&steps).map_err(proptest::test_runner::TestCaseError::fail)
    });
    match result {
        Ok(()) => {}
        Err(TestError::Fail(why, steps)) => panic!("{why}\nminimal scenario:\n{steps:#?}"),
        Err(e) => panic!("{e}"),
    }
}

/// Given a `set` tap queued while the app did not listen to state yet,
/// When `onWidgetAction` polls (action stream only), then `onWidgetStateChange` polls,
/// Then the first poll leaves the `$state` envelope queued and emits nothing for it; the
/// second emits it once as `widget-state-changed`; a third poll finds nothing.
#[test]
fn state_tap_waits_for_its_listener() {
    let steps = [
        QAction::Queue { state: true },
        QAction::Queue { state: false },
        QAction::Poll {
            page: Page::Main,
            group: Grp::Default,
            streams: None,
        },
        QAction::Poll {
            page: Page::Main,
            group: Grp::Default,
            streams: Some(vec![Strm::State]),
        },
        QAction::Poll {
            page: Page::Main,
            group: Grp::Default,
            streams: Some(vec![Strm::State, Strm::Action]),
        },
    ];
    assert_eq!(run_queue_case(&steps), Ok(()));
}

// ---- source fetches and window creation (ADR 0012 core 3, core 5) -------------------------

/// One step of the fetch model: the placement `f#w1` is shown in a window from the start
/// and fetches `{"n": <its generation>}` from a loopback API.
#[derive(Clone, Copy, Debug)]
enum FAction {
    /// The refresh action (`refresh_widget_source`); a started fetch's answer is held by
    /// the API when `hold` and no answer is held yet.
    Refresh { hold: bool },
    /// The held answer arrives: after a newer fetch's (out of order), or as the newest.
    FetchCompletes,
    /// The clock moves on by the refresh throttle (60 s).
    Advance,
    /// `create_widget_window` for placement `f#w2` under a label the plugin refuses.
    CreateBadWindow,
}

fn f_action() -> impl Strategy<Value = FAction> {
    prop_oneof![
        4 => any::<bool>().prop_map(|hold| FAction::Refresh { hold }),
        2 => Just(FAction::FetchCompletes),
        3 => Just(FAction::Advance),
        1 => Just(FAction::CreateBadWindow),
    ]
}

/// The fetch rules: a refresh starts a fetch 60 s after the last one; only the newest
/// fetch's answer is stored (an older one that arrives later is dropped, ADR 0012 core 3),
/// and its arrival schedules the placement's next `Fetch` job; a window that fails to
/// build fetches nothing and leaves no job (core 5).
#[derive(Default)]
struct FModel {
    now: u64,
    last_attempt: u64,
    /// Generation of the newest fetch started.
    gen: u64,
    held: Option<u64>,
    /// Generation whose answer is stored as `fetched:f#w1`.
    stored: Option<u64>,
    /// A `Fetch` job of `f#w1` is pending.
    job: bool,
}

const F_THROTTLE: Duration = Duration::from_secs(60);

#[cfg(feature = "image-prefetch")]
fn run_fetch_case(steps: &[FAction]) -> Result<(), String> {
    use crate::common::island::Clock;
    use crate::common::source::SourceServer;
    use tauri_plugin_widgets::test_support::{pending, JobKey};

    let app = App::clean();
    let clock = Clock::install(&app);
    let logs = log::subscribe();
    let api = SourceServer::start();
    // Guard against a hung fetch only; never a wait for a result.
    let stuck = Duration::from_secs(10);
    let source = json!({
        "source": {"url": api.url("/f"), "refreshMinutes": 15},
        "small": {"type": "text", "content": "{{data.n}}"}
    });
    app.ok(
        "set_widget_config",
        json!({"config": source, "widgetId": "f"}),
    );
    let mut m = FModel::default();
    // Starts fetch `gen` (answer `{"n": gen}`), held when asked and none is.
    let start = |m: &mut FModel, hold: bool| {
        m.gen += 1;
        m.last_attempt = m.now;
        api.answer(200, &json!({"n": m.gen}).to_string());
        if hold && m.held.is_none() {
            api.hold_next();
            m.held = Some(m.gen);
        }
    };
    // The newest fetch `g` arrived: stored, pushed, next job scheduled.
    let arrived = |m: &mut FModel, g: u64| -> Result<(), String> {
        m.stored = Some(g);
        m.job = true;
        app.wait_event("widget-data-push", stuck, |p| {
            p["widgetId"] == "f" && p["fetched"]["n"] == g
        })
        .map(|_| ())
        .ok_or(format!("no push of fetch {g}"))
    };
    start(&mut m, false);
    app.ok(
        "create_widget_window",
        json!({"config": {"label": "fwin", "width": 160, "height": 160, "widgetId": "f", "instance": "w1"}}),
    );
    api.next();
    arrived(&mut m, 1)?;
    for (i, a) in steps.iter().enumerate() {
        match a {
            FAction::Refresh { hold } => {
                let due = m.now - m.last_attempt >= F_THROTTLE.as_millis() as u64;
                let held_before = m.held;
                if due {
                    start(&mut m, *hold);
                }
                let got = app.call(
                    "refresh_widget_source",
                    json!({"widgetId": "f", "instance": "w1"}),
                );
                let want = if due { "started" } else { "throttled" };
                if got != Ok(json!(want)) {
                    return Err(format!("step {i} {a:?}: got {got:?}, model {want}"));
                }
                if due {
                    api.next();
                    if m.held == held_before {
                        let g = m.gen;
                        arrived(&mut m, g)?;
                    }
                }
            }
            FAction::FetchCompletes => {
                let Some(h) = m.held.take() else { continue };
                api.release();
                if h == m.gen {
                    arrived(&mut m, h)?;
                } else {
                    // Dropped: no push, only the log line of the stale answer.
                    loop {
                        let l = logs
                            .recv_timeout(stuck)
                            .map_err(|_| format!("step {i}: fetch {h} never ended"))?;
                        if l.message.contains("stale fetch of f#w1") {
                            break;
                        }
                    }
                }
            }
            FAction::Advance => {
                m.now += F_THROTTLE.as_millis() as u64;
                clock.advance(F_THROTTLE);
            }
            FAction::CreateBadWindow => {
                let got = app.call(
                    "create_widget_window",
                    json!({"config": {"label": "bad label!", "width": 160, "height": 160, "widgetId": "f", "instance": "w2"}}),
                );
                if got.is_ok() {
                    return Err(format!("step {i} {a:?}: got {got:?}"));
                }
            }
        }
        let stored = app.ok("get_items", json!({"key": "fetched:f#w1"}));
        let want = m
            .stored
            .map_or(Value::Null, |g| json!(json!({"n": g}).to_string()));
        if stored != want {
            return Err(format!(
                "after step {i} {a:?}: stored {stored}, model {want}"
            ));
        }
        let jobs: Vec<Option<String>> = pending(app.app.handle())
            .into_iter()
            .filter_map(|(k, _)| match k {
                JobKey::Fetch(_, w, inst) if w == "f" => Some(inst),
                _ => None,
            })
            .collect();
        let want_jobs: Vec<Option<String>> =
            m.job.then(|| Some("w1".to_string())).into_iter().collect();
        if jobs != want_jobs {
            return Err(format!(
                "after step {i} {a:?}: Fetch jobs {jobs:?}, model {want_jobs:?}"
            ));
        }
        // Every request the API got was one the model started (none for a refused window).
        let extra = api.pending();
        if !extra.is_empty() {
            return Err(format!(
                "after step {i} {a:?}: unexpected requests {extra:?}"
            ));
        }
    }
    // A held answer still out: let its fetch end before the app goes.
    api.release();
    Ok(())
}

/// Model of the host fetch over IPC: random refreshes (some answers held), late answers,
/// clock moves and windows that fail to build. The stored `fetched:` is always the newest
/// fetch's answer, a refresh within 60 s is `throttled`, one `Fetch` job is pending once the
/// newest answer arrived, and a refused window sends nothing and schedules nothing.
#[cfg(feature = "image-prefetch")]
#[test]
fn fetches_follow_the_model() {
    let cases = std::env::var("PROPTEST_CASES")
        .ok()
        .and_then(|c| c.parse().ok())
        .unwrap_or(16);
    let mut runner = TestRunner::new(Config {
        cases,
        failure_persistence: None,
        ..Config::default()
    });
    // At most 11 steps: the clock never reaches the 15 min refetch.
    let result = runner.run(&prop::collection::vec(f_action(), 1..12), |steps| {
        run_fetch_case(&steps).map_err(proptest::test_runner::TestCaseError::fail)
    });
    match result {
        Ok(()) => {}
        Err(TestError::Fail(why, steps)) => panic!("{why}\nminimal scenario:\n{steps:#?}"),
        Err(e) => panic!("{e}"),
    }
}

// ---- store rules behind the commands (pure; once in src/store.rs tests) -------------------

/// Given a placement with its own config and the widget's config,
/// When a renderer looks the placement up, a blank instance, or no instance,
/// Then the placement's own key comes first (`config:w#i` beats `config:w`), and a blank
/// instance is no instance at all.
#[test]
fn placement_keys_most_specific_first() {
    use tauri_plugin_widgets::store::{config_key, lookup_keys, scoped_id, CONFIG_KEY_PREFIX};
    assert_eq!(
        lookup_keys(CONFIG_KEY_PREFIX, "w", Some("i")),
        ["config:w#i", "config:w"]
    );
    assert_eq!(lookup_keys(CONFIG_KEY_PREFIX, "w", Some("")), ["config:w"]);
    assert_eq!(lookup_keys(CONFIG_KEY_PREFIX, "w", None), ["config:w"]);
    assert_eq!(scoped_id("w", Some("")), "w");
    assert_eq!(scoped_id("w", Some("i")), "w#i");
    assert_eq!(config_key("w"), "config:w");
}

fn receipt(id: &str, inst: &str, ts: u64) -> tauri_plugin_widgets::WidgetRenderReceipt {
    serde_json::from_value(json!({
        "widgetId": id, "group": DEFAULT_GROUP, "instance": inst, "nonce": 0,
        "size": "small", "source": "prefs", "ts": ts,
    }))
    .unwrap()
}

fn aw(id: &str, inst: Option<&str>, size: Option<&str>, seen: Option<u64>) -> Value {
    let mut v = json!({"widgetId": id});
    if let Some(i) = inst {
        v["instance"] = json!(i);
    }
    if let Some(s) = size {
        v["size"] = json!(s);
    }
    if let Some(t) = seen {
        v["lastSeenMs"] = json!(t);
    }
    v
}

/// Given render receipts of several placements, some repeated, one exactly two days old
/// and one older,
/// When the active placements are derived at `now`,
/// Then each placement appears once with its latest render, the two-day boundary still
/// counts and older ones are gone, sorted by widget then instance; live windows come
/// first and receipts only fill their gaps or add missing placements.
#[test]
fn active_placements_from_receipts_and_windows() {
    use tauri_plugin_widgets::store::{
        active_from_receipts, merge_active, ACTIVE_RECEIPT_MAX_AGE_MS,
    };
    let day = 24 * 60 * 60 * 1000;
    let now = 10 * day;
    assert_eq!(ACTIVE_RECEIPT_MAX_AGE_MS, 2 * day);
    let rs = [
        receipt("w", "2", now - 100),
        receipt("w", "1", now - 500),
        receipt("w", "1", now - 200),
        receipt("w", "1", now - 300),
        receipt("edge", "", now - 2 * day),
        receipt("old", "", now - 2 * day - 1),
        receipt("a", "", now),
    ];
    let got = json!(active_from_receipts(&rs, now, ACTIVE_RECEIPT_MAX_AGE_MS));
    assert_eq!(
        got,
        json!([
            aw("a", None, Some("small"), Some(now)),
            aw("edge", None, Some("small"), Some(now - 2 * day)),
            aw("w", Some("1"), Some("small"), Some(now - 200)),
            aw("w", Some("2"), Some("small"), Some(now - 100)),
        ])
    );

    let p = |v: Value| serde_json::from_value(v).unwrap();
    let merged = merge_active(
        vec![
            p(aw("w", Some("win"), None, None)),
            p(aw("b", None, Some("large"), None)),
        ],
        vec![
            p(aw("w", Some("win"), Some("small"), Some(5))),
            p(aw("a", None, None, Some(1))),
            p(aw("b", None, Some("small"), Some(2))),
        ],
    );
    assert_eq!(
        json!(merged),
        json!([
            aw("a", None, None, Some(1)),
            aw("b", None, Some("large"), Some(2)),
            aw("w", Some("win"), Some("small"), Some(5)),
        ])
    );
}

/// Given the listener gate of a just started app (fallback 500 ms),
/// When time passes and a page opens one stream,
/// Then every stream stays closed until it is opened or the fallback is reached (exactly at
/// it), opening one stream leaves the other closed, and the next fallback is the app's;
/// When the page reloads,
/// Then its streams close again until it opens them or its own fallback after the reload;
/// a second page's open stream counts (the union), and a page gone no longer does.
/// A queue that does not parse is an empty list.
#[test]
fn listener_gate_holds_each_stream_until_ready_or_fallback() {
    use tauri_plugin_widgets::store::{parse_pending_actions, ListenerGate, Stream, StreamSet};
    let none = StreamSet::default();
    let action = none.with(Stream::Action);
    let state = none.with(Stream::State);
    let g = ListenerGate::new(1_000, 500);
    assert_eq!((g.open_streams(1_000), g.open_streams(1_499)), (none, none));
    assert_eq!(g.open_streams(1_500), StreamSet::ALL, "at the fallback");
    assert_eq!(g.next_fallback_ms(1_200), Some(1_500));
    assert_eq!(g.next_fallback_ms(1_500), None);

    g.open_stream("main", Stream::State);
    assert_eq!(g.open_streams(1_000), state, "the other stream waits");
    assert_eq!(g.next_fallback_ms(1_200), Some(1_500), "taps still wait");
    g.open_stream("main", Stream::Action);
    assert_eq!(g.open_streams(1_000), StreamSet::ALL);
    assert_eq!(g.next_fallback_ms(1_000), None);

    g.page_started("main", 2_000);
    assert_eq!(g.open_streams(2_000), none, "a reload closes the page");
    assert_eq!(g.next_fallback_ms(2_000), Some(2_500));
    g.page_started("aux", 2_000);
    g.open_stream("aux", Stream::Action);
    assert_eq!(g.open_streams(2_100), action, "the union over pages");
    g.page_gone("aux");
    assert_eq!(g.open_streams(2_100), none);
    assert_eq!(
        g.open_streams(2_500),
        StreamSet::ALL,
        "the reloaded page's fallback"
    );

    for raw in [None, Some(""), Some("junk"), Some("[{\"act"), Some("{}")] {
        assert!(parse_pending_actions(raw).is_empty(), "{raw:?}");
    }
}

/// Given the listener gate of an app whose only page loaded and went away,
/// Then nothing is open, however long ago the app started: the app's start stands in only
/// before a page is seen, and no fallback is ahead;
/// Given a settings page that never polls and a main page that polled taps,
/// When the main page reloads and the settings page is past its fallback,
/// Then nothing is open: the settings page's fallback covers only itself, and the main page
/// is still attaching its listeners; at the main page's own fallback everything opens.
#[test]
fn listener_gate_fallback_covers_only_its_page() {
    use tauri_plugin_widgets::store::{ListenerGate, Stream, StreamSet};
    let none = StreamSet::default();
    let action = none.with(Stream::Action);
    let g = ListenerGate::new(1_000, 500);
    g.page_started("main", 1_100);
    g.page_gone("main");
    assert_eq!(g.open_streams(9_000), none, "no page left");
    assert_eq!(g.next_fallback_ms(9_000), None);

    g.page_started("settings", 10_000);
    g.page_started("main", 10_000);
    g.open_stream("main", Stream::Action);
    assert_eq!(g.open_streams(10_100), action, "the main page polled taps");
    g.page_started("main", 10_400);
    assert_eq!(
        g.open_streams(10_600),
        none,
        "the idle settings page opens nothing for the reloaded main page"
    );
    assert_eq!(g.next_fallback_ms(10_600), Some(10_900));
    assert_eq!(
        g.open_streams(10_900),
        StreamSet::ALL,
        "the main page's fallback"
    );
}

// ---- controls and quick actions (ADR 0010) -------------------------------------------------

/// Controls are supported on this desktop (macOS 26+ Control Center); Windows / Linux
/// answer `Unsupported`.
const CONTROLS: bool = cfg!(target_os = "macos");

/// A control id: the manifest's toggle, its button, or one it does not declare.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum CId {
    Lights,
    Door,
    Ghost,
}

/// One `set_controls` entry: its id, whether `kind` / `configurable` match the manifest,
/// whether it is valid (else an empty `systemName`), and a title mark.
#[derive(Clone, Copy, Debug)]
struct CEntry {
    id: CId,
    same: bool,
    valid: bool,
    title: u8,
}

#[derive(Clone, Debug)]
enum CAction {
    SetControls {
        entries: Vec<CEntry>,
        group: Grp,
    },
    GetControls {
        group: Grp,
    },
    ReloadControls {
        ids: Option<Vec<CId>>,
    },
    /// `n` items `q0..`; `valid: false` blanks the last title.
    SetQuickActions {
        n: usize,
        valid: bool,
    },
    GetQuickActions,
    /// A tap on a control (toggle: its new value), applied as the native side does it.
    Tap {
        id: CId,
        value: bool,
    },
}

fn cid() -> impl Strategy<Value = CId> {
    prop_oneof![4 => Just(CId::Lights), 4 => Just(CId::Door), 1 => Just(CId::Ghost)]
}

fn c_action() -> impl Strategy<Value = CAction> {
    let entry = (
        cid(),
        prop::bool::weighted(0.85),
        prop::bool::weighted(0.85),
        0u8..4,
    )
        .prop_map(|(id, same, valid, title)| CEntry {
            id,
            same,
            valid,
            title,
        });
    prop_oneof![
        4 => (prop::collection::vec(entry, 0..3), grp())
            .prop_map(|(entries, group)| CAction::SetControls { entries, group }),
        2 => grp().prop_map(|group| CAction::GetControls { group }),
        1 => prop::option::of(prop::collection::vec(cid(), 0..3))
            .prop_map(|ids| CAction::ReloadControls { ids }),
        2 => (prop_oneof![4 => 0usize..4, 1 => 10usize..17], prop::bool::weighted(0.85))
            .prop_map(|(n, valid)| CAction::SetQuickActions { n, valid }),
        1 => Just(CAction::GetQuickActions),
        3 => (prop_oneof![Just(CId::Lights), Just(CId::Door)], any::<bool>())
            .prop_map(|(id, value)| CAction::Tap { id, value }),
    ]
}

fn cid_str(id: CId) -> &'static str {
    match id {
        CId::Lights => "lights",
        CId::Door => "door",
        CId::Ghost => "ghost",
    }
}

/// `plugins.widgets` of the case: a bound toggle and a button with an action, `set` and
/// a payload.
fn controls_plugin_config() -> Value {
    json!({"controls": {"controls": [
        {"id": "lights", "kind": "toggle", "displayName": "Lights", "title": "Lights",
         "systemName": "lightbulb", "bind": {"isOn": "state.on"}},
        {"id": "door", "kind": "button", "displayName": "Door", "title": "Door",
         "systemName": "door", "action": "open", "payload": {"d": 1}, "set": {"opened": true}},
    ]}})
}

fn entry_json(e: &CEntry) -> Value {
    let title = format!("{}{}", cid_str(e.id), e.title);
    let symbol = if e.valid { "s" } else { "" };
    match (e.id, e.same) {
        (CId::Lights, true) => json!({"id": "lights", "kind": "toggle", "title": title,
            "systemName": symbol, "bind": {"isOn": "state.on"}}),
        (CId::Lights, false) => json!({"id": "lights", "kind": "button", "title": title,
            "systemName": symbol}),
        (CId::Door, true) => json!({"id": "door", "kind": "button", "title": title,
            "systemName": symbol, "action": "open", "payload": {"d": 1}, "set": {"opened": true}}),
        (CId::Door, false) => json!({"id": "door", "kind": "button", "title": title,
            "systemName": symbol, "configurable": true, "stateOf": "w"}),
        (CId::Ghost, _) => json!({"id": "ghost", "kind": "button", "title": title,
            "systemName": symbol}),
    }
}

fn quick_json(n: usize, valid: bool) -> Value {
    Value::Array(
        (0..n)
            .map(|i| {
                let title = if !valid && i + 1 == n { " " } else { "Q" };
                json!({"id": format!("q{i}"), "title": title})
            })
            .collect(),
    )
}

/// Error kind, or a comparable view of the answer.
type CResult = Result<Value, &'static str>;

#[derive(Default)]
struct CModel {
    /// Stored titles per (another group's store?, control id).
    titles: BTreeMap<(bool, &'static str), String>,
    quick: Vec<String>,
    /// State of `control.lights` / `control.door`.
    state: BTreeMap<&'static str, Map<String, Value>>,
}

impl CModel {
    fn step(&mut self, a: &CAction) -> CResult {
        match a {
            CAction::SetControls { entries, group } => {
                let other = group_ok(*group).map_err(|()| "Error")?;
                let mut seen = BTreeSet::new();
                if entries
                    .iter()
                    .any(|e| !e.valid || !seen.insert(cid_str(e.id)))
                {
                    return Err("Invalid");
                }
                for e in entries {
                    match (e.id, e.same) {
                        (CId::Ghost, _) => return Err("UnknownControl"),
                        (_, false) => return Err("ControlShapeChanged"),
                        _ => {}
                    }
                }
                if !CONTROLS {
                    return Err("Unsupported");
                }
                for e in entries {
                    self.titles.insert(
                        (other, cid_str(e.id)),
                        format!("{}{}", cid_str(e.id), e.title),
                    );
                }
                Ok(json!(true))
            }
            CAction::GetControls { group } => {
                let other = group_ok(*group).map_err(|()| "Error")?;
                if !CONTROLS {
                    return Err("Unsupported");
                }
                Ok(json!([
                    ["lights", "Lights", self.title(other, "lights", "Lights")],
                    ["door", "Door", self.title(other, "door", "Door")]
                ]))
            }
            CAction::ReloadControls { ids } => {
                if ids.iter().flatten().any(|i| *i == CId::Ghost) {
                    return Err("UnknownControl");
                }
                if !CONTROLS {
                    return Err("Unsupported");
                }
                Ok(json!(true))
            }
            CAction::SetQuickActions { n, valid } => {
                if *n > 15 || (*n > 0 && !valid) {
                    return Err("Invalid");
                }
                self.quick = (0..*n).map(|i| format!("q{i}")).collect();
                Ok(json!(true))
            }
            CAction::GetQuickActions => Ok(json!(self.quick)),
            CAction::Tap { id, value } => {
                let (widget, patch) = match id {
                    CId::Lights => ("control.lights", json!({"on": value})),
                    _ => ("control.door", json!({"opened": true})),
                };
                let s = self.state.entry(widget).or_default();
                s.extend(patch.as_object().unwrap().clone());
                let action = (*id == CId::Door).then(|| json!(["open", {"d": 1}]));
                Ok(
                    json!({"stateWidget": widget, "patch": patch, "action": action,
                          "state": Value::Object(s.clone())}),
                )
            }
        }
    }

    fn title(&self, other: bool, id: &'static str, default: &str) -> String {
        self.titles
            .get(&(other, id))
            .cloned()
            .unwrap_or_else(|| default.to_string())
    }

    /// Warning slots a step logs: the jump list on Windows (no control warns on desktop).
    fn warnings(a: &CAction) -> Vec<String> {
        match a {
            CAction::SetQuickActions { n, valid }
                if cfg!(windows) && (11..=15).contains(n) && *valid =>
            {
                vec!["quickActions".into()]
            }
            _ => vec![],
        }
    }
}

fn run_c_step(app: &App, a: &CAction) -> CResult {
    let call = |cmd: &str, args: Value| app.call(cmd, args).map_err(|e| err_kind(&e));
    match a {
        CAction::SetControls { entries, group } => {
            let mut args = json!({"controls": entries.iter().map(entry_json).collect::<Vec<_>>()});
            group_arg(&mut args, *group);
            call("set_controls", args)
        }
        CAction::GetControls { group } => {
            let mut args = json!({});
            group_arg(&mut args, *group);
            call("get_controls", args).map(|v| {
                json!(v
                    .as_array()
                    .unwrap()
                    .iter()
                    .map(|c| json!([c["id"], c["displayName"], c["title"]]))
                    .collect::<Vec<_>>())
            })
        }
        CAction::ReloadControls { ids } => call(
            "reload_controls",
            json!({"ids": ids.as_ref().map(|v| v.iter().map(|i| cid_str(*i)).collect::<Vec<_>>())}),
        ),
        CAction::SetQuickActions { n, valid } => call(
            "set_quick_actions",
            json!({"items": quick_json(*n, *valid)}),
        ),
        CAction::GetQuickActions => call("get_quick_actions", json!({})).map(|v| {
            json!(v
                .as_array()
                .unwrap()
                .iter()
                .map(|q| q["id"].clone())
                .collect::<Vec<_>>())
        }),
        CAction::Tap { id, value } => {
            // The control as the native side sees it: the manifest's (taps never change shape).
            let manifest: tauri_plugin_widgets::models::ControlsManifest =
                serde_json::from_value(controls_plugin_config()["controls"].clone()).unwrap();
            let control = manifest.control(cid_str(*id)).unwrap();
            let toggle = (*id == CId::Lights).then_some(*value);
            let tap = tauri_plugin_widgets::surfaces::control_tap(control, toggle);
            let patch = Value::Object(tap.patch.clone());
            call(
                "set_widget_state",
                json!({"widgetId": tap.state_widget, "patch": patch}),
            )?;
            let state = call("get_widget_state", json!({"widgetId": tap.state_widget}))?;
            Ok(json!({"stateWidget": tap.state_widget, "patch": patch,
                      "action": tap.action.map(|a| json!([a, tap.payload])),
                      "state": state}))
        }
    }
}

fn run_controls_case(steps: &[CAction]) -> Result<(), String> {
    let app = App::clean_with_plugin_config(controls_plugin_config());
    let logs = log::subscribe();
    let mut m = CModel::default();
    for (i, a) in steps.iter().enumerate() {
        let _: Vec<log::Line> = logs.try_iter().collect();
        let got = run_c_step(&app, a);
        let want = m.step(a);
        if got != want {
            return Err(format!("step {i} {a:?}: got {got:?}, model {want:?}"));
        }
        let warned: Vec<String> = logs
            .try_iter()
            .filter(|l| l.level == ::log::Level::Warn)
            .filter_map(|l| {
                let rest = l.message.strip_prefix("surfaces ")?;
                Some(rest.split(" — ").next()?.to_string())
            })
            .collect();
        if warned != CModel::warnings(a) {
            return Err(format!("step {i} {a:?}: warned {warned:?}"));
        }
    }
    Ok(())
}

/// Model of controls and quick actions over IPC (ADR 0010): random `set_controls`
/// (unknown ids, changed shapes, invalid and duplicate entries, any group),
/// `get_controls`, `reload_controls`, `set_quick_actions` (up to 16, blank titles),
/// `get_quick_actions` and control taps. Errors are compared by kind, in the documented
/// order (group, `Invalid`, `UnknownControl` / `ControlShapeChanged`, `Unsupported`);
/// stored titles, quick actions, tap state and limit warnings follow the model.
#[test]
fn controls_follow_the_model_over_ipc() {
    let cases = std::env::var("PROPTEST_CASES")
        .ok()
        .and_then(|c| c.parse().ok())
        .unwrap_or(24);
    let mut runner = TestRunner::new(Config {
        cases,
        failure_persistence: None,
        ..Config::default()
    });
    let result = runner.run(&prop::collection::vec(c_action(), 1..14), |steps| {
        run_controls_case(&steps).map_err(proptest::test_runner::TestCaseError::fail)
    });
    match result {
        Ok(()) => {}
        Err(TestError::Fail(why, steps)) => panic!("{why}\nminimal scenario:\n{steps:#?}"),
        Err(e) => panic!("{e}"),
    }
}
