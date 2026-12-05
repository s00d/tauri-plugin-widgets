//! The mobile store owner (ADR 0012 §1): the groups the app named and the reload throttle.
//! The map itself is the native store (App Group / SharedPreferences).

use serde_json::Value;
use std::collections::HashSet;
use std::env;
use std::sync::Mutex;
use tauri::Runtime;

use super::{GetItemsPayload, ReloadPayload, SetItemPayload, Widget};
use crate::apply::ReloadOutcome;

/// What a reload covers (port surface, ADR 0012 §2).
pub(crate) enum Reload {
    All,
    Kind(String),
}

/// The groups this app named (a tap that launched the app is found before any command
/// names a group, M4) and the last reload of the throttle (clock ms).
pub(crate) struct Store {
    pub(crate) known_groups: Mutex<HashSet<String>>,
    pub(crate) last_reload: Mutex<Option<u64>>,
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

    /// Reload every widget; `false` when the throttle skipped it.
    pub fn reload_all_timelines(&self) -> crate::Result<bool> {
        Ok(self.reload_scope(Reload::All)?.is_none())
    }

    /// Reload the widgets of `of_kind`; `false` when the throttle skipped it.
    pub fn reload_timelines(&self, of_kind: &str) -> crate::Result<bool> {
        Ok(self.reload_scope(Reload::Kind(of_kind.into()))?.is_none())
    }

    /// The one reload path (ADR 0012 structure 3 / 12): the throttle
    /// (`TAURI_WIDGET_MIN_RELOAD_SECS`, default 0) covers every reload, then the native call.
    /// `Some(seconds left)` when throttled.
    fn reload_scope(&self, scope: Reload) -> crate::Result<Option<u64>> {
        let min_ms = reload_min_interval_secs().saturating_mul(1000);
        let now = self.now_ms();
        if min_ms > 0 {
            let mut last = self.store.last_reload.lock().unwrap();
            if let Some(prev) = *last {
                let elapsed = now.saturating_sub(prev);
                if elapsed < min_ms {
                    return Ok(Some(
                        crate::apply::throttle_remaining_secs(elapsed / 1000, min_ms / 1000)
                            .unwrap_or(0),
                    ));
                }
            }
            // Claimed before the call: two reloads at once do not both pass.
            *last = Some(now);
        }
        let res: Result<Value, _> = match &scope {
            Reload::All => self.handle.run_mobile_plugin("reloadAllTimelines", ()),
            Reload::Kind(of_kind) => self
                .handle
                .run_mobile_plugin("reloadTimelines", ReloadPayload { of_kind }),
        };
        res.map(|_| None).map_err(Into::into)
    }

    /// [`Self::reload`] of everything (kept for the write paths that name it).
    pub(crate) fn throttled_reload(&self) -> crate::Result<ReloadOutcome> {
        self.reload(Reload::All)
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

    /// Reload the native widgets of `scope` through the one reload path.
    pub(crate) fn reload(&self, scope: Reload) -> crate::Result<ReloadOutcome> {
        Ok(match self.reload_scope(scope) {
            Ok(None) => ReloadOutcome::Ok,
            Ok(Some(remaining_secs)) => ReloadOutcome::Throttled { remaining_secs },
            Err(e) => ReloadOutcome::Failed {
                error: e.to_string(),
            },
        })
    }
}
