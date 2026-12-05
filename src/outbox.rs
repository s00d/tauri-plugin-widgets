//! Ordered event delivery (ADR 0012 §3): every plugin event goes through the app's
//! [`Outbox`] and is emitted with no plugin lock held, in send order. There is no thread:
//! whoever sends drains. A send from inside an emit (a Rust `app.listen` handler that calls
//! the plugin again) only queues; the drain that is running emits it next.

use std::cell::RefCell;
use std::collections::VecDeque;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Mutex;

use serde_json::Value;
use tauri::{AppHandle, Emitter, Runtime};

/// One event: its name and payload.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct Outgoing {
    pub event: &'static str,
    pub payload: Value,
}

impl Outgoing {
    pub fn new(event: &'static str, payload: impl serde::Serialize) -> Self {
        Self {
            event,
            payload: serde_json::to_value(payload).unwrap_or(Value::Null),
        }
    }
}

/// The app's outgoing events.
#[derive(Default)]
pub(crate) struct Outbox {
    queue: Mutex<VecDeque<Outgoing>>,
    draining: AtomicBool,
}

thread_local! {
    /// Outboxes (by address) whose sends this thread holds back ([`Outbox::hold`]).
    // False positive on Android's thread_local expansion: the initializer is already `const`.
    #[allow(clippy::missing_const_for_thread_local)]
    static HELD: RefCell<Vec<usize>> = const { RefCell::new(Vec::new()) };
}

impl Outbox {
    fn id(&self) -> usize {
        self as *const Self as usize
    }

    fn held_here(&self) -> bool {
        HELD.with(|h| h.borrow().contains(&self.id()))
    }

    /// Queue `items`, then drain unless this thread holds the outbox back or another
    /// drain is running (it emits them).
    pub fn send<R: Runtime>(&self, app: &AppHandle<R>, items: impl IntoIterator<Item = Outgoing>) {
        self.queue.lock().unwrap().extend(items);
        if !self.held_here() {
            self.drain(app);
        }
    }

    /// Run `f` (which takes a lock of its owner) with this thread's sends only queued, then
    /// drain once `f` returned and its lock is gone. For a send that happens where a lock
    /// must stay held (lifecycle: events queued in ack order under the tracker's lock).
    pub fn hold<R: Runtime, T>(&self, app: &AppHandle<R>, f: impl FnOnce() -> T) -> T {
        struct Release(usize);
        impl Drop for Release {
            fn drop(&mut self) {
                HELD.with(|h| {
                    let mut h = h.borrow_mut();
                    if let Some(i) = h.iter().rposition(|id| *id == self.0) {
                        h.remove(i);
                    }
                });
            }
        }
        HELD.with(|h| h.borrow_mut().push(self.id()));
        let out = {
            let _release = Release(self.id());
            f()
        };
        if !self.held_here() {
            self.drain(app);
        }
        out
    }

    /// Pop and emit, one at a time, no lock held while emitting; after letting go of
    /// `draining`, look again: an item queued between the last pop and the release would
    /// otherwise wait for the next send.
    fn drain<R: Runtime>(&self, app: &AppHandle<R>) {
        /// Lets go of `draining` however the drain ends (a listener may panic).
        struct Release<'a>(&'a AtomicBool);
        impl Drop for Release<'_> {
            fn drop(&mut self) {
                self.0.store(false, Ordering::Release);
            }
        }
        while !self.draining.swap(true, Ordering::AcqRel) {
            {
                let _release = Release(&self.draining);
                loop {
                    let next = self.queue.lock().unwrap().pop_front();
                    let Some(item) = next else { break };
                    if let Err(e) = app.emit(item.event, item.payload) {
                        log::debug!("widgets: emit {}: {e}", item.event);
                    }
                }
            }
            if self.queue.lock().unwrap().is_empty() {
                return;
            }
        }
    }
}
