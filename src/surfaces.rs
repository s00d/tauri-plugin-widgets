//! Controls and quick actions (ADR 0010): the platform-neutral half of the commands. Owns
//! the store keys `controls` / `quick_actions` (the host is their only writer) and checks
//! every request against the build-time manifest (`plugins.widgets.controls`). Platform
//! work goes through `native`: mobile calls the native plugin; on desktop the quick-action
//! list is shown by a [`QuickActionShell`](crate::surfaces::QuickActionShell) (jump list, Dock menu; C4) and macOS controls go
//! through `ControlCenter` (`macos/WidgetReload.swift`).

use std::collections::BTreeMap;
use std::sync::Mutex;

use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};
use tauri::Runtime;

use crate::capabilities::{support_for, Support, WidgetPlatform};
use crate::config::WidgetsPluginConfig;
use crate::error::{Error, Result};
use crate::models::{
    validate_controls, validate_quick_actions, ControlConfig, ControlKind, ControlsManifest,
    QuickAction,
};
use crate::Widget;

/// Store key of the runtime controls: `{ "<id>": ControlConfig }`.
pub const CONTROLS_KEY: &str = "controls";
/// Store key of the dynamic quick actions on desktop (a JSON array).
pub const QUICK_ACTIONS_KEY: &str = "quick_actions";
/// `widgetId` of a quick action's `widget-action`.
pub const SHORTCUT_WIDGET_ID: &str = "shortcut";
/// Command-line flag a jump-list task / `.desktop` action passes: `--tauri-widgets-action=<id>`.
pub const ACTION_ARG: &str = "--tauri-widgets-action";

/// What a desktop surface shows for one quick action.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ShownQuickAction {
    /// Quick-action id.
    pub id: String,
    /// Menu / task title.
    pub title: String,
    /// Tooltip (jump-list description).
    pub subtitle: Option<String>,
    /// Command-line argument a launched task passes: `--tauri-widgets-action=<id>`.
    pub arguments: String,
}

/// Where the desktop shows the quick-action list: the Windows jump list, the macOS Dock
/// menu, or an app's own surface. [`install_quick_action_shell`] puts one in place.
pub trait QuickActionShell: Send {
    /// Show `items` (the whole list, in order), replacing what was shown.
    fn show(&mut self, items: &[ShownQuickAction]) -> Result<()>;
}

/// A shell that shows nothing (mobile: the native plugin owns the list; Linux: static items
/// live in the `.desktop` file).
pub struct NoShell;

impl QuickActionShell for NoShell {
    fn show(&mut self, _: &[ShownQuickAction]) -> Result<()> {
        Ok(())
    }
}

/// The list a desktop surface shows: the manifest's static items whose id no dynamic item
/// reuses, then the dynamic ones (a dynamic item replaces the static one of its id).
pub fn shown_quick_actions(
    static_items: &[QuickAction],
    dynamic: &[QuickAction],
) -> Vec<ShownQuickAction> {
    static_items
        .iter()
        .filter(|s| !dynamic.iter().any(|d| d.id == s.id))
        .chain(dynamic)
        .map(|q| ShownQuickAction {
            id: q.id.clone(),
            title: q.title.clone(),
            subtitle: q.subtitle.clone(),
            arguments: format!("{ACTION_ARG}={}", q.id),
        })
        .collect()
}

/// Build-time half of the surfaces, from `plugins.widgets` (managed by the plugin).
pub struct Surfaces {
    manifest: ControlsManifest,
    tiles: BTreeMap<String, u8>,
    /// The host writes `controls` / `quick_actions` one call at a time; the quick-action
    /// shell lives under the same lock, so showing and storing a list is one step.
    write: Mutex<Box<dyn QuickActionShell>>,
}

impl Surfaces {
    /// From the plugin config (`controls`, `tiles`); empty when unset. Shows nothing until
    /// a shell is installed.
    pub fn new(cfg: Option<&WidgetsPluginConfig>) -> Self {
        Self {
            manifest: cfg.and_then(|c| c.controls.clone()).unwrap_or_default(),
            tiles: cfg.and_then(|c| c.tiles.clone()).unwrap_or_default(),
            write: Mutex::new(Box::new(NoShell)),
        }
    }

