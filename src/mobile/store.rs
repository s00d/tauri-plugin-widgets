//! The mobile store owner (ADR 0012 §1): the groups the app named and the reload throttle.
//! The map itself is the native store (App Group / SharedPreferences).

use serde_json::Value;
use std::collections::HashSet;
use std::env;
use std::sync::Mutex;
use std::time::Instant;
use tauri::Runtime;

use super::{GetItemsPayload, ReloadPayload, SetItemPayload, Widget};
use crate::apply::ReloadOutcome;

/// What a reload covers (port surface, ADR 0012 §2).
#[allow(dead_code)] // K4 / K5 call it through the port surface
pub(crate) enum Reload {
    All,
    Kind(String),
}

/// The groups this app named (a tap that launched the app is found before any command
/// names a group, M4) and the last reload of the throttle.
pub(crate) struct Store {
    pub(crate) known_groups: Mutex<HashSet<String>>,
    pub(crate) last_reload: Mutex<Option<Instant>>,
}

impl Store {
    pub(crate) fn new(cfg: &crate::config::WidgetsPluginConfig) -> Self {
        Store {
            known_groups: Mutex::new(crate::store::initial_groups(cfg).into_iter().collect()),
            last_reload: Mutex::new(None),
        }
    }
}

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

impl<R: Runtime> Widget<R> {
    pub(crate) fn remember_group(&self, group: &str) {
        if group.is_empty() {
            return;
        }
        self.store
            .known_groups
            .lock()
            .unwrap()
            .insert(group.to_string());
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
    pub(crate) fn throttled_reload(&self) -> crate::Result<ReloadOutcome> {
        let min_interval = reload_min_interval_secs();
        if min_interval == 0 {
            return match self.reload_all_timelines() {
                Ok(_) => Ok(ReloadOutcome::Ok),
                Err(e) => Ok(ReloadOutcome::Failed {
                    error: e.to_string(),
                }),
            };
        }

        let last = self.store.last_reload.lock().unwrap();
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
                *self.store.last_reload.lock().unwrap() = Some(now);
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
}

// ---- port surface (ADR 0012 §2), with today's behaviour --------------------------------

#[allow(dead_code)] // called by the shared write core (`crate::write`, K5)
impl<R: Runtime> Widget<R> {
    /// Apply `delta` key by key through the native store; the transports written.
    pub(crate) fn write_delta(
        &self,
        group: &str,
        delta: crate::store::Delta,
    ) -> crate::Result<Vec<String>> {
        for (k, v) in delta {
            self.set_items(&k, v.as_deref().unwrap_or(""), group)?;
        }
        Ok(vec!["items".into()])
    }

    /// The native store has no whole-map read.
    pub(crate) fn read_view(&self, _group: &str) -> crate::Result<crate::store::DataMap> {
        Err(crate::Error::unsupported("read_view"))
    }

    /// Native `setWidgetConfig` (Android image preprocessing + Glance sync), else
    /// `config:{scoped_id}` through `setItems`; the transports written.
    pub(crate) fn store_config(
        &self,
        group: &str,
        scoped_id: &str,
        json: &str,
    ) -> crate::Result<Vec<String>> {
        let native: Result<Value, _> = self.handle.run_mobile_plugin(
            "setWidgetConfig",
            super::SetWidgetConfigPayload {
                config: json,
                group,
                widget_id: scoped_id,
            },
        );
        match native {
            Ok(_) => Ok(vec!["native".into()]),
            Err(_) => {
                self.set_items(&crate::store::config_key(scoped_id), json, group)?;
                Ok(vec!["items".into()])
            }
        }
    }

    /// Reload the native widgets of `scope`: all through the throttle, one kind directly.
    pub(crate) fn reload(&self, scope: Reload) -> crate::Result<ReloadOutcome> {
        match scope {
            Reload::All => self.throttled_reload(),
            Reload::Kind(kind) => Ok(match self.reload_timelines(&kind) {
                Ok(_) => ReloadOutcome::Ok,
                Err(e) => ReloadOutcome::Failed {
                    error: e.to_string(),
                },
            }),
        }
    }
}
