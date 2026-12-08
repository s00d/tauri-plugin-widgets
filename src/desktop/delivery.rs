//! Delivery: the tap queue, the tap poll and gate fallback jobs, lifecycle events,
//! receipts and the trace. Every event goes out through the app's outbox.

use tauri::{Manager, Runtime};

use super::Widget;
use crate::outbox::Outgoing;
use crate::receipt::{receipts_path, WidgetRenderReceipt};
use crate::schedule::JobKey;
use crate::store::{self, parse_pending_actions, PENDING_ACTIONS_KEY};
use crate::trace::{trace_path, TraceEvent, WidgetTrace};

/// The tap poll (ADR 0012 §1): a [`JobKey::TapPoll`] job that reschedules itself every
/// [`crate::clock::ACTION_TICK`]; this only remembers that it was started.
#[cfg(any(target_os = "macos", target_os = "windows"))]
#[derive(Default)]
pub(crate) struct TapPoller {
    started: std::sync::atomic::AtomicBool,
}

impl<R: Runtime> Widget<R> {
    /// Take the queued envelopes of `group` whose stream is open (see
    /// [`store::ListenerGate`]); the others stay queued. One critical section on every
    /// platform: the queue is read and rewritten under the store lock the native writer
    /// appends under, and (macOS) every transport's copy of a taken envelope is removed
    /// before the lock is released, so a sibling sweep cannot deliver it again.
    pub fn poll_pending_actions(
        &self,
        group: &str,
    ) -> crate::Result<Vec<crate::WidgetActionEnvelope>> {
        self.remember_group(group);
        let open = self.gate.open_streams(self.mono_ms());
        if open.is_empty() {
            return Ok(Vec::new());
        }
        // Windows / Linux: a poll that finds nothing to take is one read, without the lock.
        #[cfg(not(target_os = "macos"))]
        if !self.read_view(group).is_ok_and(|m| {
            parse_pending_actions(store::read_value(&m, PENDING_ACTIONS_KEY).as_deref())
                .iter()
                .any(|e| open.contains(store::Stream::of(e)))
        }) {
            return Ok(Vec::new());
        }
        let drain = || {
            let taken = self.store_rmw(group, |map| {
                let (taken, kept) = store::take_open(
                    parse_pending_actions(store::read_value(map, PENDING_ACTIONS_KEY).as_deref()),
                    open,
                );
                if taken.is_empty() {
                    return Ok((Vec::new(), taken));
                }
                // A queued host write of the queue would bring the taken taps back.
                #[cfg(target_os = "macos")]
                self.store.persist.forget(group, PENDING_ACTIONS_KEY);
                let rest = store::StoredValue::encode(&store::encode_pending_actions(&kept)?)?;
                Ok((vec![(PENDING_ACTIONS_KEY.to_string(), Some(rest))], taken))
            })?;
            #[cfg(target_os = "macos")]
            if !taken.is_empty() {
                crate::macos_transport::clear_pending_actions_in(
                    &crate::macos_transport::all_transports(&self.store.paths, group),
                    &taken,
                );
            }
            Ok(taken)
        };
        #[cfg(target_os = "macos")]
        let taken: crate::Result<_> =
            crate::macos_transport::with_store_lock(&self.store.paths, group, drain);
        #[cfg(not(target_os = "macos"))]
        let taken: crate::Result<_> = drain();
        let taken = taken?;
        if !taken.is_empty() {
            self.send([Outgoing::new("widget-update", group)]);
        }
        Ok(taken)
    }

    /// Emit `items` through the app's outbox (in order, no lock held).
    pub(crate) fn send(&self, items: impl IntoIterator<Item = Outgoing>) {
        self.outbox.send(&self.app, items);
    }

    pub fn report_receipt(&self, receipt: WidgetRenderReceipt) -> crate::Result<bool> {
        self.remember_group(&receipt.group);
        let trigger = receipt.trigger.clone().unwrap_or_else(|| "timeline".into());
        let lag_ms = {
            let since = self.trace.list_since(None);
            since
                .iter()
                .rev()
                .find_map(|e| match &e.event {
                    TraceEvent::ConfigSet { nonce, .. }
                        if *nonce == receipt.nonce && *nonce > 0 =>
                    {
                        Some(receipt.ts.saturating_sub(e.ts))
                    }
                    _ => None,
                })
                .unwrap_or(0)
        };
        self.trace.push(TraceEvent::Render {
            instance: receipt.instance.clone(),
            nonce: receipt.nonce,
            source: receipt.source.clone(),
            trigger,
            lag_ms,
            skipped: receipt.skipped.clone(),
        });
        self.receipts.upsert(receipt);
        if let Ok(dir) = self.app.path().app_data_dir() {
            let _ = self.receipts.save_to_path(&receipts_path(&dir));
        }
        self.maybe_flush_trace();
        Ok(true)
    }

    pub fn get_widget_diagnostics(&self, group: &str) -> crate::Result<Vec<WidgetRenderReceipt>> {
        Ok(self.receipts.list(group))
    }

    /// A Rust listener takes taps: queued taps may be emitted from now on.
    pub fn mark_listener_ready(&self) {
        self.mark_stream_ready(store::Stream::Action);
    }

    /// A Rust listener takes `stream`: its queued envelopes may be emitted from now on (it
    /// does not go away with a page).
    pub fn mark_stream_ready(&self, stream: store::Stream) {
        self.open_stream("", stream);
    }

    /// The page of `webview` listens to `stream` (its poll said so).
    pub(crate) fn open_stream(&self, webview: &str, stream: store::Stream) {
        self.gate.open_stream(webview, stream);
    }