    /// The manifest the app was built with.
    pub fn manifest(&self) -> &ControlsManifest {
        &self.manifest
    }

    /// Manifest entry of `id`, else `UnknownControl`.
    fn known(&self, id: &str) -> Result<&ControlConfig> {
        self.manifest.control(id).ok_or_else(|| {
            Error::UnknownControl(format!(
                "control \"{id}\" is not in the controls manifest (src-tauri/tauri-widgets.controls.json); \
                 add it and run `tauri-widgets init` again"
            ))
        })
    }
}

/// `Unsupported` unless the current platform's capability cell for `feature`
/// (`surface.controls`, …) is supported.
pub fn require(feature: &str) -> Result<()> {
    if support_for(feature, WidgetPlatform::current()).support == Support::Unsupported {
        return Err(Error::unsupported(feature));
    }
    Ok(())
}

fn require_if(supported: bool, what: &str) -> Result<()> {
    if supported {
        Ok(())
    } else {
        Err(Error::unsupported(what))
    }
}

fn stored_controls<R: Runtime>(widget: &Widget<R>, group: &str) -> Result<Map<String, Value>> {
    Ok(widget
        .get_items(CONTROLS_KEY, group)?
        .and_then(|raw| serde_json::from_str::<Value>(&raw).ok())
        .and_then(|v| match v {
            Value::Object(m) => Some(m),
            _ => None,
        })
        .unwrap_or_default())
}

/// `set_controls`: validate, check against the manifest, then store the runtime fields per
/// id (ADR 0010 B; order of checks in the C1 notes).
pub(crate) fn set_controls<R: Runtime>(
    widget: &Widget<R>,
    surfaces: &Surfaces,
    group: &str,
    controls: &[ControlConfig],
) -> Result<bool> {
    validate_controls(controls)?;
    for c in controls {
        let built = surfaces.known(&c.id)?;
        if built.kind != c.kind || built.configurable != c.configurable {
            return Err(Error::ControlShapeChanged(format!(
                "control \"{}\" was built as {} (configurable: {}); kind and configurable are fixed \
                 by the manifest, change it there and rebuild",
                c.id,
                kind_name(built.kind),
                built.configurable
            )));
        }
    }
    require("surface.controls")?;
    let all: Vec<ControlConfig> = controls.to_vec();
    crate::capabilities::log_surface_warnings(&all, &[]);
    // Desktop: one read-modify-write under the store lock (ADR 0011 I1). Mobile: the native
    // store has no whole-map lock; this process's writers are kept apart.
    #[cfg(desktop)]
    {
        let mut out = Ok(());
        widget.update_items(group, |map| {
            let next = map
                .get(CONTROLS_KEY)
                .map(|v| v.text())
                .transpose()
                .and_then(|raw| {
                    let json = with_controls(raw.as_deref(), controls)?;
                    Ok((raw.as_deref() != Some(json.as_str())).then_some(json))
                })
                .and_then(|json| {
                    json.map(|j| crate::store::StoredValue::encode(&j))
                        .transpose()
                });
            match next {
                Ok(Some(json)) => vec![(CONTROLS_KEY.into(), Some(json))],
                Ok(None) => Vec::new(),
                Err(e) => {
                    out = Err(e);
                    Vec::new()
                }
            }
        })?;
        out?;
    }
    #[cfg(mobile)]
    {
        let _one = surfaces.write.lock().unwrap_or_else(|e| e.into_inner());
        let json = with_controls(widget.get_items(CONTROLS_KEY, group)?.as_deref(), controls)?;
        widget.set_items(CONTROLS_KEY, &json, group)?;
    }
    let ids: Vec<String> = controls.iter().map(|c| c.id.clone()).collect();
    native::reload_controls(widget, Some(group), Some(&ids))?;
    Ok(true)
}

