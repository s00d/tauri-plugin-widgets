//! Config writes of the desktop host and its port-surface effects (ADR 0012 §2).

use tauri::{Emitter, Runtime};

use super::Widget;
use crate::apply::{config_content_hash, ApplyOutcome, ReloadOutcome, SkipReason};
use crate::error::Error;
use crate::models::WidgetConfig;
use crate::store::{self, config_key};
use crate::trace::TraceEvent;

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
        if widget_id.is_empty() {
            return Err(Error::new("widget_id must not be empty"));
        }
        crate::normalize::check_secret_refs(config)?;
        self.remember_group(group);

        let mut config =
            crate::normalize::normalize(config, crate::capabilities::WidgetPlatform::current())
                .config;
        crate::image_prefetch::prefetch_remote_images(&mut config);

        let json = serde_json::to_string(&config)
            .map_err(|e| Error::new(format!("serialize config: {e}")))?;
        let compact: serde_json::Value = serde_json::from_str(&json)
            .map_err(|e| Error::new(format!("serialize config: {e}")))?;
        let hash = config_content_hash(&json);
        let key = config_key(widget_id);

        let existing = self.get_items(&key, group)?;
        let changed = existing.as_deref() != Some(json.as_str());

        // Desktop webview always gets a push so an open window stays in sync even when
        // store bytes were already identical; after the store write, so a renderer that
        // reads the store on the push gets this config (ADR 0011 I7).
        let push = || {
            let _ = self.app.emit(
                "widget-config-push",
                serde_json::json!({
                    "group": group,
                    "widgetId": widget_id,
                    "config": compact,
                }),
            );
        };

        if !changed {
            push();
            let outcome = ApplyOutcome::unchanged(hash);
            self.trace.push(TraceEvent::ConfigSet {
                widget_id: widget_id.into(),
                nonce: 0,
                bytes: json.len(),
                changed: false,
                skip: Some(SkipReason::Unchanged { hash }),
            });
            self.trace.push(TraceEvent::Reload {
                performed: false,
                reason: outcome.reload.clone(),
            });
            self.maybe_flush_trace();
            return Ok(outcome);
        }

        crate::capabilities::log_capabilities(&config);
        let t0 = std::time::Instant::now();
        self.set_items(&key, &json, group)?;
        push();
        self.source_config_changed(group, widget_id);
        let write_ms = t0.elapsed().as_millis() as u32;
        let transports = self.written_transport_names(group);
        let nonce = self
            .get_items("__meta_nonce__", group)
            .ok()
            .flatten()
            .and_then(|s| s.parse().ok())
            .unwrap_or(0);

        self.trace.push(TraceEvent::ConfigSet {
            widget_id: widget_id.into(),
            nonce,
            bytes: json.len(),
            changed: true,
            skip: None,
        });
        for name in &transports {
            self.trace.push(TraceEvent::Write {
                transport: name.clone(),
                ok: true,
                duration_ms: write_ms,
                error: None,
            });
        }

        #[cfg(target_os = "windows")]
        self.write_board_card(&config, group, widget_id)?;

        let reload = if skip_reload {
            ReloadOutcome::Skipped {
                why: "skip_reload".into(),
            }
        } else {
            // macOS: the writer reloads right after this config is in the files.
            #[cfg(target_os = "macos")]
            let reloaded = {
                self.queue_persist(group, None, true);
                Ok::<bool, Error>(true)
            };
            #[cfg(not(target_os = "macos"))]
            let reloaded = self.reload_all_timelines();
            match reloaded {
                Ok(_) => ReloadOutcome::Ok,
                Err(e) => ReloadOutcome::Failed {
                    error: e.to_string(),
                },
            }
        };
        self.trace.push(TraceEvent::Reload {
            performed: matches!(reload, ReloadOutcome::Ok),
            reason: reload.clone(),
        });

        #[cfg(any(target_os = "macos", target_os = "windows"))]
        self.ensure_action_poller();

        self.maybe_flush_trace();

        Ok(ApplyOutcome {
            written: true,
            reload,
            transports,
            skip: None,
            preview_published: false,
        })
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

// ---- port surface (ADR 0012 §2), with today's behaviour --------------------------------

#[allow(dead_code)] // called by the shared write core (`crate::write`, K5)
impl<R: Runtime> Widget<R> {
    /// After a config write (or an unchanged one): the open windows get the config
    /// (`widget-config-push`, after the store write, ADR 0011 I7); a changed one also
    /// refetches its sources and rebuilds its Widgets Board card.
    pub(crate) fn config_written(
        &self,
        group: &str,
        scoped_id: &str,
        cfg: &serde_json::Value,
        changed: bool,
    ) {
        let _ = self.app.emit(
            "widget-config-push",
            serde_json::json!({
                "group": group,
                "widgetId": scoped_id,
                "config": cfg,
            }),
        );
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
    }

    /// After a data write: what the host renders itself is rebuilt and the open windows get
    /// the data (`widget-data-push`).
    pub(crate) fn data_written(
        &self,
        group: &str,
        widget_id: &str,
        instance: Option<&str>,
        data: &serde_json::Value,
    ) {
        self.data_changed(group, widget_id, instance);
        let _ = self.app.emit(
            "widget-data-push",
            serde_json::json!({
                "group": group,
                "widgetId": widget_id,
                "instance": instance,
                "data": data,
            }),
        );
    }

    pub(crate) fn trace(&self) -> &crate::trace::TraceStore {
        &self.trace
    }

    pub(crate) fn now_ms(&self) -> u64 {
        store::now_ms()
    }
}
