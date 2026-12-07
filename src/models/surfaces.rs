//! System surfaces beside widgets (ADR 0010): Control Center / Lock Screen controls
//! (Android Quick Settings tiles) and Home Screen quick actions (Android shortcuts, Dock
//! menu, jump-list tasks). One JSON shape on every platform; no element tree.

use std::collections::{BTreeMap, BTreeSet};

use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};

#[cfg(feature = "schema")]
use schemars::JsonSchema;

use super::ColorValue;
use crate::error::{Error, Result};

/// Android's ceiling for dynamic shortcuts per activity; the same cap everywhere.
pub use crate::limits::MAX_QUICK_ACTIONS;

/// Button or toggle: chosen at compile time on Apple (one Swift type per control).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(JsonSchema))]
#[serde(rename_all = "camelCase")]
pub enum ControlKind {
    /// Runs its action / state patch on tap.
    Button,
    /// On / off; a tap writes the new value to `bind.isOn`.
    Toggle,
}

/// A value for each toggle state.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(JsonSchema))]
pub struct OnOff<T> {
    /// Shown while on.
    pub on: T,
    /// Shown while off.
    pub off: T,
}

/// Value label: one text (button, or a toggle in both states) or one per toggle state.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(JsonSchema))]
#[serde(untagged)]
pub enum ValueLabel {
    /// The same text whatever the state.
    Text(String),
    /// `{ "on": "On", "off": "Off" }` (toggle only).
    OnOff(OnOff<String>),
}

/// Bring the app forward when the control is tapped.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct OpenTarget {
    /// Universal link / deep link to open instead of a plain launch.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub url: Option<String>,
}

/// A Control Center / Lock Screen / Action button control (Android: a Quick Settings tile).
#[derive(Debug, Clone, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct ControlConfig {
    /// `[A-Za-z0-9._-]`; the WidgetKit kind is `<extension bundle id>.control.<id>`.
    pub id: String,
    /// `button` or `toggle` (compile-time on Apple: fixed by the manifest).
    pub kind: ControlKind,
    /// The user picks a placement (instance) when adding it (Apple only; fixed by the manifest).
    #[serde(default, skip_serializing_if = "is_false")]
    pub configurable: bool,
    /// Name in the controls gallery (manifest only: compiled into the extension, never stored).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub display_name: Option<String>,
    /// Gallery description (manifest only).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub description: Option<String>,
    /// Title, resolved like widget text: `"{{t.lights}}"`, `"{{data.room}}"`.
    pub title: String,
    /// Value text: one string, or `{ "on", "off" }` for a toggle.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub value_label: Option<ValueLabel>,
    /// SF Symbol (Apple); mapped to a Material glyph on Android.
    pub system_name: String,
    /// Symbol while a toggle is on.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub system_name_on: Option<String>,
    /// Accent color.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tint: Option<ColorValue>,
    /// Toggle state when nothing is bound (literal default).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub is_on: Option<bool>,
    /// `{ "isOn": "state.<key>" }`: the toggle reads and writes that state key.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub bind: Option<BTreeMap<String, String>>,
    /// Action queued for the app on tap (`widget-action`, `widgetId: "control.<id>"`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub action: Option<String>,
    /// Payload sent with `action`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub payload: Option<Value>,
    /// State patch on tap, same operators as `set` on a button (`$toggle`, `$inc`, `$dec`, `null`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "schema", schemars(with = "Option<Map<String, Value>>"))]
    pub set: Option<Map<String, Value>>,
    /// Open the app on tap.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub open: Option<OpenTarget>,
    /// Ask to unlock before running (`authenticationPolicy`, Android `unlockAndRun`).
    #[serde(default, skip_serializing_if = "is_false")]
    pub requires_auth: bool,
    /// Hide the value where the system redacts (`privacySensitive`).
    #[serde(default, skip_serializing_if = "is_false")]
    pub private: bool,
    /// Action button hint (`controlWidgetActionHint`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub action_hint: Option<String>,
    /// Momentary status text (`controlWidgetStatus`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub status: Option<String>,
    /// Share the state (and instances) of widget `<id>`; default `control.<id>`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub state_of: Option<String>,
    /// Data for `{{data.…}}`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub data: Option<Value>,
    /// State defaults for `{{state.…}}` / `bind`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub state: Option<Value>,
    /// Localized strings for `{{t.…}}`, `{ "<locale>": { "<key>": "…" } }`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub strings: Option<Value>,
    /// Locale used when the device's has no table.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub default_locale: Option<String>,
}

/// Home Screen quick action / Android shortcut / Dock item / jump-list task.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct QuickAction {
    /// `[A-Za-z0-9._-]`: the `action` of the `widget-action` it sends (`widgetId: "shortcut"`).
    pub id: String,
    /// Menu title.
    pub title: String,
    /// Second line (iOS); Android long label.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub subtitle: Option<String>,
    /// SF Symbol (iOS), Material glyph (Android), menu image elsewhere.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub system_name: Option<String>,
    /// Deep link opened instead of sending an action.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub url: Option<String>,
    /// Sent with the action.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub payload: Option<Value>,
}

