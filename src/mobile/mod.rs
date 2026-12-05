//! Mobile host (iOS, Android): the native store and native surfaces behind the plugin
//! bridge. The [`Widget`] struct is a set of owners (ADR 0012 §1).

use serde::Serialize;
use serde_json::Value;
use std::sync::Mutex;
use tauri::{plugin::PluginApi, AppHandle, Manager, Runtime};

use crate::config::WidgetsPluginConfig;
use crate::models::WidgetWindowConfig;
use crate::receipt::ReceiptStore;
use crate::trace::{TraceEvent, TraceStore};
use crate::transport::validate_mobile_transport;

mod delivery;
pub(crate) mod store;
mod write;

pub fn init<R: Runtime>(
    app: &AppHandle<R>,
    api: PluginApi<R, Option<WidgetsPluginConfig>>,
    time: crate::clock::Time,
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

    let sched = crate::schedule::Scheduler::new(time.clock.clone(), time.mode);
    sched.start(app);
    Ok(Widget {
        app: app.clone(),
        handle,
        default_group: cfg.app_group.clone(),
        store: store::Store::new(&cfg),
        receipts: ReceiptStore::new(),
        trace: TraceStore::new(),
        gate: crate::store::ListenerGate::new(
            time.clock.mono_ms(),
            crate::store::ListenerGate::DEFAULT_FALLBACK_MS,
        ),
        lifecycle: crate::lifecycle::Tracker::new(app.path().app_data_dir().ok().as_deref()),
        images_lock: Mutex::new(()),
        clock: time.clock,
        sched,
        outbox: crate::outbox::Outbox::default(),
        applied_configs: Default::default(),
    })
}

pub struct Widget<R: Runtime> {
    app: AppHandle<R>,
    handle: tauri::plugin::PluginHandle<R>,
    /// `plugins.widgets.appGroup` (defaulted): the group commands use when they omit it.
    default_group: Option<String>,
    /// Known groups and the reload throttle (`mobile/store.rs`).
    store: store::Store,
    receipts: ReceiptStore,
    trace: TraceStore,
    /// Hold queued taps until JavaScript listens (see [`crate::store::ListenerGate`]).
    gate: crate::store::ListenerGate,
    /// Lifecycle listeners and the acked placement snapshot (ADR 0008 §2).
    lifecycle: crate::lifecycle::Tracker,
    /// One image store writer at a time (ADR 0008 §3).
    images_lock: Mutex<()>,
    /// The app's clock (ADR 0012 §3).
    clock: std::sync::Arc<dyn crate::clock::Clock>,
    /// The app's timers (ADR 0012 §3).
    pub(crate) sched: crate::schedule::Scheduler<R>,
    /// Ordered event delivery (`outbox.rs`).
    outbox: crate::outbox::Outbox,
    /// The config each widget last stored (`write.rs`).
    applied_configs: crate::write::AppliedConfigs,
}

#[cfg(target_os = "android")]
const PLUGIN_IDENTIFIER: &str = "git.s00d.widgets";

#[cfg(target_os = "ios")]
tauri::ios_plugin_binding!(init_plugin_widgets);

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

    /// Native list: Android `AppWidgetManager` ids, iOS `WidgetCenter` configurations
    /// (instance = Edit Widget choice); merged with recent render receipts.
    pub fn get_active_widgets(
        &self,
        group: &str,
    ) -> crate::Result<Vec<crate::store::ActiveWidget>> {
        let (live, exact) = self.native_active(group)?;
        let seen = crate::store::active_from_receipts(
            &self.get_widget_diagnostics(group).unwrap_or_default(),
            self.now_ms(),
            crate::store::ACTIVE_RECEIPT_MAX_AGE_MS,
        );
        Ok(crate::store::merge_native_active(live, seen, exact))
    }

    /// The native placement list (each entry with its `placement` id) and whether it names
    /// every instance (Android) or only kinds (iOS).
    pub(crate) fn native_active(
        &self,
        group: &str,
    ) -> crate::Result<(Vec<crate::store::ActiveWidget>, bool)> {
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

    /// The image store of `group` (ADR 0008 §3) in the folder the native side names: the App
    /// Group container (iOS), `filesDir/widget-images` (Android).
    pub(crate) fn image_store(&self, group: &str) -> crate::Result<crate::images::ImageStore> {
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
    pub(crate) fn android_fetch(
        &self,
        url: &str,
        max: u64,
    ) -> Result<Vec<u8>, crate::images::ImageError> {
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
            .map_err(crate::Error::from)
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
            .map_err(crate::Error::from)?;
        Ok(res.get("deleted").and_then(Value::as_bool).unwrap_or(false))
    }

    /// The refresh tap's path (one-minute throttle) for one placement or every placement of
    /// the widget: Android queues the WorkManager fetch, iOS makes the extension's cached
    /// response due and reloads the timelines.
    pub fn refresh_widget_source(
        &self,
        group: &str,
        widget_id: &str,
        instance: Option<&str>,
    ) -> crate::Result<&'static str> {
        let res: Value = self.handle.run_mobile_plugin(
            "refreshWidgetSource",
            StatePayload {
                group,
                widget_id,
                instance,
                patch: None,
            },
        )?;
        let wire = res
            .get("outcome")
            .and_then(Value::as_str)
            .unwrap_or_default();
        crate::codegen::limits::source_status(wire).ok_or_else(|| {
            crate::Error::new(format!("refreshWidgetSource: unknown outcome {wire:?}"))
        })
    }

    /// The image store changed: unless `skip_reload`, every widget reloads (like `setWidgetData`).
    pub fn images_changed(&self, _group: &str, skip_reload: bool) -> crate::Result<()> {
        if !skip_reload {
            crate::write::reload_after_write(self);
        }
        Ok(())
    }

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

    /// May activities show? Android 13+: POST_NOTIFICATIONS (`request` shows the system prompt);
    /// iOS: Live Activities allowed in Settings (no prompt exists, `request` only reads it).
    pub fn activity_permission(
        &self,
        request: bool,
    ) -> crate::Result<tauri::plugin::PermissionState> {
        #[cfg(target_os = "android")]
        {
            #[derive(serde::Serialize)]
            struct Req {
                permissions: [&'static str; 1],
            }
            #[derive(serde::Deserialize)]
            #[serde(rename_all = "camelCase")]
            struct Res {
                post_notification: tauri::plugin::PermissionState,
            }
            let res: Res = if request {
                self.handle.run_mobile_plugin(
                    "requestPermissions",
                    Req {
                        permissions: ["postNotification"],
                    },
                )?
            } else {
                self.handle.run_mobile_plugin("checkPermissions", ())?
            };
            Ok(res.post_notification)
        }
        #[cfg(not(target_os = "android"))]
        {
            let _ = request;
            #[derive(serde::Deserialize)]
            struct Res {
                state: tauri::plugin::PermissionState,
            }
            let res: Res = self.handle.run_mobile_plugin("activityPermission", ())?;
            Ok(res.state)
        }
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
}