/// The stored `controls` value after `controls` are set over `raw`: runtime fields per id.
/// A stored value that is not such an object is an error, never replaced by `{}`.
fn with_controls(raw: Option<&str>, controls: &[ControlConfig]) -> Result<String> {
    let mut map = match raw.map(serde_json::from_str::<Value>) {
        None => Map::new(),
        Some(Ok(Value::Object(m))) => m,
        Some(_) => {
            return Err(Error::new(format!(
                "the stored `{CONTROLS_KEY}` is not an object of controls; left as it is"
            )))
        }
    };
    for c in controls {
        map.insert(c.id.clone(), serde_json::to_value(c.runtime())?);
    }
    Ok(Value::Object(map).to_string())
}

fn kind_name(k: ControlKind) -> &'static str {
    match k {
        ControlKind::Button => "button",
        ControlKind::Toggle => "toggle",
    }
}

/// `get_controls`: manifest order; the stored runtime entry, else the manifest default;
/// `displayName` / `description` always from the manifest.
pub(crate) fn get_controls<R: Runtime>(
    widget: &Widget<R>,
    surfaces: &Surfaces,
    group: &str,
) -> Result<Vec<ControlConfig>> {
    require("surface.controls")?;
    effective_controls(widget, surfaces, group)
}

/// `state` defaults of the control whose state widget (`stateOf` / `control.<id>`) is
/// `widget_id`, from its stored runtime entry else the manifest: what a control merges under
/// the stored state (C1 notes), so `getWidgetState` / `setWidgetState` see the same. Every
/// platform (no capability check: the state store exists everywhere).
pub(crate) fn control_state_defaults<R: Runtime>(
    widget: &Widget<R>,
    surfaces: &Surfaces,
    group: &str,
    widget_id: &str,
) -> Result<Option<Value>> {
    if surfaces.manifest.controls.is_empty() {
        return Ok(None);
    }
    Ok(effective_controls(widget, surfaces, group)?
        .into_iter()
        .find(|c| c.state_widget() == widget_id)
        .and_then(|c| c.state))
}

fn effective_controls<R: Runtime>(
    widget: &Widget<R>,
    surfaces: &Surfaces,
    group: &str,
) -> Result<Vec<ControlConfig>> {
    let stored = stored_controls(widget, group)?;
    Ok(surfaces
        .manifest
        .controls
        .iter()
        .map(|built| {
            let mut c = stored
                .get(&built.id)
                .and_then(|v| serde_json::from_value::<ControlConfig>(v.clone()).ok())
                .filter(|c| c.kind == built.kind && c.configurable == built.configurable)
                .unwrap_or_else(|| built.clone());
            c.display_name = built.display_name.clone();
            c.description = built.description.clone();
            c
        })
        .collect())
}

/// `reload_controls`: every id must be in the manifest.
pub(crate) fn reload_controls<R: Runtime>(
    widget: &Widget<R>,
    surfaces: &Surfaces,
    ids: Option<&[String]>,
) -> Result<bool> {
    for id in ids.unwrap_or_default() {
        surfaces.known(id)?;
    }
    require("surface.controls")?;
    native::reload_controls(widget, None, ids)?;
    Ok(true)
}

/// A placed control (`getActiveControls`).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ActiveControl {
    /// Control id.
    pub id: String,
    /// Instance the user picked (configurable controls).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub instance: Option<String>,
}

/// APNs push token of a placed control (`getControlPushTokens`).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ControlPushToken {
    /// Control id.
    pub id: String,
    /// Instance of a configurable control.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub instance: Option<String>,
    /// Hex token.
    pub token: String,
}

/// `group`: where the extension keeps its placement record ([`PLACEMENTS_KEY`], Apple).
pub(crate) fn get_active_controls<R: Runtime>(
    widget: &Widget<R>,
    group: &str,
) -> Result<Vec<ActiveControl>> {
    require("surface.controls")?;
    native::active_controls(widget, group)
}

