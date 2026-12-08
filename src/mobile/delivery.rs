//! Delivery on mobile: the native tap queue, lifecycle events, receipts and the trace.
//! Every event goes out through the app's outbox; Rust holds no envelope (ADR 0012 core 6).

use serde::Serialize;
use serde_json::Value;
use tauri::{Manager, Runtime};

use super::Widget;
use crate::outbox::Outgoing;
use crate::receipt::WidgetRenderReceipt;
use crate::schedule::JobKey;
use crate::trace::{TraceEvent, WidgetTrace};

impl<R: Runtime> Widget<R> {
    /// Take every known group's envelopes of the open streams and emit them:
    /// `widget-action`, or `widget-state-changed` for a `set` tap. Run at
    /// `RunEvent::Ready` / `Resumed` and by the gate fallback job; while some page's
    /// fallback is still ahead, that job is scheduled for it.
    pub fn drain_pending_actions_to_events(&self) {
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
                Ok(actions) => self.send(actions.iter().map(crate::store::outgoing)),
                Err(e) => log::debug!("poll_pending_actions({group}) failed: {e}"),
            }
        }
        self.schedule_gate_fallback();
    }

    /// Emit `items` through the app's outbox (in order, no lock held).
    pub(crate) fn send(&self, items: impl IntoIterator<Item = Outgoing>) {
        self.outbox.send(&self.app, items);
    }

    /// A [`JobKey::GateFallback`] job at the next time a page's fallback opens its streams.
    fn schedule_gate_fallback(&self) {
        let Some(due) = self.gate.next_fallback_ms(self.mono_ms()) else {
            return;
        };
        self.sched.at(
            JobKey::GateFallback,
            due,
            Box::new(|app| {
                if let Some(w) = app.try_state::<Widget<R>>() {
                    w.drain_pending_actions_to_events();
                }
            }),
        );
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
        if change == Some(ListenerChange::Remove) || !self.lifecycle.listened(group) {
            return Ok(0);
        }
        // Read, acked and queued under the tracker's lock, emitted once it is let go.
        self.outbox.hold(&self.app, || {
            self.lifecycle.sync(
                group,
                || Ok(self.native_active(group)?.0),
                |events| {
                    self.send(events.iter().map(|e| {
                        Outgoing::new(crate::lifecycle::EVENT, crate::lifecycle::payload(group, e))
                    }))
                },
            )
        })
    }

    /// The page of webview `label` went away (reload, navigation, destroyed): its lifecycle
    /// listeners are dropped even if it never unlistened.
    pub fn forget_lifecycle_listeners(&self, label: &str) {
        self.lifecycle.forget_webview(label);
    }

    /// The plugin's `on_page_load` hook, `Started`: the page of `webview` (re)loads. Its
    /// lifecycle listeners are gone and its streams close until it polls again, or until
    /// the gate fallback after this start.
    #[doc(hidden)]
    pub fn page_load_started(&self, webview: &str, _url: &str) {
        self.lifecycle.forget_webview(webview);
        self.gate.page_started(webview, self.mono_ms());
        self.schedule_gate_fallback();
    }

    /// The webview `label` is gone: its lifecycle listeners and its gate page with it.
    pub(crate) fn webview_destroyed(&self, label: &str) {
        self.lifecycle.forget_webview(label);
        self.gate.page_gone(label);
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

    /// A Rust listener takes `stream`: its queued envelopes may be emitted from now on (it
    /// does not go away with a page).
    pub fn mark_stream_ready(&self, stream: crate::store::Stream) {
        self.open_stream("", stream);
    }

    /// A Rust listener takes taps: queued taps may be emitted from now on.
    pub fn mark_listener_ready(&self) {
        self.mark_stream_ready(crate::store::Stream::Action);
    }

    /// The page of `webview` listens to `stream` (its poll said so).
    pub(crate) fn open_stream(&self, webview: &str, stream: crate::store::Stream) {
        self.gate.open_stream(webview, stream);
    }

    /// Take the envelopes of `group` whose stream is open (see
    /// [`crate::store::ListenerGate`]): the native side takes them out of its queue under
    /// its store lock and keeps the rest there.
    pub fn poll_pending_actions(
        &self,
        group: &str,
    ) -> crate::Result<Vec<crate::WidgetActionEnvelope>> {
        self.remember_group(group);
        let open = self.gate.open_streams(self.mono_ms());
        if open.is_empty() {
            return Ok(Vec::new());
        }
        #[derive(Serialize)]
        struct Poll<'a> {
            group: &'a str,
            streams: Vec<&'static str>,
        }
        let res: Value = self.handle.run_mobile_plugin(
            "pollPendingActions",
            Poll {
                group,
                streams: open.names(),
            },
        )?;
        let mut out = Vec::new();
        for item in res
            .get("results")
            .and_then(|v| v.as_array())
            .cloned()
            .unwrap_or_default()
        {
            match serde_json::from_value::<crate::WidgetActionEnvelope>(item) {
                Ok(env) => out.push(env),
                Err(e) => log::warn!("poll_pending_actions: skip malformed envelope: {e}"),
            }
        }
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
