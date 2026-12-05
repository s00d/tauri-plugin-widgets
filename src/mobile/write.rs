//! Config writes of the mobile host and its port-surface effects (ADR 0012 §2). The write
//! itself is the shared core, [`crate::write`].

use serde::Serialize;
use serde_json::Value;
use tauri::Runtime;

use super::{SetWidgetConfigPayload, Widget};
use crate::apply::ApplyOutcome;
use crate::models::WidgetConfig;
use crate::store::config_key;
use crate::trace::TraceStore;

impl<R: Runtime> Widget<R> {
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
        crate::write::set_widget_config(
            self,
            crate::write::ConfigWrite {
                group,
                scoped_id: widget_id,
                config,
                sent: None,
                skip_reload,
            },
        )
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

    /// Native widgets re-read data on reload; nothing to rebuild host-side.
    pub fn data_changed(&self, _group: &str, _widget_id: &str, _instance: Option<&str>) {}
}

// ---- port surface (ADR 0012 §2) ---------------------------------------------------------

impl<R: Runtime> Widget<R> {
    /// Store a config's JSON (`store_config`): the native `setWidgetConfig` (Android image
    /// preprocessing + Glance sync, picker previews). Its error is the write's error: no
    /// fallback to `setItems` (structure #15).
    pub(crate) fn write_config(
        &self,
        group: &str,
        scoped_id: &str,
        json: &str,
    ) -> crate::Result<crate::write::Stored> {
        let res: Value = self.handle.run_mobile_plugin(
            "setWidgetConfig",
            SetWidgetConfigPayload {
                config: json,
                group,
                widget_id: scoped_id,
            },
        )?;
        // Android answers whether the picker previews were republished (ADR 0008 §6).
        Ok(crate::write::Stored {
            transports: vec!["native".into()],
            preview_published: res
                .get("previewPublished")
                .and_then(Value::as_bool)
                .unwrap_or(false),
        })
    }

    /// After a config write: nothing host-side (previews are published natively).
    pub(crate) fn config_written(
        &self,
        _group: &str,
        _scoped_id: &str,
        _cfg: &Value,
        _changed: bool,
    ) {
    }

    /// After a data write: native widgets re-read data on reload.
    pub(crate) fn data_written(
        &self,
        group: &str,
        widget_id: &str,
        instance: Option<&str>,
        _data: &Value,
    ) {
        self.data_changed(group, widget_id, instance);
    }

    pub(crate) fn trace(&self) -> &TraceStore {
        &self.trace
    }

    /// Configs this process stored ([`crate::write::AppliedConfigs`]).
    pub(crate) fn applied_configs(&self) -> &crate::write::AppliedConfigs {
        &self.applied_configs
    }

    pub(crate) fn now_ms(&self) -> u64 {
        self.clock.now_ms()
    }

    /// Monotonic ms: deadlines and elapsed times (ADR 0012 §3); `now_ms` only stamps.
    pub(crate) fn mono_ms(&self) -> u64 {
        self.clock.mono_ms()
    }
}