pub(crate) fn request_add_control<R: Runtime>(
    widget: &Widget<R>,
    surfaces: &Surfaces,
    id: &str,
) -> Result<i64> {
    surfaces.known(id)?;
    require_if(cfg!(target_os = "android"), "requestAddControl")?;
    let slot = surfaces.tiles.get(id).copied();
    native::request_add_control(widget, id, slot)
}

pub(crate) fn get_control_push_tokens<R: Runtime>(
    widget: &Widget<R>,
    group: &str,
) -> Result<Vec<ControlPushToken>> {
    require_if(
        cfg!(any(target_os = "ios", target_os = "macos")),
        "getControlPushTokens",
    )?;
    Ok(native::apple_placed(widget, group)?.1)
}

/// `set_quick_actions`: the dynamic list (static ones come from the manifest at build time).
pub(crate) fn set_quick_actions<R: Runtime>(
    widget: &Widget<R>,
    surfaces: &Surfaces,
    items: &[QuickAction],
) -> Result<bool> {
    validate_quick_actions(items)?;
    require("surface.quickActions")?;
    crate::capabilities::log_surface_warnings(&[], items);
    let mut shell = surfaces.write.lock().unwrap_or_else(|e| e.into_inner());
    #[cfg(desktop)]
    shell.show(&shown_quick_actions(
        &surfaces.manifest.quick_actions,
        items,
    ))?;
    #[cfg(mobile)]
    let _ = &mut shell;
    native::set_quick_actions(widget, items)?;
    Ok(true)
}

/// Replace the surface that shows the desktop quick-action list and show the current list
/// on it at once (static items from the manifest, then the stored dynamic ones). The plugin
/// installs the platform's own (Windows jump list, macOS Dock menu) at start; an app or a
/// test may install another.
pub fn install_quick_action_shell<R: Runtime>(
    app: &tauri::AppHandle<R>,
    shell: Box<dyn QuickActionShell>,
) -> Result<()> {
    wrap_quick_action_shell(app, |_| shell)
}

/// Replace the shell with `wrap(current)` (e.g. one that also rebuilds a tray menu) and
/// show the current list on it. The new shell stays in place even when that first show
/// fails (the error is returned).
pub(crate) fn wrap_quick_action_shell<R: Runtime>(
    app: &tauri::AppHandle<R>,
    wrap: impl FnOnce(Box<dyn QuickActionShell>) -> Box<dyn QuickActionShell>,
) -> Result<()> {
    use tauri::Manager;
    let (Some(widget), Some(surfaces)) =
        (app.try_state::<Widget<R>>(), app.try_state::<Surfaces>())
    else {
        return Err(Error::new("widgets plugin is not set up"));
    };
    let mut slot = surfaces.write.lock().unwrap_or_else(|e| e.into_inner());
    let dynamic = native::quick_actions(widget.inner()).unwrap_or_default();
    let current = std::mem::replace(&mut *slot, Box::new(NoShell));
    *slot = wrap(current);
    slot.show(&shown_quick_actions(
        &surfaces.manifest.quick_actions,
        &dynamic,
    ))
}

/// The list the desktop shows now (tray-menu helper).
#[cfg(desktop)]
pub(crate) fn current_shown<R: Runtime>(app: &tauri::AppHandle<R>) -> Vec<ShownQuickAction> {
    use tauri::Manager;
    let (Some(widget), Some(surfaces)) =
        (app.try_state::<Widget<R>>(), app.try_state::<Surfaces>())
    else {
        return Vec::new();
    };
    let dynamic = native::quick_actions(widget.inner()).unwrap_or_default();
    shown_quick_actions(&surfaces.manifest.quick_actions, &dynamic)
}

pub(crate) fn get_quick_actions<R: Runtime>(widget: &Widget<R>) -> Result<Vec<QuickAction>> {
    require("surface.quickActions")?;
    native::quick_actions(widget)
}

pub(crate) fn pin_quick_action<R: Runtime>(widget: &Widget<R>, id: &str) -> Result<bool> {
    crate::group::validate_widget_id(id).map_err(|e| Error::Invalid(e.to_string()))?;
    require_if(cfg!(target_os = "android"), "pinQuickAction")?;
    native::pin_quick_action(widget, id)
}

