//! Apple host→widget transport: one driver, chosen by config (not runtime fan-out).
//!
//! Availability (`containerURL`, suite exists) is **not** delivery proof — the
//! developer picks [`crate::config::TransportKind`] from signing knowledge.

use crate::config::{effective_transport, TransportKind, WidgetsPluginConfig};
use crate::error::Error;
use crate::store::{self, map_nonce, DataMap};
use serde::{Deserialize, Serialize};
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex};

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

/// Host-side read/write channel to the widget extension.
pub trait Transport: Send + Sync {
    /// Stable driver id (`appgroup` / `defaults` / `container`).
    fn name(&self) -> &'static str;
    /// Cheap local probe — must NOT be treated as delivery proof by itself.
    fn available(&self) -> bool;
    /// Read the config map if present.
    fn read(&self) -> Option<DataMap>;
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
    {
        let kind = effective_transport(cfg);
        match kind {
            TransportKind::Auto => probe_once(cfg, paths),
            other => build_driver(other, cfg, paths),
        }
    }
}

/// Fail loud when the chosen transport cannot be constructed.
pub fn build_driver(
    kind: TransportKind,
    cfg: &WidgetsPluginConfig,
    paths: &StorePaths,
) -> crate::Result<Arc<dyn Transport>> {
    // Validate appGroup before the platform gate so CI/non-macOS tests see the
    // configuration error rather than a generic "Apple-only" message.
    if matches!(
        kind,
        TransportKind::AppGroup | TransportKind::UserDefaults | TransportKind::WidgetContainer
    ) {
        let _ = require_app_group(cfg)?;
    }
    #[cfg(not(target_os = "macos"))]
    {
        let _ = (kind, paths);
        Err(Error::new(
            "Apple transport drivers are only available on macOS host builds",
        ))
    }
    #[cfg(target_os = "macos")]
    {
        if matches!(kind, TransportKind::Auto) {
            return Err(Error::new(
                "build_driver(Auto) is invalid — use resolve_driver / probe_once",
            ));
        }
        let group = require_app_group(cfg)?;

        match kind {
            TransportKind::AppGroup => crate::macos_transport::app_group_transport(paths, group),
            TransportKind::UserDefaults => Ok(crate::macos_transport::user_defaults_transport(
                paths, group,
            )),
            TransportKind::WidgetContainer => Ok(
                crate::macos_transport::widget_container_transport(paths, group),
            ),
            TransportKind::Auto => unreachable!(),
        }
    }
}

