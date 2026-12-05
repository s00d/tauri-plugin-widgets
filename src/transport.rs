//! Apple host→widget transport: one driver, chosen by config (not runtime fan-out).
//!
//! Availability (`containerURL`, suite exists) is **not** delivery proof — the
//! developer picks [`crate::config::TransportKind`] from signing knowledge.

use crate::config::{effective_transport, TransportKind, WidgetsPluginConfig};
use crate::error::Error;
use crate::store::{self, DataMap};
use serde::{Deserialize, Serialize};
use std::path::PathBuf;
use std::sync::Arc;

/// Driver name written into widget receipts (`appgroup` file transport).
pub const NAME_APPGROUP: &str = "appgroup";
/// Driver name for App Group `UserDefaults` suite.
pub const NAME_DEFAULTS: &str = "defaults";
/// Driver name for widget extension container file.
pub const NAME_CONTAINER: &str = "container";

/// Widget-side ack that it rendered a config from a specific transport.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Receipt {
    /// Transport that won freshest pick on the widget.
    /// Also accepts `source` from the richer render-receipt schema.
    #[serde(alias = "source")]
    pub read_from: String,
    /// Config-map nonce the widget observed.
    pub nonce: u64,
    /// Unix ms when the receipt was written.
    pub ts: u64,
}

/// Where the macOS file transports live. The plugin builds it once at startup
/// ([`StorePaths::from_env`]); tests pass their own temp dirs, so nothing reads or
/// mutates process env after startup.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct StorePaths {
    /// Stands in for `$HOME` in `Library/Containers/<extension>/Data/widget_data.json`.
    pub container_root: PathBuf,
    /// Widget extension bundle id; `None` derives `{app_id}.widgetkit` from the group.
    pub extension_bundle: Option<String>,
    /// App Group `widget_data.json` used instead of the OS container lookup.
    pub app_group_file: Option<PathBuf>,
    /// A `widget_data.json` standing in for the App Group `UserDefaults` suite. The suite
    /// is one per machine (cfprefsd), shared by every process using the group; tests give
    /// each sandbox its own file instead.
    pub defaults_file: Option<PathBuf>,
    /// A JSON file (mode 0600) standing in for the Keychain the macOS host keeps widget
    /// secrets in (ADR 0008 §4): the Keychain is one per user and refuses an unsigned test
    /// binary. `None` (the plugin): the Keychain. Ignored on other platforms.
    pub secrets_file: Option<PathBuf>,
    /// Skip the `F_FULLFSYNC` before each store file's rename. The rename alone keeps
    /// every reader on a whole map; the flush only adds durability across power loss, and
    /// it serializes the whole volume (other processes' file operations wait behind it).
    /// For throwaway stores (tests' temp dirs); the plugin always flushes.
    pub skip_fsync: bool,
}

impl StorePaths {
    /// The plugin's paths: `extensionBundleId` from config, else `WIDGET_EXTENSION_BUNDLE`;
    /// root `WIDGET_CONTAINER_ROOT`, else `$HOME`; App Group file
    /// `WIDGET_APP_GROUP_DATA_FILE` (test / dev overrides; blank values are ignored).
    pub fn from_env(cfg: &WidgetsPluginConfig) -> Self {
        Self::from_vars(cfg, |k| std::env::var(k).ok())
    }

    /// [`Self::from_env`] with the environment given as a lookup.
    pub fn from_vars(cfg: &WidgetsPluginConfig, lookup: impl Fn(&str) -> Option<String>) -> Self {
        let var = |k: &str| lookup(k).filter(|v| !v.trim().is_empty());
        Self {
            container_root: PathBuf::from(
                var("WIDGET_CONTAINER_ROOT")
                    .or_else(|| var("HOME"))
                    .unwrap_or_default(),
            ),
            extension_bundle: cfg
                .extension_bundle_id
                .as_deref()
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .map(String::from)
                .or_else(|| var("WIDGET_EXTENSION_BUNDLE")),
            app_group_file: var("WIDGET_APP_GROUP_DATA_FILE").map(PathBuf::from),
            defaults_file: None,
            secrets_file: None,
            skip_fsync: false,
        }
    }
}

/// A transport's map as it is now. `Unreadable` (exists, cannot be read or parsed) is not
/// `Missing`: a write over it would replace a map nobody saw (ADR 0011 I4).
#[derive(Debug)]
pub enum Read {
    /// Nothing stored yet.
    Missing,
    /// The map as stored.
    Map(DataMap),
    /// There, but it cannot be read or parsed.
    Unreadable(std::io::Error),
}

