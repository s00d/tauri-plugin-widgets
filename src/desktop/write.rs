//! Config writes of the desktop host and its port-surface effects (ADR 0012 §2). The write
//! itself is the shared core, [`crate::write`].

use tauri::Runtime;

use super::Widget;
use crate::apply::ApplyOutcome;
use crate::error::Error;
use crate::models::WidgetConfig;
use crate::outbox::Outgoing;
use crate::store::config_key;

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
            return Err(Error::new("widget_id must not be empty"));
        }
        let path = path.as_ref();
        let path_str = path
            .to_str()
            .ok_or_else(|| Error::new(format!("invalid UTF-8 path: {}", path.display())))?;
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
            return Err(Error::new("widget_id must not be empty"));
        }
        let raw = self.get_items(&config_key(widget_id), group)?;
        match raw {
            Some(json) => {
                let config: WidgetConfig = serde_json::from_str(&json)
                    .map_err(|e| Error::new(format!("parse config: {e}")))?;
                Ok(Some(config))
            }
            None => Ok(None),
        }
    }
}

// ---- port surface (ADR 0012 §2) ---------------------------------------------------------

impl<R: Runtime> Widget<R> {
    /// Store a config's JSON (`store_config`); the desktop publishes no previews.
    pub(crate) fn write_config(
        &self,
        group: &str,
        scoped_id: &str,
        json: &str,
    ) -> crate::Result<crate::write::Stored> {
        Ok(crate::write::Stored {
            transports: self.store_config(group, scoped_id, json)?,
            preview_published: false,
        })
    }

    /// After a config write (or an unchanged one): the open windows get the config
    /// (`widget-config-push`, after the store write, ADR 0011 I7); a changed one also
    /// refetches its sources, rebuilds its Widgets Board card and starts the tap poller.
    pub(crate) fn config_written(
        &self,
        group: &str,
        scoped_id: &str,
        cfg: &serde_json::Value,
        changed: bool,
    ) {
        self.send([Outgoing::new(
            "widget-config-push",
            serde_json::json!({
                "group": group,
                "widgetId": scoped_id,
                "config": cfg,
            }),
        )]);
        self.maybe_flush_trace();
        if !changed {
            return;
        }
        self.source_config_changed(group, scoped_id);
        #[cfg(target_os = "windows")]
        if let Ok(config) = serde_json::from_value::<crate::models::WidgetConfig>(cfg.clone()) {
            if let Err(e) = self.write_board_card(&config, group, scoped_id) {
                log::warn!("widgets: board card of {scoped_id}: {e}");
            }
        }
        #[cfg(any(target_os = "macos", target_os = "windows"))]
        self.ensure_action_poller();
    }

    /// After a data write (or an unchanged one): what the host renders itself is rebuilt
    /// and the open windows get the data (`widget-data-push`).
    pub(crate) fn data_written(
        &self,
        group: &str,
        widget_id: &str,
        instance: Option<&str>,
        data: &serde_json::Value,
    ) {
        self.data_changed(group, widget_id, instance);
        self.send([Outgoing::new(
            "widget-data-push",
            serde_json::json!({
                "group": group,
                "widgetId": widget_id,
                "instance": instance,
                "data": data,
            }),
        )]);
    }

    pub(crate) fn trace(&self) -> &crate::trace::TraceStore {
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