    /// The plugin's `on_page_load` hook, `Started`: the page of `webview` (re)loads. Its
    /// lifecycle listeners are gone; unless the plugin opened the page (a widget window,
    /// the island), its streams close until it polls again, or until the gate fallback
    /// after this start ([`JobKey::GateFallback`]).
    #[doc(hidden)]
    pub fn page_load_started(&self, webview: &str, url: &str) {
        self.lifecycle.forget_webview(webview);
        if url.starts_with(&super::builtin_origin(cfg!(target_os = "windows"))) {
            return;
        }
        self.gate.page_started(webview, self.mono_ms());
        self.schedule_gate_fallback();
    }

    /// The webview `label` is gone: its lifecycle listeners and its gate page with it.
    pub(crate) fn webview_destroyed(&self, label: &str) {
        self.lifecycle.forget_webview(label);
        self.gate.page_gone(label);
    }

    /// A [`JobKey::GateFallback`] job at the next time a page's fallback opens its streams:
    /// it takes what they hold (apps that only `listen`), then looks for the next one.
    pub(crate) fn schedule_gate_fallback(&self) {
        let Some(due) = self.gate.next_fallback_ms(self.mono_ms()) else {
            return;
        };
        self.sched.at(
            JobKey::GateFallback,
            due,
            Box::new(|app| {
                if let Some(w) = app.try_state::<Widget<R>>() {
                    w.poll_once();
                    w.schedule_gate_fallback();
                }
            }),
        );
    }

    /// `sync_widget_lifecycle`: count / uncount a listener of `group`, then (unless it was
    /// a removal) emit the changes since the acked snapshot (ADR 0008 §2). Events emitted.
    /// The live list is read, acked and queued under the tracker's lock (two syncs cannot
    /// ack out of order); the events go out through the outbox once it is let go, so a
    /// listener that syncs again from inside one only queues.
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
                || self.live_widgets(group),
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

    /// Sync every group a lifecycle listener asked for (a trigger: window opened / closed,
    /// tap poll); failures are logged.
    pub fn sync_lifecycle_all(&self) {
        for group in self.lifecycle.listened_groups() {
            if let Err(e) = self.sync_lifecycle(&group, None) {
                log::debug!("widgets: lifecycle sync of {group}: {e}");
            }
        }
    }

    pub fn get_widget_trace(
        &self,
        group: &str,
        since_ms: Option<u64>,
    ) -> crate::Result<WidgetTrace> {
        self.maybe_flush_trace();
        Ok(WidgetTrace {
            enabled: crate::trace::trace_enabled(),
            events: self.trace.list_since(since_ms),
            receipts: self.receipts.history(group),
        })
    }

    pub fn flush_widget_trace(&self) -> crate::Result<bool> {
        if let Ok(dir) = self.app.path().app_data_dir() {
            self.trace.flush_to_path(&trace_path(&dir))?;
        }
        Ok(true)
    }

    pub(crate) fn maybe_flush_trace(&self) {
        if !self.trace.needs_timed_flush() {
            return;
        }
        if let Ok(dir) = self.app.path().app_data_dir() {
            let _ = self.trace.flush_to_path(&trace_path(&dir));
        }
    }

    /// One tap poll: take every known group's envelopes of the open streams and emit them
    /// (`widget-action`, or `widget-state-changed` for a `set` tap). The [`JobKey::TapPoll`]
    /// and [`JobKey::GateFallback`] jobs run it; tests call it for one sample.
    #[doc(hidden)]
    pub fn poll_once(&self) {
        self.maybe_flush_trace();
        // The Widgets Board provider lists its placements in the store (`board_widgets`).
        #[cfg(target_os = "windows")]
        {
            self.sync_lifecycle_all();
            self.sync_board_sources();
        }
        if self.gate.open_streams(self.mono_ms()).is_empty() {
            // Something may wait for a page that only `listen`s: come back at its fallback.
            self.schedule_gate_fallback();
            return;
        }
        let groups = self.store.known_groups.lock().unwrap().clone();
        for group in groups {
            match self.poll_pending_actions(&group) {
                Ok(actions) if !actions.is_empty() => {
                    self.trace.push(TraceEvent::Poll {
                        count: actions.len(),
                    });
                    self.send(actions.iter().map(store::outgoing));
                }
                Ok(_) => {}
                Err(e) => log::debug!("widgets: tap poll of {group}: {e}"),
            }
        }
    }

    /// macOS / Windows: a tap in the WidgetKit extension or on the Widgets Board lands in
    /// the store files; the [`JobKey::TapPoll`] job takes it to the running app every
    /// [`crate::clock::ACTION_TICK`] ([`Self::poll_once`]). Cheap: a poll re-reads the
    /// files only when `stat` says they changed. Started once, with the gate fallback job.
    #[cfg(any(target_os = "macos", target_os = "windows"))]
    pub(crate) fn ensure_action_poller(&self) {
        if !self
            .poller
            .started
            .swap(true, std::sync::atomic::Ordering::SeqCst)
        {
            self.schedule_tap_poll();
            self.schedule_gate_fallback();
        }
    }

    #[cfg(any(target_os = "macos", target_os = "windows"))]
    fn schedule_tap_poll(&self) {
        self.sched.after(
            JobKey::TapPoll,
            crate::clock::ACTION_TICK,
            Box::new(|app| {
                if let Some(w) = app.try_state::<Widget<R>>() {
                    w.poll_once();
                    w.schedule_tap_poll();
                }
            }),
        );
    }

    /// The app exits: the scheduler stops (`on_exit`), which ends the tap poll; nothing
    /// else to stop here.
    pub(crate) fn stop_tap_poller(&self) {
        self.sched.cancel(&JobKey::TapPoll);
    }
}