impl Read {
    /// The map, if there is one (`Missing` and `Unreadable` alike).
    pub fn map(self) -> Option<DataMap> {
        match self {
            Read::Map(m) => Some(m),
            _ => None,
        }
    }
}

/// Host-side read/write channel to the widget extension.
pub trait Transport: Send + Sync {
    /// Stable driver id (`appgroup` / `defaults` / `container`).
    fn name(&self) -> &'static str;
    /// Cheap local probe — must NOT be treated as delivery proof by itself.
    fn available(&self) -> bool;
    /// The map: missing, read, or there but unreadable.
    fn read_checked(&self) -> Read;
    /// The map if it reads (best effort: sibling sweeps, tests).
    fn read(&self) -> Option<DataMap> {
        self.read_checked().map()
    }
    /// Persist the config map (bumps meta via caller).
    fn write(&self, map: &DataMap) -> crate::Result<()>;
    /// Widget-side ack for the last painted nonce.
    fn read_receipt(&self) -> Option<Receipt>;
    /// Host-written ack (rare; mostly widget writes receipts).
    fn write_receipt(&self, receipt: &Receipt) -> crate::Result<()>;
}

/// Resolve a single host transport from plugin config (+ `WIDGET_TRANSPORT`).
pub fn resolve_driver(
    cfg: &WidgetsPluginConfig,
    paths: &StorePaths,
) -> crate::Result<Arc<dyn Transport>> {
    #[cfg(not(target_os = "macos"))]
    {
        let _ = (cfg, paths);
        Err(Error::new(
            "Apple transport drivers are only available on macOS host builds",
        ))
    }
    #[cfg(target_os = "macos")]
    build_driver(effective_transport(cfg), cfg, paths)
}

/// Fail loud when the chosen transport cannot be constructed.
pub fn build_driver(
    kind: TransportKind,
    cfg: &WidgetsPluginConfig,
    paths: &StorePaths,
) -> crate::Result<Arc<dyn Transport>> {
    // Validate appGroup before the platform gate so CI/non-macOS tests see the
    // configuration error rather than a generic "Apple-only" message.
    let group = require_app_group(cfg)?;
    #[cfg(not(target_os = "macos"))]
    {
        let _ = (kind, paths, group);
        Err(Error::new(
            "Apple transport drivers are only available on macOS host builds",
        ))
    }
    #[cfg(target_os = "macos")]
    match kind {
        TransportKind::AppGroup => crate::macos_transport::app_group_transport(paths, group),
        TransportKind::UserDefaults => Ok(crate::macos_transport::user_defaults_transport(
            paths, group,
        )),
        TransportKind::WidgetContainer => Ok(crate::macos_transport::widget_container_transport(
            paths, group,
        )),
    }
}

/// iOS: only `appGroup` (the iOS default). Other kinds fail at init.
/// Android: Apple-only transports are ignored (treated as AppGroup / SharedPreferences).
pub fn validate_mobile_transport(cfg: &WidgetsPluginConfig) -> crate::Result<TransportKind> {
    let kind = effective_transport(cfg);
    // Android: SharedPreferences — Apple transport enums are not meaningful here.
    #[cfg(target_os = "android")]
    {
        let _ = kind;
        Ok(TransportKind::AppGroup)
    }
    #[cfg(not(target_os = "android"))]
    {
        match kind {
            TransportKind::AppGroup => {
                // Fail closed: App Group id is required on iOS for a shared container.
                let _ = require_app_group(cfg)?;
                Ok(TransportKind::AppGroup)
            }
            TransportKind::UserDefaults | TransportKind::WidgetContainer => Err(Error::new(format!(
                "iOS supports transport=appGroup only (got transport={}).\n\
                 UserDefaults suite and widget-container writes from the host are not supported on iOS.\n\
                 Set plugins.widgets.transport to \"appGroup\" in tauri.conf.json.",
                kind.as_str()
            ))),
        }
    }
}

fn require_app_group(cfg: &WidgetsPluginConfig) -> crate::Result<&str> {
    cfg.app_group
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .ok_or_else(|| {
            Error::new(
                "plugins.widgets.appGroup is required in tauri.conf.json \
                 (e.g. \"group.com.example.app\").",
            )
        })
}

/// Thin alias of [`store::pick_freshest`] for transport callers.
pub fn pick_freshest_maps(maps: Vec<DataMap>) -> DataMap {
    store::pick_freshest(maps)
}