/// The paired watch as the phone sees it (`get_watch_status`): the Apple Watch on iOS, the
/// Wear OS watch on Android (ADR 0014, the opt-in `tauri-widgets-wear-phone` module).
#[derive(Debug, Default, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct WatchStatus {
    /// iOS: WatchConnectivity exists (iPhone). Android: the Wear OS phone module is in the
    /// app and Google Play services are there. false on every other platform.
    pub supported: bool,
    /// iOS: read only when `plugins.widgets.watch` is on (valid after the session activates).
    /// Android: a node is connected over the Data Layer.
    pub paired: bool,
    /// The watch app is installed on the paired watch (Android: reachable with its capability).
    pub watch_app_installed: bool,
    /// The store is being mirrored: iOS watch on, session active, paired, app installed;
    /// Android watch app reachable and the last send worked.
    pub mirroring: bool,
    /// Last mirror send error (`payloadTooLarge`, …), `None` when the last send worked.
    pub last_error: Option<String>,
}

/// iOS / Android: the native plugin's `getWatchStatus`. Elsewhere all false: never fails there.
pub(crate) fn get_watch_status<R: Runtime>(widget: &Widget<R>) -> Result<WatchStatus> {
    #[cfg(any(target_os = "ios", target_os = "android"))]
    return Ok(serde_json::from_value(
        widget.run_native("getWatchStatus", serde_json::json!({}))?,
    )?);
    #[cfg(not(any(target_os = "ios", target_os = "android")))]
    {
        let _ = widget;
        Ok(WatchStatus::default())
    }
}

/// What a control tap writes and sends (the reference the Swift toggle intent and the
/// Android tile port).
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ControlTap {
    /// Widget id whose state the tap changes: `stateOf` or `control.<id>`.
    pub state_widget: String,
    /// State patch (`set`, plus the bound key = the new value for a toggle); empty = none.
    pub patch: Map<String, Value>,
    /// Action queued for the app with `widgetId: "control.<id>"`.
    pub action: Option<String>,
    /// Its payload.
    pub payload: Option<Value>,
}

/// A tap on `control`: a toggle passes its new value (`SetValueIntent.value`), a button `None`.
pub fn control_tap(control: &ControlConfig, value: Option<bool>) -> ControlTap {
    let mut patch = control.set.clone().unwrap_or_default();
    if let (ControlKind::Toggle, Some(key), Some(v)) = (control.kind, control.bound_key(), value) {
        patch.insert(key.to_string(), Value::Bool(v));
    }
    ControlTap {
        state_widget: control.state_widget(),
        patch,
        action: control.action.clone(),
        payload: control.payload.clone(),
    }
}

/// Control id of a WidgetKit kind `"<extension bundle id>.control.<id>"`: after the last
/// `.control.` (a bundle id may have such a segment).
pub fn control_id_of_kind(kind: &str) -> Option<&str> {
    kind.rsplit_once(".control.")
        .map(|(_, id)| id)
        .filter(|id| !id.is_empty())
}

/// App Group key of the extension's placement record: `{ "<ControlInfo.id>": "<instance>" }`
/// for configurable placements (Swift `TauriControlPlacements`). The app cannot decode a
/// placement's configuration intent itself (the type is the extension's), so it joins by id.
pub const PLACEMENTS_KEY: &str = "control_placements";

