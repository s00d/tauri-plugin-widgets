//! Time of the plugin (ADR 0012 §3). K0: the test seam and the poller periods, moved from
//! `desktop/island.rs`; the `Clock` trait replaces the seam in K1.

use std::time::Duration;

/// Hover poller period: the cursor is sampled this often while the island exists.
pub const HOVER_TICK: Duration = Duration::from_millis(80);
/// macOS tap poller period (a tap in the WidgetKit extension waits for it).
pub const ACTION_TICK: Duration = Duration::from_millis(100);

/// Test seam: time and cursor of the plugin's background threads (island hover poller,
/// delayed activity dismissal, macOS tap poller). Without one they use `thread::sleep`
/// and the runtime's global cursor; tests install a virtual clock and a fake cursor with
/// `Widget::set_test_host` before the first activity.
#[doc(hidden)]
pub trait TestHost: Send + Sync {
    /// Block the calling thread for `d` of this host's time.
    fn sleep(&self, d: Duration);
    /// Global cursor in physical px; `None` when there is none (Wayland).
    fn cursor(&self) -> Option<(f64, f64)>;
    /// This host's time in Unix ms for the plugin's own deadlines (the `source` refresh
    /// throttle); `None` keeps real time.
    fn now_ms(&self) -> Option<u64> {
        None
    }
    /// This host's time since it was installed: the listener gate's clock (its fallback
    /// opens after [`crate::store::ListenerGate::DEFAULT_FALLBACK_MS`] of it).
    fn elapsed(&self) -> Duration;
}

/// `d` on the test host's clock, else real time.
#[cfg(desktop)]
pub(crate) fn pause(host: Option<&dyn TestHost>, d: Duration) {
    match host {
        Some(h) => h.sleep(d),
        None => std::thread::sleep(d),
    }
}
