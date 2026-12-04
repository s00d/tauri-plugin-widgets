use serde::Serialize;
use serde_json::Value;
use std::collections::HashSet;
use std::env;
use std::sync::Mutex;
use std::time::Instant;
use tauri::{plugin::PluginApi, AppHandle, Emitter, Manager, Runtime};

use crate::apply::{config_content_hash, ApplyOutcome, ReloadOutcome};
use crate::config::WidgetsPluginConfig;
use crate::models::{WidgetConfig, WidgetWindowConfig};
use crate::receipt::{ReceiptStore, WidgetRenderReceipt};
use crate::store::config_key;
use crate::trace::{TraceEvent, TraceStore, WidgetTrace};
use crate::transport::validate_mobile_transport;

/// Default minimum interval between plugin-triggered reloads (**iOS/Android host only**): none.
///
/// Commands come from the running app, and WidgetKit does not charge reloads while the
/// containing app is in the foreground; Android has no reload budget at all. A default
/// throttle only left widgets stale for minutes after a tap. Set
/// `TAURI_WIDGET_MIN_RELOAD_SECS` to throttle background-driven updates yourself.
const DEFAULT_RELOAD_MIN_INTERVAL_SECS: u64 = 0;

fn reload_min_interval_secs() -> u64 {
    match env::var("TAURI_WIDGET_MIN_RELOAD_SECS") {
        Ok(v) => v
            .trim()
            .parse::<u64>()
            .unwrap_or(DEFAULT_RELOAD_MIN_INTERVAL_SECS),
        Err(_) => DEFAULT_RELOAD_MIN_INTERVAL_SECS,
    }
}

#[cfg(target_os = "android")]
const PLUGIN_IDENTIFIER: &str = "git.s00d.widgets";

#[cfg(target_os = "ios")]
tauri::ios_plugin_binding!(init_plugin_widgets);

pub fn init<R: Runtime>(
    app: &AppHandle<R>,
    api: PluginApi<R, Option<WidgetsPluginConfig>>,
) -> crate::Result<Widget<R>> {
    let cfg = api
        .config()
        .clone()
        .unwrap_or_default()
        .with_defaults(&app.config().identifier);
    let _ = validate_mobile_transport(&cfg)?;

    #[cfg(target_os = "android")]
    let handle = api.register_android_plugin(PLUGIN_IDENTIFIER, "WidgetBridgePlugin")?;
    #[cfg(target_os = "ios")]
    let handle = api.register_ios_plugin(init_plugin_widgets)?;

    Ok(Widget {
        app: app.clone(),
        handle,
        default_group: cfg.app_group.clone(),
        last_reload: Mutex::new(None),
        // A tap that launched the app is found before any command names a group (M4).
        known_groups: Mutex::new(crate::store::initial_groups(&cfg).into_iter().collect()),
        receipts: ReceiptStore::new(),
        trace: TraceStore::new(),
        listener_gate: crate::store::ListenerGate::new(
            crate::store::now_ms(),
            crate::store::ListenerGate::DEFAULT_FALLBACK_MS,
        ),
        fallback_drain_scheduled: std::sync::atomic::AtomicBool::new(false),
        held: Mutex::new(Vec::new()),
        lifecycle: crate::lifecycle::Tracker::new(app.path().app_data_dir().ok().as_deref()),
        images_lock: Mutex::new(()),
    })
}

/// A native secret store refusal: `unsupported` (e.g. a Keychain without the App Group
/// entitlement) keeps its kind; native messages never carry the value.
fn secret_error(e: tauri::plugin::mobile::PluginInvokeError) -> crate::Error {
    let text = e.to_string();
    if text.contains("unsupported") {
        crate::Error::Unsupported(text)
    } else {
        crate::Error::from(e)
    }
}