/// Placed controls from an Apple host's `ControlCenter.currentControls()`, given as JSON
/// `[{ "key", "kind", "token"? }]` (`key` = `ControlInfo.id`), with the extension's placement
/// record ([`PLACEMENTS_KEY`]) for instances: the `getActiveControls` list and the
/// `getControlPushTokens` list. Kinds that are not ours are skipped; bad JSON is no controls
/// (a bad or missing record, no instances).
pub fn placed_controls(
    json: &str,
    record: Option<&str>,
) -> (Vec<ActiveControl>, Vec<ControlPushToken>) {
    let list: Vec<Value> = serde_json::from_str(json).unwrap_or_default();
    let record: Map<String, Value> = record
        .and_then(|r| serde_json::from_str(r).ok())
        .unwrap_or_default();
    let mut active = Vec::new();
    let mut tokens = Vec::new();
    for c in &list {
        let Some(id) = c
            .get("kind")
            .and_then(Value::as_str)
            .and_then(control_id_of_kind)
        else {
            continue;
        };
        let instance = c
            .get("key")
            .and_then(Value::as_str)
            .and_then(|k| record.get(k))
            .and_then(Value::as_str)
            .map(str::to_string);
        if let Some(token) = c.get("token").and_then(Value::as_str) {
            tokens.push(ControlPushToken {
                id: id.to_string(),
                instance: instance.clone(),
                token: token.to_string(),
            });
        }
        active.push(ActiveControl {
            id: id.to_string(),
            instance,
        });
    }
    (active, tokens)
}

/// The id of `--tauri-widgets-action=<id>` / `--tauri-widgets-action <id>` in `argv`.
pub fn action_arg(argv: &[String]) -> Option<&str> {
    let mut it = argv.iter();
    while let Some(a) = it.next() {
        if let Some(v) = a.strip_prefix(ACTION_ARG) {
            if let Some(id) = v.strip_prefix('=') {
                return Some(id);
            }
            if v.is_empty() {
                return it.next().map(String::as_str);
            }
        }
    }
    None
}

/// Action of an `open` control (iOS `TauriOpenAppIntent`; macOS through
/// [`open_control_url`]), sent with `widgetId: "control.<id>"`.
pub const OPEN_ACTION: &str = "$open";

/// The `control.<id>` widget id of an `open` control's macOS deep link
/// `<scheme>://control/<id>`; `None` for any other URL (the app's own deep links).
pub fn open_control_url(url: &str) -> Option<String> {
    let (scheme, rest) = url.split_once("://")?;
    let id = rest.strip_prefix("control/")?;
    let widget_id = format!("control.{id}");
    (!scheme.is_empty() && crate::group::validate_widget_id(&widget_id).is_ok() && !id.is_empty())
        .then_some(widget_id)
}

/// Desktop: deliver the quick action named in `argv` (`--tauri-widgets-action=<id>`, as a
/// jump-list task or `.desktop` action launches the app). Call it from `setup` with
/// `std::env::args()` (cold start) and from `tauri-plugin-single-instance`'s callback
/// (warm start). The action is queued like a widget tap and reaches JavaScript as
/// `widget-action { widgetId: "shortcut", action: <id>, payload }` exactly once: at once
/// when the app already listens, else on `onWidgetAction`'s first poll.
///
/// An `open` control's deep link `<scheme>://control/<id>` among the arguments (macOS: pass
/// the URLs of `tauri-plugin-deep-link`'s `on_open_url`) becomes the iOS action
/// `widget-action { widgetId: "control.<id>", action: "$open" }`, so one handler serves both.
/// `false` when `argv` names no valid action or the plugin is not set up.
#[cfg(desktop)]
pub fn handle_args<R: Runtime>(app: &tauri::AppHandle<R>, argv: &[String]) -> bool {
    if let Some(id) = action_arg(argv) {
        return deliver(app, id);
    }
    argv.iter()
        .find_map(|a| open_control_url(a))
        .is_some_and(|widget_id| queue_action(app, OPEN_ACTION, None, &widget_id))
}

/// Queue quick action `id` for the app (jump-list launch, Dock menu, tray menu): the
/// `widget-action { widgetId: "shortcut" }` of [`handle_args`]. `false` for an id that is not
/// a widget id or when the plugin is not set up.
#[cfg(desktop)]
pub fn deliver<R: Runtime>(app: &tauri::AppHandle<R>, id: &str) -> bool {
    use tauri::Manager;
    if crate::group::validate_widget_id(id).is_err() {
        return false;
    }
    let (Some(widget), Some(surfaces)) =
        (app.try_state::<Widget<R>>(), app.try_state::<Surfaces>())
    else {
        return false;
    };
    let item = native::quick_actions(widget.inner())
        .unwrap_or_default()
        .into_iter()
        .chain(surfaces.manifest.quick_actions.iter().cloned())
        .find(|q| q.id == id);
    let payload = item.and_then(|q| q.payload).map(|p| p.to_string());
    queue_action(app, id, payload, SHORTCUT_WIDGET_ID)
}