/// `src-tauri/tauri-widgets.controls.json`: the build input (one Swift type per control).
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct ControlsManifest {
    /// Controls compiled into the extension, with their default runtime fields.
    #[serde(default)]
    pub controls: Vec<ControlConfig>,
    /// Static quick actions (Info.plist, Dock menu at start, published on first run).
    #[serde(default)]
    pub quick_actions: Vec<QuickAction>,
}

fn is_false(b: &bool) -> bool {
    !*b
}

fn invalid(msg: impl Into<String>) -> Error {
    Error::Invalid(msg.into())
}

fn check_id(what: &str, id: &str) -> Result<()> {
    crate::group::validate_widget_id(id)
        .map(|_| ())
        .map_err(|_| {
            invalid(format!(
                "{what} \"{id}\" must be non-empty and use only letters, digits, '.', '_' or '-'"
            ))
        })
}

fn check_object(what: &str, v: Option<&Value>) -> Result<()> {
    match v {
        None | Some(Value::Object(_)) => Ok(()),
        Some(_) => Err(invalid(format!("{what} must be an object"))),
    }
}

impl ControlConfig {
    /// `state:` owner of this control: `stateOf` or `control.<id>`.
    pub fn state_widget(&self) -> String {
        self.state_of
            .clone()
            .unwrap_or_else(|| format!("control.{}", self.id))
    }

    /// The state key a toggle writes (`bind.isOn` = `state.<key>`).
    pub fn bound_key(&self) -> Option<&str> {
        self.bind.as_ref()?.get("isOn")?.strip_prefix("state.")
    }

    /// Rules every control obeys, at runtime and in the manifest.
    pub fn validate(&self) -> Result<()> {
        check_id("control id", &self.id)?;
        let at = |m: &str| invalid(format!("control \"{}\": {m}", self.id));
        if self.system_name.trim().is_empty() {
            return Err(at("systemName must not be empty"));
        }
        if let Some(s) = &self.state_of {
            check_id("stateOf", s)?;
        }
        if let Some(bind) = &self.bind {
            if let Some(k) = bind.keys().find(|k| *k != "isOn") {
                return Err(at(&format!("bind.{k}: only isOn can be bound")));
            }
            if let Some(path) = bind.get("isOn") {
                let key = path.strip_prefix("state.").unwrap_or("");
                if key.is_empty() || key.contains('.') {
                    return Err(at("bind.isOn must be \"state.<key>\""));
                }
            }
        }
        match self.kind {
            ControlKind::Toggle => {
                if self.is_on.is_none() && self.bound_key().is_none() {
                    return Err(at("a toggle needs isOn or bind.isOn"));
                }
            }
            ControlKind::Button => {
                if self.is_on.is_some() || self.bound_key().is_some() {
                    return Err(at("a button has no isOn"));
                }
                if matches!(self.value_label, Some(ValueLabel::OnOff(_))) {
                    return Err(at("a button's valueLabel is one string"));
                }
            }
        }
        if self.configurable && self.state_of.is_none() {
            return Err(at(
                "configurable needs stateOf (the widget whose instances it picks)",
            ));
        }
        check_object("data", self.data.as_ref())?;
        check_object("state", self.state.as_ref())?;
        check_object("strings", self.strings.as_ref())?;
        Ok(())
    }

    /// Runtime fields only: what the store keeps (`displayName` / `description` are build-time).
    pub fn runtime(&self) -> Self {
        Self {
            display_name: None,
            description: None,
            ..self.clone()
        }
    }
}

impl QuickAction {
    /// Id charset and a non-empty title.
    pub fn validate(&self) -> Result<()> {
        check_id("quick action id", &self.id)?;
        if self.title.trim().is_empty() {
            return Err(invalid(format!(
                "quick action \"{}\": title must not be empty",
                self.id
            )));
        }
        Ok(())
    }
}

/// A list of quick actions: each valid, ids unique, at most [`MAX_QUICK_ACTIONS`].
pub fn validate_quick_actions(items: &[QuickAction]) -> Result<()> {
    if items.len() > MAX_QUICK_ACTIONS {
        return Err(invalid(format!(
            "{} quick actions; at most {MAX_QUICK_ACTIONS}",
            items.len()
        )));
    }
    unique(items.iter().map(|q| q.id.as_str()), "quick action")?;
    items.iter().try_for_each(QuickAction::validate)
}

fn unique<'a>(ids: impl Iterator<Item = &'a str>, what: &str) -> Result<()> {
    let mut seen = BTreeSet::new();
    for id in ids {
        if !seen.insert(id) {
            return Err(invalid(format!("{what} \"{id}\" appears twice")));
        }
    }
    Ok(())
}

/// Controls of one `setControls` call: each valid, ids unique.
pub fn validate_controls(items: &[ControlConfig]) -> Result<()> {
    unique(items.iter().map(|c| c.id.as_str()), "control")?;
    items.iter().try_for_each(ControlConfig::validate)
}