// ── Payloads ────────────────────────────────────────────────────────────────

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct SetItemPayload<'a> {
    key: &'a str,
    value: &'a str,
    group: &'a str,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct GetItemsPayload<'a> {
    key: &'a str,
    group: &'a str,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct RegisterPayload {
    widgets: Vec<String>,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct ReloadPayload<'a> {
    of_kind: &'a str,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct GroupPayload<'a> {
    group: &'a str,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct SetWidgetConfigPayload<'a> {
    config: &'a str,
    group: &'a str,
    widget_id: &'a str,
}

// ── Widget ──────────────────────────────────────────────────────────────────

pub struct Widget<R: Runtime> {
    app: AppHandle<R>,
    handle: tauri::plugin::PluginHandle<R>,
    /// `plugins.widgets.appGroup` (defaulted): the group commands use when they omit it.
    default_group: Option<String>,
    last_reload: Mutex<Option<Instant>>,
    known_groups: Mutex<HashSet<String>>,
    receipts: ReceiptStore,
    trace: TraceStore,
    /// Hold queued taps until JavaScript listens (see [`crate::store::ListenerGate`]).
    listener_gate: crate::store::ListenerGate,
    /// One delayed drain for the gate fallback.
    fallback_drain_scheduled: std::sync::atomic::AtomicBool,
    /// Envelopes the native queue handed over whose stream is not open yet (the native
    /// drain takes everything).
    held: Mutex<Vec<crate::WidgetActionEnvelope>>,
    /// Lifecycle listeners and the acked placement snapshot (ADR 0008 §2).
    lifecycle: crate::lifecycle::Tracker,
    /// One image store writer at a time (ADR 0008 §3).
    images_lock: Mutex<()>,
}

impl<R: Runtime> Widget<R> {
    /// The group commands use when they omit `group`: this app's `plugins.widgets.appGroup`
    /// (defaulted to `group.<identifier>`).
    pub fn default_group(&self) -> Option<&str> {
        self.default_group.as_deref()
    }

    /// Group for a command: the requested one (validated) or [`Self::default_group`].
    pub fn resolve_group(&self, requested: Option<&str>) -> crate::Result<String> {
        crate::group::resolve_group_with(requested, self.default_group())
    }

    /// Call native plugin method `method` with JSON `args` (ADR 0010 surfaces,
    /// `src/surfaces.rs`).
    pub(crate) fn run_native(&self, method: &str, args: Value) -> crate::Result<Value> {
        Ok(self.handle.run_mobile_plugin(method, args)?)
    }

    fn remember_group(&self, group: &str) {
        if group.is_empty() {
            return;
        }
        self.known_groups.lock().unwrap().insert(group.to_string());
    }

    /// Drain pending actions for all known groups and emit them: `widget-action`, or
    /// `widget-state-changed` for a `set` tap.
    pub fn drain_pending_actions_to_events(&self) {
        let now = crate::store::now_ms();
        if !self.listener_gate.any_open(now) {
            // Cold start: drain once when the fallback opens the gate, for apps that only
            // `listen("widget-action")` (onWidgetAction drains earlier by itself).
            if !self
                .fallback_drain_scheduled
                .swap(true, std::sync::atomic::Ordering::SeqCst)
            {
                let app = self.app.clone();
                let wait = self.listener_gate.remaining_ms(now);
                std::thread::spawn(move || {
                    std::thread::sleep(std::time::Duration::from_millis(wait + 10));
                    if let Some(w) = app.try_state::<Widget<R>>() {
                        w.inner().drain_pending_actions_to_events();
                    }
                });
            }
            return;
        }
        let groups: Vec<String> = self.known_groups.lock().unwrap().iter().cloned().collect();
        for group in groups {
            match self.poll_pending_actions(&group) {
                Ok(actions) => {
                    for action in actions {
                        match crate::store::state_event(&action) {
                            Some(ev) => {
                                let _ = self.app.emit("widget-state-changed", ev);
                            }
                            None => {
                                let _ = self.app.emit("widget-action", action);
                            }
                        }
                    }
                }
                Err(e) => {
                    log::debug!("poll_pending_actions({group}) failed: {e}");
                }
            }
        }
    }

    pub fn set_items(&self, key: &str, value: &str, group: &str) -> crate::Result<bool> {
        self.remember_group(group);
        self.handle
            .run_mobile_plugin("setItems", SetItemPayload { key, value, group })
            .map(|_: Value| true)
            .map_err(Into::into)
    }

    pub fn get_items(&self, key: &str, group: &str) -> crate::Result<Option<String>> {
        let res: Value = self
            .handle
            .run_mobile_plugin("getItems", GetItemsPayload { key, group })?;
        Ok(res
            .get("results")
            .and_then(|v| v.as_str())
            .map(|s| s.to_string()))
    }

    /// Register native widget provider ids.
    ///
    /// | Platform | Behaviour |
    /// |---|---|
    /// | Android | stores fully-qualified provider class names |
    /// | iOS / macOS | stores WidgetKit kind strings (advisory) |
    /// | Desktop | **no-op**, accepted for API symmetry |
    pub fn set_register_widget(&self, widgets: Vec<String>) -> crate::Result<bool> {
        if widgets.is_empty() {
            return Err(crate::Error::new(
                "set_register_widget: widgets must be a non-empty array",
            ));
        }
        self.handle
            .run_mobile_plugin("setRegisterWidget", RegisterPayload { widgets })
            .map(|_: Value| true)
            .map_err(Into::into)
    }

    pub fn reload_all_timelines(&self) -> crate::Result<bool> {
        self.handle
            .run_mobile_plugin("reloadAllTimelines", ())
            .map(|_: Value| true)
            .map_err(Into::into)
    }

    /// Rate-limited reload: skips the actual WidgetKit call if the last
    /// reload happened less than `reload_min_interval_secs()` ago.
    ///
    /// Never returns a silent “success” — callers must surface [`ReloadOutcome`].
    fn throttled_reload(&self) -> crate::Result<ReloadOutcome> {
        let min_interval = reload_min_interval_secs();
        if min_interval == 0 {
            return match self.reload_all_timelines() {
                Ok(_) => Ok(ReloadOutcome::Ok),
                Err(e) => Ok(ReloadOutcome::Failed {
                    error: e.to_string(),
                }),
            };
        }

        let last = self.last_reload.lock().unwrap();
        let now = Instant::now();
        if let Some(prev) = *last {
            let elapsed = now.duration_since(prev).as_secs();
            if elapsed < min_interval {
                return Ok(ReloadOutcome::Throttled {
                    remaining_secs: crate::apply::throttle_remaining_secs(elapsed, min_interval)
                        .unwrap_or(0),
                });
            }
        }
        drop(last);
        match self.reload_all_timelines() {
            Ok(_) => {
                *self.last_reload.lock().unwrap() = Some(now);
                Ok(ReloadOutcome::Ok)
            }
            Err(e) => Ok(ReloadOutcome::Failed {
                error: e.to_string(),
            }),
        }
    }

    pub fn reload_timelines(&self, of_kind: &str) -> crate::Result<bool> {
        self.handle
            .run_mobile_plugin("reloadTimelines", ReloadPayload { of_kind })
            .map(|_: Value| true)
            .map_err(Into::into)
    }

    /// Request that the OS show the "add widget" / pin UI.
    ///
    /// | Platform | Behaviour |
    /// |---|---|
    /// | Android | opens the pin-widget flow |
    /// | iOS / macOS | bridge call (may be a no-op on the OS side) |
    /// | Desktop | **error** — use `create_widget_window` instead |
    pub fn request_widget(&self) -> crate::Result<bool> {
        self.handle
            .run_mobile_plugin("requestWidget", ())
            .map(|_: Value| true)
            .map_err(Into::into)
    }

    pub fn create_widget_window(&self, _cfg: WidgetWindowConfig) -> crate::Result<bool> {
        Err(crate::Error::Unsupported(
            "Webview widgets are desktop only".into(),
        ))
    }

    pub fn close_widget_window(&self, _label: &str) -> crate::Result<bool> {
        Err(crate::Error::Unsupported(
            "Webview widgets are desktop only".into(),
        ))
    }

    /// Load a [`WidgetConfig`] JSON file from disk, then apply it like [`Self::set_widget_config`].
    pub fn set_widget_config_from_path(
        &self,
        path: impl AsRef<std::path::Path>,
        group: &str,
        widget_id: &str,
        skip_reload: bool,
    ) -> crate::Result<ApplyOutcome> {
        if widget_id.is_empty() {
            return Err(crate::Error::new("widget_id must not be empty"));
        }
        let path = path.as_ref();
        let path_str = path
            .to_str()
            .ok_or_else(|| crate::Error::new(format!("invalid UTF-8 path: {}", path.display())))?;
        let config = crate::commands::load_widget_config_from_path(path_str)?;
        self.set_widget_config(&config, group, widget_id, skip_reload)
    }

    pub fn set_widget_config(
        &self,
        config: &WidgetConfig,
        group: &str,
        widget_id: &str,
        skip_reload: bool,
    ) -> crate::Result<ApplyOutcome> {
        if widget_id.is_empty() {
            return Err(crate::Error::new("widget_id must not be empty"));
        }
        crate::normalize::check_secret_refs(config)?;
        self.remember_group(group);

        let mut config =
            crate::normalize::normalize(config, crate::capabilities::WidgetPlatform::current())
                .config;
        crate::image_prefetch::prefetch_remote_images(&mut config);

        let json = serde_json::to_string(&config)
            .map_err(|e| crate::Error::new(format!("serialize config: {e}")))?;
        let hash = config_content_hash(&json);
        let key = config_key(widget_id);

        let existing = self.get_items(&key, group)?;
        let changed = existing.as_deref() != Some(json.as_str());

        if !changed {
            let outcome = ApplyOutcome::unchanged(hash);
            self.trace.push(TraceEvent::ConfigSet {
                widget_id: widget_id.into(),
                nonce: 0,
                bytes: json.len(),
                changed: false,
                skip: Some(crate::apply::SkipReason::Unchanged { hash }),
            });
            self.trace.push(TraceEvent::Reload {
                performed: false,
                reason: outcome.reload.clone(),
            });
            return Ok(outcome);
        }

        crate::capabilities::log_capabilities(&config);

        // Prefer native setWidgetConfig (Android image preprocess + Glance sync).
        // Falls back to set_items with config:{widgetId} key.
        let t0 = Instant::now();
        let native_ok: Result<Value, _> = self.handle.run_mobile_plugin(
            "setWidgetConfig",
            SetWidgetConfigPayload {
                config: &json,
                group,
                widget_id,
            },
        );
        let write_ms = t0.elapsed().as_millis() as u32;

        let transports: Vec<String> = match &native_ok {
            Ok(_) => vec!["native".into()],
            Err(_) => {
                self.set_items(&key, &json, group)?;
                vec!["items".into()]
            }
        };
        for name in &transports {
            self.trace.push(TraceEvent::Write {
                transport: name.clone(),
                ok: true,
                duration_ms: write_ms,
                error: None,
            });
        }

        let reload = if skip_reload {
            ReloadOutcome::Skipped {
                why: "skip_reload".into(),
            }
        } else {
            self.throttled_reload()?
        };

        self.trace.push(TraceEvent::ConfigSet {
            widget_id: widget_id.into(),
            nonce: 0,
            bytes: json.len(),
            changed: true,
            skip: None,
        });
        self.trace.push(TraceEvent::Reload {
            performed: matches!(reload, ReloadOutcome::Ok),
            reason: reload.clone(),
        });

        // Android answers whether the picker previews were republished (ADR 0008 §6).
        let preview_published = native_ok
            .as_ref()
            .ok()
            .and_then(|v| v.get("previewPublished"))
            .and_then(Value::as_bool)
            .unwrap_or(false);
        Ok(ApplyOutcome {
            written: true,
            reload,
            transports,
            skip: None,
            preview_published,
        })
    }

    pub fn get_widget_config(
        &self,
        group: &str,
        widget_id: &str,
    ) -> crate::Result<Option<WidgetConfig>> {
        if widget_id.is_empty() {
            return Err(crate::Error::new("widget_id must not be empty"));
        }
        // Try native getWidgetConfig first (Android), then key lookup.
        #[derive(Serialize)]
        #[serde(rename_all = "camelCase")]
        struct GetCfg<'a> {
            group: &'a str,
            widget_id: &'a str,
        }
        if let Ok(res) = self
            .handle
            .run_mobile_plugin::<Value>("getWidgetConfig", GetCfg { group, widget_id })
        {
            if let Some(s) = res.get("results").and_then(|v| v.as_str()) {
                let config: WidgetConfig = serde_json::from_str(s)
                    .map_err(|e| crate::Error::new(format!("parse config: {e}")))?;
                return Ok(Some(config));
            }
            if res.get("results").map(|v| v.is_null()).unwrap_or(false) {
                return Ok(None);
            }
        }

        match self.get_items(&config_key(widget_id), group)? {
            Some(json) => {
                let config: WidgetConfig = serde_json::from_str(&json)
                    .map_err(|e| crate::Error::new(format!("parse config: {e}")))?;
                Ok(Some(config))
            }
            None => Ok(None),
        }
    }

    /// Native list: Android `AppWidgetManager` ids, iOS `WidgetCenter` configurations
    /// (instance = Edit Widget choice); merged with recent render receipts.
    pub fn get_active_widgets(
        &self,
        group: &str,
    ) -> crate::Result<Vec<crate::store::ActiveWidget>> {
        let (live, exact) = self.native_active(group)?;
        let seen = crate::store::active_from_receipts(
            &self.get_widget_diagnostics(group).unwrap_or_default(),
            crate::store::now_ms(),
            crate::store::ACTIVE_RECEIPT_MAX_AGE_MS,
        );
        Ok(crate::store::merge_native_active(live, seen, exact))
    }

    /// The native placement list (each entry with its `placement` id) and whether it names
    /// every instance (Android) or only kinds (iOS).
    fn native_active(&self, group: &str) -> crate::Result<(Vec<crate::store::ActiveWidget>, bool)> {
        #[derive(Serialize)]
        struct G<'a> {
            group: &'a str,
        }
        let res: Value = self
            .handle
            .run_mobile_plugin("getActiveWidgets", G { group })?;
        let live: Vec<crate::store::ActiveWidget> =
            serde_json::from_value(res.get("widgets").cloned().unwrap_or(Value::Array(vec![])))?;
        let exact = res
            .get("exactInstances")
            .and_then(Value::as_bool)
            .unwrap_or(true);
        Ok((live, exact))
    }

    /// `sync_widget_lifecycle`: count / uncount a listener of `group`, then (unless it was
    /// a removal) emit the changes since the acked snapshot (ADR 0008 §2). Events emitted.
    pub fn sync_lifecycle(
        &self,
        group: &str,
        change: Option<(crate::lifecycle::ListenerChange, &str)>,
    ) -> crate::Result<usize> {
        use crate::lifecycle::ListenerChange;
        let change = change.map(|(c, webview)| {
            self.lifecycle.listen(group, webview, c);
            c
        });
        if change == Some(ListenerChange::Remove) {
            return Ok(0);
        }
        self.lifecycle.sync(
            group,
            || Ok(self.native_active(group)?.0),
            |e| {
                let _ = self
                    .app
                    .emit(crate::lifecycle::EVENT, crate::lifecycle::payload(group, e));
            },
        )
    }

    /// The image store of `group` (ADR 0008 §3) in the folder the native side names: the App
    /// Group container (iOS), `filesDir/widget-images` (Android).
    fn image_store(&self, group: &str) -> crate::Result<crate::images::ImageStore> {
        #[derive(serde::Deserialize)]
        struct Dir {
            path: Option<String>,
        }
        let dir: Dir = self
            .handle
            .run_mobile_plugin("imageStoreDir", GroupPayload { group })?;
        let path = dir.path.ok_or_else(|| {
            crate::Error::Unsupported(format!(
                "no shared container for the image store of {group}: enable the App Group \
                 on the app and the widget extension"
            ))
        })?;
        Ok(crate::images::ImageStore::new(
            path,
            crate::images::MAX_TOTAL_BYTES,
        ))
    }

    /// `preload_images`: store each image under its key ([`crate::images::ImageStore::preload`]).
    pub fn preload_images(
        &self,
        group: &str,
        items: &[crate::images::ImageItem],
    ) -> crate::Result<Vec<crate::images::Preloaded>> {
        let _one = self.images_lock.lock().unwrap_or_else(|e| e.into_inner());
        let store = self.image_store(group)?;
        #[cfg(target_os = "android")]
        return store.preload(items, &|url, max| self.android_fetch(url, max));
        #[cfg(target_os = "ios")]
        return store.preload(items, &crate::images::http_fetch);
    }

    /// Android has no Rust HTTP client: the plugin downloads (`fetchImage`) and answers base64.
    #[cfg(target_os = "android")]
    fn android_fetch(&self, url: &str, max: u64) -> Result<Vec<u8>, crate::images::ImageError> {
        use crate::images::ImageError;
        use base64::Engine as _;
        #[derive(Serialize)]
        #[serde(rename_all = "camelCase")]
        struct Fetch<'a> {
            url: &'a str,
            max_bytes: u64,
        }
        #[derive(serde::Deserialize)]
        struct Fetched {
            data: Option<String>,
            error: Option<String>,
        }
        let r: Fetched = self
            .handle
            .run_mobile_plugin(
                "fetchImage",
                Fetch {
                    url,
                    max_bytes: max,
                },
            )
            .map_err(|_| ImageError::FetchFailed)?;
        match (r.data, r.error.as_deref()) {
            (Some(d), _) => base64::engine::general_purpose::STANDARD
                .decode(d)
                .map_err(|_| ImageError::FetchFailed),
            (None, Some("too-large")) => Err(ImageError::TooLarge),
            (None, Some("invalid-source")) => Err(ImageError::InvalidSource),
            (None, Some("not-an-image")) => Err(ImageError::NotAnImage),
            _ => Err(ImageError::FetchFailed),
        }
    }

    /// `clear_images`: delete `keys` (all when `None`); how many files went.
    pub fn clear_images(&self, group: &str, keys: Option<&[String]>) -> crate::Result<usize> {
        let _one = self.images_lock.lock().unwrap_or_else(|e| e.into_inner());
        self.image_store(group)?.clear(keys)
    }

    /// Store a widget secret natively (ADR 0008 §4): iOS Keychain (App Group access
    /// group), Android Keystore AES-GCM. The value is never logged or traced.
    pub fn set_widget_secret(&self, group: &str, name: &str, value: &str) -> crate::Result<()> {
        #[derive(Serialize)]
        struct P<'a> {
            group: &'a str,
            name: &'a str,
            value: &'a str,
        }
        crate::secrets::validate_name(name)?;
        crate::secrets::validate_value(value)?;
        self.handle
            .run_mobile_plugin::<Value>("setWidgetSecret", P { group, name, value })
            .map(|_| ())
            .map_err(secret_error)
    }

    /// Delete a widget secret; `true` when one was stored.
    pub fn delete_widget_secret(&self, group: &str, name: &str) -> crate::Result<bool> {
        #[derive(Serialize)]
        struct P<'a> {
            group: &'a str,
            name: &'a str,
        }
        crate::secrets::validate_name(name)?;
        let res: Value = self
            .handle
            .run_mobile_plugin("deleteWidgetSecret", P { group, name })
            .map_err(secret_error)?;
        Ok(res.get("deleted").and_then(Value::as_bool).unwrap_or(false))
    }

    /// Native widgets refresh from their own tap (an AppIntent, a Glance callback).
    pub fn refresh_widget_source(
        &self,
        _group: &str,
        _widget_id: &str,
        _instance: Option<&str>,
    ) -> crate::Result<&'static str> {
        Err(crate::Error::unsupported("refresh_widget_source"))
    }

    /// The image store changed: unless `skip_reload`, every widget reloads (like `setWidgetData`).
    pub fn images_changed(&self, _group: &str, skip_reload: bool) -> crate::Result<()> {
        if !skip_reload {
            self.reload_all_timelines()?;
        }
        Ok(())
    }

    /// The page of webview `label` went away (reload, navigation, destroyed): its lifecycle
    /// listeners are dropped even if it never unlistened. Called by the plugin's page-load
    /// and window-destroyed hooks.
    pub fn forget_lifecycle_listeners(&self, label: &str) {
        self.lifecycle.forget_webview(label);
    }

    /// Sync every group a lifecycle listener asked for (app start / resume); failures are
    /// logged.
    pub fn sync_lifecycle_all(&self) {
        for group in self.lifecycle.listened_groups() {
            if let Err(e) = self.sync_lifecycle(&group, None) {
                log::debug!("widgets: lifecycle sync of {group}: {e}");
            }
        }
    }

    /// JavaScript listens to `stream`: its queued envelopes may be emitted from now on.
    pub fn mark_stream_ready(&self, stream: crate::store::Stream) {
        self.listener_gate.open_stream(stream);
    }

    /// JavaScript drains the queue itself: queued taps may be emitted from now on.
    pub fn mark_listener_ready(&self) {
        self.listener_gate.open();
    }

    /// Native widgets re-read data on reload; nothing to rebuild host-side.
    pub fn data_changed(&self, _group: &str, _widget_id: &str, _instance: Option<&str>) {}

    /// Native `setWidgetState {group, widgetId, instance, patch}`: apply the patch to
    /// `state:{widgetId}[#instance]` with the `set` operators (`patch: null` clears the
    /// layer) and resolve `{state}` with the placement's merged state.
    pub fn set_widget_state(
        &self,
        group: &str,
        widget_id: &str,
        instance: Option<&str>,
        patch: &Value,
    ) -> crate::Result<Option<Value>> {
        let res: Value = self.handle.run_mobile_plugin(
            "setWidgetState",
            StatePayload {
                group,
                widget_id,
                instance,
                patch: Some(patch),
            },
        )?;
        Ok(res.get("state").cloned().filter(Value::is_object))
    }

    /// Native `getWidgetState {group, widgetId, instance}` → `{state}` (merged state).
    pub fn get_widget_state(
        &self,
        group: &str,
        widget_id: &str,
        instance: Option<&str>,
    ) -> crate::Result<Option<Value>> {
        let res: Value = self.handle.run_mobile_plugin(
            "getWidgetState",
            StatePayload {
                group,
                widget_id,
                instance,
                patch: None,
            },
        )?;
        Ok(res.get("state").cloned().filter(Value::is_object))
    }

    pub fn start_activity(
        &self,
        content: crate::models::ActivityContent,
        group: &str,
    ) -> crate::Result<crate::models::ActivityHandle> {
        let res: Value = self.handle.run_mobile_plugin(
            "startActivity",
            ActivityPayload::new(&content, group, "start", &self.trace)?,
        )?;
        Ok(serde_json::from_value(res)?)
    }

    pub fn update_activity(
        &self,
        content: crate::models::ActivityContent,
        group: &str,
    ) -> crate::Result<bool> {
        self.handle
            .run_mobile_plugin(
                "updateActivity",
                ActivityPayload::new(&content, group, "update", &self.trace)?,
            )
            // `applied: false`: dropped as older than the last update (`timestamp`).
            .map(|res: Value| res.get("applied").and_then(Value::as_bool).unwrap_or(true))
            .map_err(Into::into)
    }

    pub fn end_activity(&self, id: &str, dismiss_after_ms: Option<u64>) -> crate::Result<bool> {
        self.end_activity_with(id, dismiss_after_ms, None, None)
    }

    /// Native `endActivity {id, dismissAfterMs, content?, dismissalPolicy?}`: `content` is
    /// the final state, `dismissalPolicy` `default` | `immediate` (`dismissAfterMs` wins).
    pub fn end_activity_with(
        &self,
        id: &str,
        dismiss_after_ms: Option<u64>,
        content: Option<&crate::models::ActivityContent>,
        dismissal_policy: Option<&str>,
    ) -> crate::Result<bool> {
        #[derive(Serialize)]
        #[serde(rename_all = "camelCase")]
        struct E<'a> {
            id: &'a str,
            dismiss_after_ms: Option<u64>,
            #[serde(skip_serializing_if = "Option::is_none")]
            content: Option<&'a crate::models::ActivityContent>,
            #[serde(skip_serializing_if = "Option::is_none")]
            dismissal_policy: Option<&'a str>,
            /// The final content's state ([`ActivityPayload::state`]).
            #[serde(skip_serializing_if = "Option::is_none")]
            state: Option<String>,
        }
        let state = match content {
            Some(c) => Some(ActivityPayload::new(c, "", "end", &self.trace)?.state),
            None => None,
        };
        let res: Value = self.handle.run_mobile_plugin(
            "endActivity",
            E {
                id,
                dismiss_after_ms,
                content,
                dismissal_policy,
                state,
            },
        )?;
        Ok(res.get("ended").and_then(Value::as_bool).unwrap_or(true))
    }

    /// Native `getWidgetPushToken {group}` → `{token}` (WidgetKit push token, iOS 26+).
    pub fn widget_push_token(&self, group: &str) -> crate::Result<Option<String>> {
        let res: Value = self
            .handle
            .run_mobile_plugin("getWidgetPushToken", GroupPayload { group })?;
        Ok(res.get("token").and_then(Value::as_str).map(str::to_string))
    }

    /// iOS 17.2+: ActivityKit push-to-start token. Android has no equivalent (`None`).
    pub fn activity_push_to_start_token(&self) -> crate::Result<Option<String>> {
        #[cfg(target_os = "ios")]
        {
            let res: Value = self.handle.run_mobile_plugin("getPushToStartToken", ())?;
            Ok(res.get("token").and_then(Value::as_str).map(String::from))
        }
        #[cfg(not(target_os = "ios"))]
        Ok(None)
    }

    /// iOS: the last push token of the running activity `id`. Android has none (`None`).
    pub fn activity_push_token(&self, id: &str) -> crate::Result<Option<String>> {
        #[cfg(target_os = "ios")]
        {
            #[derive(Serialize)]
            struct Id<'a> {
                id: &'a str,
            }
            let res: Value = self
                .handle
                .run_mobile_plugin("getActivityPushToken", Id { id })?;
            Ok(res.get("token").and_then(Value::as_str).map(String::from))
        }
        #[cfg(not(target_os = "ios"))]
        {
            let _ = id;
            Ok(None)
        }
    }

    /// Android 16+ Live Updates promotion check; `true` on iOS (no such gate).
    pub fn can_promote_activities(&self) -> crate::Result<bool> {
        #[cfg(target_os = "android")]
        {
            let res: Value = self
                .handle
                .run_mobile_plugin("canPostPromotedNotifications", ())?;
            Ok(res.get("results").and_then(Value::as_bool).unwrap_or(true))
        }
        #[cfg(not(target_os = "android"))]
        Ok(true)
    }

    /// Android: opens the promotion settings screen; `false` on iOS.
    pub fn open_activity_promotion_settings(&self) -> crate::Result<bool> {
        #[cfg(target_os = "android")]
        {
            let res: Value = self.handle.run_mobile_plugin("openPromotionSettings", ())?;
            Ok(res.get("results").and_then(Value::as_bool).unwrap_or(false))
        }
        #[cfg(not(target_os = "android"))]
        Ok(false)
    }

    pub fn list_activities(&self) -> crate::Result<Vec<String>> {
        let res: Value = self.handle.run_mobile_plugin("listActivities", ())?;
        Ok(serde_json::from_value(
            res.get("ids").cloned().unwrap_or(Value::Array(vec![])),
        )?)
    }

    /// Take the native queue of `group` and return the envelopes whose stream is open (see
    /// [`crate::store::ListenerGate`]); the rest wait in memory for their stream.
    pub fn poll_pending_actions(
        &self,
        group: &str,
    ) -> crate::Result<Vec<crate::WidgetActionEnvelope>> {
        self.remember_group(group);
        let res: Value = self
            .handle
            .run_mobile_plugin("pollPendingActions", GroupPayload { group })?;
        let arr = res
            .get("results")
            .and_then(|v| v.as_array())
            .cloned()
            .unwrap_or_default();
        let mut held = self.held.lock().unwrap();
        for item in arr {
            match serde_json::from_value::<crate::WidgetActionEnvelope>(item) {
                Ok(env) => held.push(env),
                Err(e) => {
                    log::warn!("poll_pending_actions: skip malformed envelope: {e}");
                }
            }
        }
        let now = crate::store::now_ms();
        let (out, rest): (Vec<_>, Vec<_>) = held.drain(..).partition(|e| {
            self.listener_gate
                .stream_open(crate::store::Stream::of(e), now)
        });
        *held = rest;
        Ok(out)
    }

    pub fn report_receipt(&self, receipt: WidgetRenderReceipt) -> crate::Result<bool> {
        self.remember_group(&receipt.group);
        let trigger = receipt.trigger.clone().unwrap_or_else(|| "timeline".into());
        self.trace.push(TraceEvent::Render {
            instance: receipt.instance.clone(),
            nonce: receipt.nonce,
            source: receipt.source.clone(),
            trigger,
            lag_ms: 0,
            skipped: receipt.skipped.clone(),
        });
        self.receipts.upsert(receipt.clone());
        #[derive(Serialize)]
        #[serde(rename_all = "camelCase")]
        struct Payload {
            receipt_json: String,
        }
        let receipt_json =
            serde_json::to_string(&receipt).map_err(|e| crate::Error::new(e.to_string()))?;
        let _: Result<Value, _> = self
            .handle
            .run_mobile_plugin("reportReceipt", Payload { receipt_json });
        Ok(true)
    }

    pub fn get_widget_diagnostics(&self, group: &str) -> crate::Result<Vec<WidgetRenderReceipt>> {
        self.remember_group(group);
        #[derive(Serialize)]
        struct Group<'a> {
            group: &'a str,
        }
        if let Ok(res) = self
            .handle
            .run_mobile_plugin::<Value>("getWidgetDiagnostics", Group { group })
        {
            if let Some(arr) = res.get("results").and_then(|v| v.as_array()) {
                let mut out = Vec::new();
                for item in arr {
                    if let Ok(r) = serde_json::from_value::<WidgetRenderReceipt>(item.clone()) {
                        self.receipts.upsert(r.clone());
                        out.push(r);
                    }
                }
                if !out.is_empty() {
                    return Ok(out);
                }
            }
        }
        Ok(self.receipts.list(group))
    }

    pub fn get_widget_trace(
        &self,
        group: &str,
        since_ms: Option<u64>,
    ) -> crate::Result<WidgetTrace> {
        Ok(WidgetTrace {
            enabled: crate::trace::trace_enabled(),
            events: self.trace.list_since(since_ms),
            receipts: self.receipts.history(group),
        })
    }

    pub fn flush_widget_trace(&self) -> crate::Result<bool> {
        // Mobile: memory-only unless host later adds a shared file path.
        Ok(true)
    }
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct StatePayload<'a> {
    group: &'a str,
    widget_id: &'a str,
    instance: Option<&'a str>,
    #[serde(skip_serializing_if = "Option::is_none")]
    patch: Option<&'a Value>,
}

#[derive(Serialize)]
struct ActivityPayload<'a> {
    content: &'a crate::models::ActivityContent,
    group: &'a str,
    /// The content state iOS stores as `ContentState.json` (compact over the threshold,
    /// ADR 0008 §7): encoded here so the bytes `validate` measured are the bytes sent.
    state: String,
}

impl<'a> ActivityPayload<'a> {
    fn new(
        content: &'a crate::models::ActivityContent,
        group: &'a str,
        event: &str,
        trace: &TraceStore,
    ) -> crate::Result<Self> {
        let state = content.content_state_json()?;
        trace.push(TraceEvent::activity(&content.id, event, &state));
        Ok(Self {
            content,
            group,
            state,
        })
    }
}