/// Queue `widget-action { widgetId, action, payload }` like a widget tap and wake JavaScript.
#[cfg(desktop)]
fn queue_action<R: Runtime>(
    app: &tauri::AppHandle<R>,
    action: &str,
    payload: Option<String>,
    widget_id: &str,
) -> bool {
    use tauri::Manager;
    let Some(widget) = app.try_state::<Widget<R>>() else {
        return false;
    };
    let widget = widget.inner();
    let Some(group) = widget.default_group().map(String::from) else {
        return false;
    };
    let env = crate::WidgetActionEnvelope::new(action, payload, widget_id, group.as_str());
    let queued = widget.update_items(&group, |map| {
        let key = crate::store::PENDING_ACTIONS_KEY;
        let mut queue =
            crate::store::parse_pending_actions(crate::store::read_value(map, key).as_deref());
        queue.push(env);
        match crate::store::encode_pending_actions(&queue)
            .and_then(|q| crate::store::StoredValue::encode(&q))
        {
            Ok(raw) => vec![(key.to_string(), Some(raw))],
            Err(_) => Vec::new(),
        }
    });
    if queued.is_err() {
        return false;
    }
    widget.poll_once();
    true
}

/// Platform bodies. Mobile: the native plugin (methods in ADR 0010 "Hooks"). Desktop: the
/// `quick_actions` store key (Dock menu / jump list, C4); macOS controls through ControlCenter.
mod native {
    use super::*;

    #[cfg(mobile)]
    fn call(widget: &Widget<impl Runtime>, method: &str, args: Value) -> Result<Value> {
        widget.run_native(method, args)
    }

    #[cfg(mobile)]
    fn field<T: serde::de::DeserializeOwned>(v: Value, key: &str) -> Result<T> {
        Ok(serde_json::from_value(
            v.get(key).cloned().unwrap_or(Value::Array(Vec::new())),
        )?)
    }

    /// `group`: where `set_controls` stored the runtime controls (Android tiles read them
    /// there); `None` keeps the one the native side has.
    pub fn reload_controls<R: Runtime>(
        widget: &Widget<R>,
        group: Option<&str>,
        ids: Option<&[String]>,
    ) -> Result<()> {
        #[cfg(mobile)]
        call(
            widget,
            "reloadControls",
            serde_json::json!({ "ids": ids, "group": group }),
        )?;
        // macOS 26: the system re-reads only placed controls, so all of them reload.
        #[cfg(target_os = "macos")]
        // SAFETY: no arguments; the Swift side only messages ControlCenter.
        unsafe {
            macos_controls_reload_all();
        }
        #[cfg(desktop)]
        let _ = (widget, group, ids);
        Ok(())
    }

    pub fn active_controls<R: Runtime>(
        widget: &Widget<R>,
        group: &str,
    ) -> Result<Vec<ActiveControl>> {
        #[cfg(target_os = "android")]
        return {
            let _ = group;
            field(
                call(widget, "getActiveControls", serde_json::json!({}))?,
                "controls",
            )
        };
        #[cfg(not(target_os = "android"))]
        Ok(apple_placed(widget, group)?.0)
    }

    /// Apple: the placed controls the host reads (`ControlCenter.currentControls()` as
    /// `[{key, kind, token?}]`: iOS `getActiveControls` → `placed`, macOS through Swift) joined
    /// with the extension's placement record in `group`.
    pub fn apple_placed<R: Runtime>(
        widget: &Widget<R>,
        group: &str,
    ) -> Result<(Vec<ActiveControl>, Vec<ControlPushToken>)> {
        #[cfg(mobile)]
        let json = call(widget, "getActiveControls", serde_json::json!({}))?
            .get("placed")
            .map(Value::to_string)
            .unwrap_or_default();
        #[cfg(desktop)]
        let json = placed_json();
        let record = widget.get_items(PLACEMENTS_KEY, group)?;
        Ok(placed_controls(&json, record.as_deref()))
    }

