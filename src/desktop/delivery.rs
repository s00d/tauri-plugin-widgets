//! Delivery: the tap queue, the tap poller, lifecycle events, receipts and the trace.

use tauri::{Emitter, Manager, Runtime};

use super::Widget;
use crate::receipt::{receipts_path, WidgetRenderReceipt};
use crate::store::{self, parse_pending_actions, PENDING_ACTIONS_KEY};
use crate::trace::{trace_path, TraceEvent, WidgetTrace};

/// The tap poller (ADR 0012 §1: becomes a scheduler job).
#[derive(Default)]
pub(crate) struct TapPoller {
    #[cfg(any(target_os = "macos", target_os = "windows"))]
    pub(crate) state: std::sync::Mutex<Poller>,
}

/// The tap poller thread: not started yet, running (dropping the sender stops it, a send
/// wakes it from its real-time wait), or stopped for good at app exit.
#[cfg(any(target_os = "macos", target_os = "windows"))]
#[derive(Default)]
pub(crate) enum Poller {
    #[default]
    Idle,
    Running(std::sync::mpsc::Sender<()>, std::thread::JoinHandle<()>),
    Stopped,
}

impl<R: Runtime> Widget<R> {
    /// Drain the queued envelopes of `group` whose stream JavaScript listens to (see
    /// [`store::ListenerGate`]); the others stay queued. One critical section on every
    /// platform: the queue is read and rewritten under the store lock the native writer
    /// appends under, and (macOS) every transport's copy of a drained envelope is removed
    /// before the lock is released, so a sibling sweep cannot deliver it again.
    pub fn poll_pending_actions(
        &self,
        group: &str,
    ) -> crate::Result<Vec<crate::WidgetActionEnvelope>> {
        self.remember_group(group);
        let now = self.gate_now();
        let open =
            |e: &crate::WidgetActionEnvelope| self.gate.stream_open(store::Stream::of(e), now);
        // Windows / Linux: a poll that finds nothing to take is one read, without the lock.
        #[cfg(not(target_os = "macos"))]
        if !self.read_view(group).is_ok_and(|m| {
            parse_pending_actions(m.get(PENDING_ACTIONS_KEY).map(String::as_str))
                .iter()
                .any(open)
        }) {
            return Ok(Vec::new());
        }
        let drain = || {
            let taken = self.store_rmw(group, |map| {
                let (mut taken, kept): (Vec<_>, Vec<_>) =
                    parse_pending_actions(map.get(PENDING_ACTIONS_KEY).map(String::as_str))
                        .into_iter()
                        .partition(open);
                if taken.is_empty() {
                    return Ok((Vec::new(), taken));
                }
                taken.sort_by_key(|a| a.ts);
                // A queued host write of the queue would bring the drained taps back.
                #[cfg(target_os = "macos")]
                self.store.persist.forget(group, PENDING_ACTIONS_KEY);
                let rest = store::encode_pending_actions(&kept)?;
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
            let _ = self.app.emit("widget-update", group);
        }
        Ok(taken)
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

    /// JavaScript drains the queue itself: queued taps may be emitted from now on.
    pub fn mark_listener_ready(&self) {
        self.gate.open();
    }

    /// JavaScript listens to `stream`: its queued envelopes may be emitted from now on.
    pub fn mark_stream_ready(&self, stream: store::Stream) {
        self.gate.open_stream(stream);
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
            || self.live_widgets(group),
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

    /// Sync every group a lifecycle listener asked for (a trigger: window opened / closed,
    /// poller tick); failures are logged.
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

    /// One tick of the tap poller: drain every known group's queue (the streams JavaScript
    /// listens to) and emit what it took. Tests call it instead of waiting for the thread.
    #[doc(hidden)]
    pub fn poll_once(&self) {
        self.maybe_flush_trace();
        // The Widgets Board provider lists its placements in the store (`board_widgets`).
        #[cfg(target_os = "windows")]
        self.sync_lifecycle_all();
        if !self.gate.any_open(self.gate_now()) {
            return;
        }
        let groups = self.store.known_groups.lock().unwrap().clone();
        for group in groups {
            match self.poll_pending_actions(&group) {
                Ok(actions) if !actions.is_empty() => {
                    self.trace.push(TraceEvent::Poll {
                        count: actions.len(),
                    });
                    for action in actions {
                        // A `set` tap in a native widget: state, not an action.
                        match store::state_event(&action) {
                            Some(ev) => {
                                let _ = self.app.emit("widget-state-changed", ev);
                            }
                            None => {
                                let _ = self.app.emit("widget-action", action);
                            }
                        }
                    }
                }
                _ => {}
            }
        }
    }

    /// Whether the tap poller thread runs.
    #[doc(hidden)]
    pub fn poller_running(&self) -> bool {
        #[cfg(any(target_os = "macos", target_os = "windows"))]
        return matches!(*self.poller.state.lock().unwrap(), Poller::Running(..));
        #[cfg(not(any(target_os = "macos", target_os = "windows")))]
        false
    }

    /// macOS / Windows: a tap in the WidgetKit extension or on the Widgets Board lands in
    /// the store files; this thread takes it to the running app every [`crate::clock::ACTION_TICK`]
    /// ([`Self::poll_once`]). Cheap: a poll re-reads the files only when `stat` says they
    /// changed.
    #[cfg(any(target_os = "macos", target_os = "windows"))]
    pub(crate) fn ensure_action_poller(&self) {
        let mut poller = self.poller.state.lock().unwrap();
        if !matches!(*poller, Poller::Idle) {
            return;
        }
        let (stop, stopped) = std::sync::mpsc::channel::<()>();
        let app = self.app.clone();
        let thread = std::thread::spawn(move || loop {
            match app.try_state::<Widget<R>>().and_then(|w| w.test_host()) {
                Some(host) => host.sleep(crate::clock::ACTION_TICK),
                None => match stopped.recv_timeout(crate::clock::ACTION_TICK) {
                    Err(std::sync::mpsc::RecvTimeoutError::Timeout) => {}
                    // Woken: a test host was installed, wait on its clock instead.
                    Ok(()) => continue,
                    Err(std::sync::mpsc::RecvTimeoutError::Disconnected) => return,
                },
            }
            if matches!(
                stopped.try_recv(),
                Err(std::sync::mpsc::TryRecvError::Disconnected)
            ) {
                return;
            }
            if let Some(widget) = app.try_state::<Widget<R>>() {
                widget.inner().poll_once();
            }
        });
        *poller = Poller::Running(stop, thread);
    }
}

impl<R: Runtime> Widget<R> {
    /// A test host was installed: the tap poller, in a real-time wait, waits on its clock.
    pub(crate) fn wake_tap_poller(&self) {
        #[cfg(any(target_os = "macos", target_os = "windows"))]
        if let Poller::Running(wake, _) = &*self.poller.state.lock().unwrap() {
            let _ = wake.send(());
        }
    }

    /// The app exits: the tap poller stops (it holds the app handle, so nothing else would
    /// end it) and does not start again.
    pub(crate) fn stop_tap_poller(&self) {
        #[cfg(any(target_os = "macos", target_os = "windows"))]
        {
            let prev = std::mem::replace(&mut *self.poller.state.lock().unwrap(), Poller::Stopped);
            if let Poller::Running(stop, thread) = prev {
                drop(stop);
                // A real-time wait ends at once and the thread returns. On a test clock it
                // stays parked until the test moves time (and then sees the stop): no join.
                if self.test_host().is_none() && thread.thread().id() != std::thread::current().id()
                {
                    let _ = thread.join();
                }
            }
        }
    }
}
