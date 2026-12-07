//! Plugin config from `tauri.conf.json` → `plugins.widgets`.

use serde::Deserialize;

#[cfg(feature = "schema")]
use schemars::JsonSchema;

/// Which Apple host→widget channel to use.
///
/// Pick this at build time (you know your signing). Do not rely on runtime fan-out.
///
/// `Default` is the kind used when nothing is set: `widgetContainer` on macOS, `appGroup`
/// elsewhere.
#[derive(Debug, Clone, Copy, Deserialize, PartialEq, Eq)]
#[cfg_attr(feature = "schema", derive(JsonSchema))]
#[serde(rename_all = "camelCase")]
pub enum TransportKind {
    /// App Group shared container file (`widget_data.json`). Needs a real Team ID.
    AppGroup,
    /// App Group `UserDefaults` suite. Same signing requirements as [`AppGroup`](Self::AppGroup).
    UserDefaults,
    /// Widget extension container file. Works with ad-hoc signing; macOS host must not be
    /// sandboxed. The macOS default.
    WidgetContainer,
}

impl Default for TransportKind {
    fn default() -> Self {
        if cfg!(target_os = "macos") {
            Self::WidgetContainer
        } else {
            Self::AppGroup
        }
    }
}

impl TransportKind {
    /// Parse `WIDGET_TRANSPORT` / conf string.
    pub fn parse(s: &str) -> Option<Self> {
        match s.trim().to_ascii_lowercase().as_str() {
            "appgroup" | "app_group" | "app-group" => Some(Self::AppGroup),
            "userdefaults" | "user_defaults" | "user-defaults" | "defaults" => {
                Some(Self::UserDefaults)
            }
            "widgetcontainer" | "widget_container" | "widget-container" | "container" => {
                Some(Self::WidgetContainer)
            }
            _ => None,
        }
    }

    /// Wire / conf string for this kind (`appGroup`, …).
    pub fn as_str(self) -> &'static str {
        match self {
            Self::AppGroup => "appGroup",
            Self::UserDefaults => "userDefaults",
            Self::WidgetContainer => "widgetContainer",
        }
    }
}

/// `plugins.widgets` object from `tauri.conf.json`.
#[derive(Debug, Clone, Deserialize, Default)]
#[cfg_attr(feature = "schema", derive(JsonSchema))]
#[serde(rename_all = "camelCase")]
pub struct WidgetsPluginConfig {
    /// Host→widget transport driver. Unset: `widgetContainer` on macOS (a Developer ID
    /// extension without a provisioning profile cannot open a `group.*` container),
    /// `appGroup` elsewhere. The removed `"auto"` still parses, as unset, with a warning.
    #[serde(default, deserialize_with = "transport_or_auto")]
    #[cfg_attr(feature = "schema", schemars(with = "Option<TransportKind>"))]
    pub transport: Option<TransportKind>,
    /// App Group id, e.g. `group.com.example.app`.
    pub app_group: Option<String>,
    /// Widget extension bundle id (macOS container path). Default: `{app_id}.widgetkit`.
    pub extension_bundle_id: Option<String>,
    /// Desktop: reopen the widget windows that were open when the app last quit.
    #[serde(default)]
    pub restore_windows_on_start: bool,
    /// Desktop surface for live activities: `"island"` (default) a Dynamic-Island pill at
    /// the top centre of the primary display (around the notch on notched Macs, expands on
    /// hover); `"window"` a small always-on-top window in the top-right corner;
    /// `"notification"` a system notification (feature `notify`, Linux / Windows).
    #[serde(default)]
    pub activity_surface: Option<String>,
    /// Build-time controls manifest (ADR 0010), copied here from
    /// `src-tauri/tauri-widgets.controls.json` by every `tauri-widgets init*`. Do not edit by hand.
    #[serde(default)]
    pub controls: Option<crate::models::ControlsManifest>,
    /// Android Quick Settings tile slot (1–4) of each control id, written by
    /// `tauri-widgets init --platforms android`.
    #[serde(default)]
    pub tiles: Option<std::collections::BTreeMap<String, u8>>,
    /// Hosts a `source` request may send widget secrets to (ADR 0008 §4): an exact host name
    /// (`api.example.com`) or `*.example.com` for any subdomain. Compared without case and
    /// port. Empty (the default): a `{{secret.…}}` header is never filled and the fetch
    /// reports `secret-host-not-allowed`. App config only: JavaScript cannot change it.
    #[serde(default)]
    pub secret_hosts: Vec<String>,
    /// iOS: mirror the store to the paired Apple Watch app (WatchConnectivity). The plugin
    /// becomes the app's WCSession delegate (never replacing one already set).
    #[serde(default)]
    pub watch: bool,
    /// Send the widget secrets to the paired watch (Apple Watch, Wear OS) so the watch can
    /// fetch a `source` with `{{secret.…}}` by itself (ADR 0014). Default `false`: secrets stay
    /// on the phone and such sources refresh only through the phone's mirror.
    #[serde(default)]
    pub watch_secrets: Option<bool>,
    /// Apple: extra App Groups of the watch app and watch widget targets, beside `appGroup`.
    #[serde(default)]
    pub watch_groups: Option<Vec<String>>,
}

/// `transport`, where the removed `"auto"` (a start-up probe, ADR 0012) reads as unset.
fn transport_or_auto<'de, D: serde::Deserializer<'de>>(
    d: D,
) -> Result<Option<TransportKind>, D::Error> {
    #[derive(Deserialize)]
    #[serde(untagged)]
    enum Raw {
        Kind(TransportKind),
        Removed(Removed),
    }
    #[derive(Deserialize)]
    #[serde(rename_all = "camelCase")]
    enum Removed {
        Auto,
    }
    Ok(match Option::<Raw>::deserialize(d)? {
        Some(Raw::Kind(k)) => Some(k),
        Some(Raw::Removed(Removed::Auto)) => {
            log::warn!(
                "plugins.widgets.transport = \"auto\" was removed and reads as unset (the \
                 platform default, {}). Set appGroup, userDefaults or widgetContainer.",
                TransportKind::default().as_str()
            );
            None
        }
        None => None,
    })
}

impl WidgetsPluginConfig {
    /// Fill `appGroup` with `group.<identifier>` when the app did not set it (the group
    /// commands that omit `group` use, see `Widget::resolve_group`).
    pub fn with_defaults(mut self, identifier: &str) -> Self {
        let missing = self
            .app_group
            .as_deref()
            .map(str::trim)
            .unwrap_or("")
            .is_empty();
        if missing && !identifier.trim().is_empty() {
            self.app_group = Some(format!("group.{}", identifier.trim()));
        }
        self
    }
}

/// Merge conf + env into the effective kind.
pub fn effective_transport(cfg: &WidgetsPluginConfig) -> TransportKind {
    effective_transport_with(cfg, std::env::var("WIDGET_TRANSPORT").ok().as_deref())
}

/// [`effective_transport`] with the `WIDGET_TRANSPORT` value given: a known spelling wins
/// over conf; blank or unknown is ignored; neither → `widgetContainer` on macOS, else
/// `appGroup`.
pub fn effective_transport_with(
    cfg: &WidgetsPluginConfig,
    env_value: Option<&str>,
) -> TransportKind {
    env_value
        .filter(|s| !s.is_empty())
        .and_then(TransportKind::parse)
        .or(cfg.transport)
        .unwrap_or_default()
}