impl ControlsManifest {
    /// Everything [`validate_controls`] / [`validate_quick_actions`] check, plus a gallery
    /// name per control.
    pub fn validate(&self) -> Result<()> {
        validate_controls(&self.controls)?;
        if let Some(c) = self.controls.iter().find(|c| {
            c.display_name
                .as_deref()
                .is_none_or(|n| n.trim().is_empty())
        }) {
            return Err(invalid(format!(
                "control \"{}\": displayName must not be empty",
                c.id
            )));
        }
        validate_quick_actions(&self.quick_actions)
    }

    /// The manifest entry of control `id`.
    pub fn control(&self, id: &str) -> Option<&ControlConfig> {
        self.controls.iter().find(|c| c.id == id)
    }
}

// ─── Wear OS complication slot (ADR 0014) ─────────────────────────────────────

/// A number, or a text resolved to one (`"{{data.progress}}"`, `"0.5"`).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(JsonSchema))]
#[serde(untagged)]
pub enum NumberOrText {
    /// A literal number.
    Number(f64),
    /// Placeholders or a numeric string; not a number after resolution: no value.
    Text(String),
}

/// Where an image comes from: the source fields of the `image` element, same lookup order
/// (`asset`, then `data` / `url`; `systemName` a glyph).
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct ImageSource {
    /// SF Symbol / Material glyph name.
    #[serde(
        default,
        deserialize_with = "super::lenient::or_default",
        skip_serializing_if = "Option::is_none"
    )]
    pub system_name: Option<String>,
    /// Bundled asset, then the image store key of that name.
    #[serde(
        default,
        deserialize_with = "super::lenient::or_default",
        skip_serializing_if = "Option::is_none"
    )]
    pub asset: Option<String>,
    /// Remote image URL.
    #[serde(
        default,
        deserialize_with = "super::lenient::or_default",
        skip_serializing_if = "Option::is_none"
    )]
    pub url: Option<String>,
    /// Base64 image data.
    #[serde(
        default,
        deserialize_with = "super::lenient::or_default",
        skip_serializing_if = "Option::is_none"
    )]
    pub data: Option<String>,
}

/// What a tap does: queue `action` for the app and / or patch the state (`set`, the button
/// operators).
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct SurfaceTap {
    /// Action queued for the app (`widget-action`).
    #[serde(
        default,
        deserialize_with = "super::lenient::or_default",
        skip_serializing_if = "Option::is_none"
    )]
    pub action: Option<String>,
    /// Payload sent with `action`.
    #[serde(
        default,
        deserialize_with = "super::lenient::or_default",
        skip_serializing_if = "Option::is_none"
    )]
    pub payload: Option<Value>,
    /// State patch (`$toggle`, `$inc`, `$dec`, `null`).
    #[serde(
        default,
        deserialize_with = "super::lenient::or_default",
        skip_serializing_if = "Option::is_none"
    )]
    #[cfg_attr(feature = "schema", schemars(with = "Option<Map<String, Value>>"))]
    pub set: Option<Map<String, Value>>,
}

/// The Wear OS complication of a widget: typed fields, no element tree. Resolved like
/// widget text (`{{…}}`, `strings`, `data`, `state`) with env family `complication`. Each
/// field is lenient on its own (ADR 0001): a bad one is absent, the rest of the slot stays.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct ComplicationConfig {
    /// Main text (short / long text and ranged types).
    #[serde(
        default,
        deserialize_with = "super::lenient::or_default",
        skip_serializing_if = "Option::is_none"
    )]
    pub text: Option<String>,
    /// Secondary text.
    #[serde(
        default,
        deserialize_with = "super::lenient::or_default",
        skip_serializing_if = "Option::is_none"
    )]
    pub title: Option<String>,
    /// Ranged value; not a number after resolution: the ranged type has no data.
    #[serde(
        default,
        deserialize_with = "super::lenient::or_default",
        skip_serializing_if = "Option::is_none"
    )]
    pub value: Option<NumberOrText>,
    /// Range start (default 0).
    #[serde(
        default,
        deserialize_with = "super::lenient::or_default",
        skip_serializing_if = "Option::is_none"
    )]
    pub min: Option<NumberOrText>,
    /// Range end (default 1).
    #[serde(
        default,
        deserialize_with = "super::lenient::or_default",
        skip_serializing_if = "Option::is_none"
    )]
    pub max: Option<NumberOrText>,
    /// Icon (image types, and beside the text).
    #[serde(
        default,
        deserialize_with = "super::lenient::or_default",
        skip_serializing_if = "Option::is_none"
    )]
    pub icon: Option<ImageSource>,
    /// Tap behaviour; none: the tap opens the app.
    #[serde(
        default,
        deserialize_with = "super::lenient::or_default",
        skip_serializing_if = "Option::is_none"
    )]
    pub tap: Option<SurfaceTap>,
}
