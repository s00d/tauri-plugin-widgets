//! Delivery on mobile: the native tap queue, lifecycle events, receipts and the trace.

use serde::Serialize;
use serde_json::Value;
use std::sync::Mutex;
use tauri::{Emitter, Manager, Runtime};

use super::{GroupPayload, Widget};
use crate::receipt::WidgetRenderReceipt;
use crate::trace::{TraceEvent, WidgetTrace};

/// Delivery state (ADR 0012 §1; K2 replaces it with the per-stream native take).
#[derive(Default)]
pub(crate) struct Delivery {
    /// One delayed drain for the gate fallback.
    pub(crate) fallback_drain_scheduled: std::sync::atomic::AtomicBool,
    /// Envelopes the native queue handed over whose stream is not open yet (the native
    /// drain takes everything).
    pub(crate) held: Mutex<Vec<crate::WidgetActionEnvelope>>,
}

impl<R: Runtime> Widget<R> {
    /// Drain pending actions for all known groups and emit them: `widget-action`, or
    /// `widget-state-changed` for a `set` tap.
    pub fn drain_pending_actions_to_events(&self) {
        let now = crate::store::now_ms();
        if !self.gate.any_open(now) {
            // Cold start: drain once when the fallback opens the gate, for apps that only
            // `listen("widget-action")` (onWidgetAction drains earlier by itself).
            if !self
                .delivery
                .fallback_drain_scheduled
                .swap(true, std::sync::atomic::Ordering::SeqCst)
            {
                let app = self.app.clone();
                let wait = self.gate.remaining_ms(now);
                std::thread::spawn(move || {
                    std::thread::sleep(std::time::Duration::from_millis(wait + 10));
                    if let Some(w) = app.try_state::<Widget<R>>() {
                        w.inner().drain_pending_actions_to_events();
                    }
                });
            }
            return;
        }
        let groups: Vec<String> = self
            .store
            .known_groups
            .lock()
            .unwrap()
            .iter()
            .cloned()
            .collect();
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
        self.gate.open_stream(stream);
    }

    /// JavaScript drains the queue itself: queued taps may be emitted from now on.
    pub fn mark_listener_ready(&self) {
        self.gate.open();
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
        let mut held = self.delivery.held.lock().unwrap();
        for item in arr {
            match serde_json::from_value::<crate::WidgetActionEnvelope>(item) {
                Ok(env) => held.push(env),
                Err(e) => {
                    log::warn!("poll_pending_actions: skip malformed envelope: {e}");
                }
            }
        }
        let now = crate::store::now_ms();
        let (out, rest): (Vec<_>, Vec<_>) = held
            .drain(..)
            .partition(|e| self.gate.stream_open(crate::store::Stream::of(e), now));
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