    pub fn request_add_control<R: Runtime>(
        widget: &Widget<R>,
        id: &str,
        slot: Option<u8>,
    ) -> Result<i64> {
        // Android below 13 rejects with `Unsupported: …` (`Error::from_native` keeps the kind).
        #[cfg(mobile)]
        return call(
            widget,
            "requestAddControl",
            serde_json::json!({ "id": id, "slot": slot }),
        )
        .map_err(|e| {
            if e.kind() == "Unsupported" {
                Error::unsupported("requestAddControl (Android 13+)")
            } else {
                e
            }
        })?
        .get("result")
        .and_then(Value::as_i64)
        .ok_or_else(|| Error::new("requestAddControl: no result"));
        #[cfg(desktop)]
        {
            let _ = (widget, id, slot);
            Err(Error::unsupported("requestAddControl"))
        }
    }

    pub fn set_quick_actions<R: Runtime>(widget: &Widget<R>, items: &[QuickAction]) -> Result<()> {
        #[cfg(mobile)]
        call(
            widget,
            "setQuickActions",
            serde_json::json!({ "items": items }),
        )?;
        // Stored for `handle_args` and the tray-menu helper; C4 also publishes the Dock menu
        // (macOS) and the jump list (Windows) here.
        #[cfg(desktop)]
        {
            let group = desktop_group(widget)?;
            widget.set_items(QUICK_ACTIONS_KEY, &serde_json::to_string(items)?, &group)?;
        }
        Ok(())
    }

    pub fn quick_actions<R: Runtime>(widget: &Widget<R>) -> Result<Vec<QuickAction>> {
        #[cfg(mobile)]
        return field(
            call(widget, "getQuickActions", serde_json::json!({}))?,
            "items",
        );
        #[cfg(desktop)]
        {
            let group = desktop_group(widget)?;
            Ok(widget
                .get_items(QUICK_ACTIONS_KEY, &group)?
                .and_then(|raw| serde_json::from_str(&raw).ok())
                .unwrap_or_default())
        }
    }

    pub fn pin_quick_action<R: Runtime>(widget: &Widget<R>, id: &str) -> Result<bool> {
        #[cfg(mobile)]
        return Ok(
            call(widget, "pinQuickAction", serde_json::json!({ "id": id }))?
                .get("pinned")
                .and_then(Value::as_bool)
                .unwrap_or(false),
        );
        #[cfg(desktop)]
        {
            let _ = (widget, id);
            Err(Error::unsupported("pinQuickAction"))
        }
    }

    #[cfg(target_os = "macos")]
    extern "C" {
        fn macos_controls_reload_all() -> bool;
        fn macos_controls_current() -> *mut std::ffi::c_char;
        fn macos_widget_free_string(ptr: *mut std::ffi::c_char);
    }

    /// macOS: `ControlCenter.currentControls()` (none before macOS 26, on error or without an
    /// answer); other desktops have no controls (`require` refused already).
    #[cfg(desktop)]
    fn placed_json() -> String {
        #[cfg(target_os = "macos")]
        // SAFETY: the Swift side returns a strdup'd C string or null; freed once below.
        unsafe {
            let ptr = macos_controls_current();
            if ptr.is_null() {
                return String::new();
            }
            let json = std::ffi::CStr::from_ptr(ptr).to_string_lossy().into_owned();
            macos_widget_free_string(ptr);
            json
        }
        #[cfg(not(target_os = "macos"))]
        String::new()
    }

    /// Quick actions belong to the app, not a group: desktop keeps them in the default group.
    #[cfg(desktop)]
    fn desktop_group<R: Runtime>(widget: &Widget<R>) -> Result<String> {
        widget.resolve_group(None)
    }
}