/// iOS: only `appGroup` (or `auto` → appGroup). Other kinds fail at init.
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
            TransportKind::AppGroup | TransportKind::Auto => {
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

/// Dev-only: try candidates once, latch the first with a matching receipt, else container.
#[cfg(target_os = "macos")]
fn probe_once(cfg: &WidgetsPluginConfig, paths: &StorePaths) -> crate::Result<Arc<dyn Transport>> {
    log::warn!(
        "transport=auto — development only. Pin plugins.widgets.transport before release \
         (appGroup with Team ID, or widgetContainer for ad-hoc)."
    );
    let group = require_app_group(cfg)?;
    probe_among(crate::macos_transport::all_transports(paths, group))
}

/// The `auto` probe over `candidates`: write a probe map (the freshest existing map, so
/// live configs and taps survive) with a nonce above every map and receipt to each
/// available candidate, then latch the one whose own receipt acks exactly that nonce;
/// without an ack, the widget container.
pub fn probe_among(candidates: Vec<Arc<dyn Transport>>) -> crate::Result<Arc<dyn Transport>> {
    // Preserve the freshest existing map so probing does not wipe live configs/actions.
    let mut probe = candidates
        .iter()
        .filter_map(|t| t.read())
        .max_by_key(map_nonce)
        .unwrap_or_default();
    let floor = candidates
        .iter()
        .filter_map(|t| t.read_receipt().map(|r| r.nonce))
        .max()
        .unwrap_or(0)
        .max(map_nonce(&probe));
    probe.insert("__probe__".into(), "1".into());
    // Unique nonce above any existing map/receipt — avoid latching on stale receipts.
    store::touch_meta_above(&mut probe, floor);
    let nonce = map_nonce(&probe);

    for t in &candidates {
        if t.available() {
            let _ = t.write(&probe);
        }
    }

    // Prefer an exact post-write receipt match for this probe nonce + transport name.
    for t in &candidates {
        if let Some(r) = t.read_receipt() {
            if r.read_from == t.name() && r.nonce == nonce {
                log::warn!(
                    "transport=auto latched {:?} — set plugins.widgets.transport = \"{}\"",
                    t.name(),
                    match t.name() {
                        NAME_APPGROUP => "appGroup",
                        NAME_DEFAULTS => "userDefaults",
                        NAME_CONTAINER => "widgetContainer",
                        other => other,
                    }
                );
                return Ok(Arc::clone(t));
            }
        }
    }

    // No widget receipt yet: latch container (works for ad-hoc) and tell the developer.
    let container = candidates
        .into_iter()
        .find(|t| t.name() == NAME_CONTAINER)
        .ok_or_else(|| Error::new("transport=auto: widgetContainer candidate missing"))?;
    log::warn!(
        "transport=auto: no matching receipt yet — latching widgetContainer. \
         After the widget paints once, set plugins.widgets.transport explicitly \
         (appGroup if Team ID + App Groups work)."
    );
    Ok(container)
}

/// Thin alias of [`store::pick_freshest`] for transport callers.
pub fn pick_freshest_maps(maps: Vec<DataMap>) -> DataMap {
    store::pick_freshest(maps)
}

// ─── Fake transport (tests) ──────────────────────────────────────────────────

/// In-memory transport for tests.
pub struct FakeTransport {
    name: &'static str,
    available: AtomicBool,
    /// Plays a widget that paints every write: each write leaves its own receipt.
    acks: AtomicBool,
    map: Mutex<Option<DataMap>>,
    receipt: Mutex<Option<Receipt>>,
    /// How many successful `write` calls occurred.
    pub writes: AtomicU64,
}

impl FakeTransport {
    /// Available transport with empty map/receipt.
    pub fn new(name: &'static str) -> Arc<Self> {
        Arc::new(Self {
            name,
            available: AtomicBool::new(true),
            acks: AtomicBool::new(false),
            map: Mutex::new(None),
            receipt: Mutex::new(None),
            writes: AtomicU64::new(0),
        })
    }

    /// Toggle [`Transport::available`].
    pub fn set_available(&self, v: bool) {
        self.available.store(v, Ordering::Relaxed);
    }

    /// From now on every write is acked with a receipt naming this transport and the
    /// written map's nonce (a widget that reads this channel).
    pub fn ack_writes(&self, v: bool) {
        self.acks.store(v, Ordering::Relaxed);
    }

    /// Inject a widget receipt without going through write_receipt.
    pub fn plant_receipt(&self, receipt: Receipt) {
        *self.receipt.lock().unwrap() = Some(receipt);
    }

    /// Snapshot of [`Self::writes`].
    pub fn write_count(&self) -> u64 {
        self.writes.load(Ordering::Relaxed)
    }
}

impl Transport for FakeTransport {
    fn name(&self) -> &'static str {
        self.name
    }

    fn available(&self) -> bool {
        self.available.load(Ordering::Relaxed)
    }

    fn read(&self) -> Option<DataMap> {
        self.map.lock().unwrap().clone()
    }

    fn write(&self, map: &DataMap) -> crate::Result<()> {
        self.writes.fetch_add(1, Ordering::Relaxed);
        *self.map.lock().unwrap() = Some(map.clone());
        if self.acks.load(Ordering::Relaxed) {
            *self.receipt.lock().unwrap() = Some(Receipt {
                read_from: self.name.into(),
                nonce: map_nonce(map),
                ts: store::now_ms(),
            });
        }
        Ok(())
    }

    fn read_receipt(&self) -> Option<Receipt> {
        self.receipt.lock().unwrap().clone()
    }

    fn write_receipt(&self, receipt: &Receipt) -> crate::Result<()> {
        *self.receipt.lock().unwrap() = Some(receipt.clone());
        Ok(())
    }
}
