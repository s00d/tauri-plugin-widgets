//! Test support (feature `test-support`, ADR 0012 §2): the virtual clock and fake cursor,
//! the plugin on that clock with a manual scheduler, and the store fakes. Not public API.

use std::sync::{Arc, Condvar, Mutex};
use std::time::Duration;

use tauri::plugin::TauriPlugin;
use tauri::{AppHandle, Manager, Runtime};

use crate::clock::{Clock, Cursor, Time};
use crate::config::WidgetsPluginConfig;
pub use crate::schedule::JobKey;
use crate::schedule::Mode;

pub mod store;

/// Guard against a hung thread only; never used to wait for a result.
const STUCK: Duration = Duration::from_secs(10);

#[derive(Default)]
struct State {
    now_ms: u64,
    /// Every `sleep` call's duration, in call order.
    parks: Vec<Duration>,
    cursor: Option<(f64, f64)>,
}

/// A clock that moves only when the test advances it, and the global cursor. Starts at the
/// wall time of its creation, so receipts stamped by the native side stay comparable.
/// Every [`Clock::sleep`] is logged, so a test knows when a not-yet-converted thread (island
/// hover, delayed dismissal, tap poller) has finished its step and parked again.
#[derive(Default)]
pub struct VirtualClock {
    state: Mutex<State>,
    changed: Condvar,
}

impl VirtualClock {
    /// At now (wall time), without a cursor.
    pub fn new() -> Arc<Self> {
        let clock = Self::default();
        clock.state.lock().unwrap().now_ms = crate::store::now_ms();
        Arc::new(clock)
    }

    pub fn set_cursor(&self, p: Option<(f64, f64)>) {
        self.state.lock().unwrap().cursor = p;
    }

    /// Position in the park log; pass it to [`Self::wait_park`].
    pub fn mark(&self) -> usize {
        self.state.lock().unwrap().parks.len()
    }

    /// Block until a thread parks for `d` after `mark`.
    pub fn wait_park(&self, mark: usize, d: Duration) {
        let s = self.state.lock().unwrap();
        let (_parked, t) = self
            .changed
            .wait_timeout_while(s, STUCK, |s| !s.parks[mark..].contains(&d))
            .unwrap();
        assert!(!t.timed_out(), "no thread parked for {d:?}");
    }

    /// Move time on; threads whose wait is over wake up. Jobs do not run: see [`advance`].
    pub fn advance(&self, d: Duration) {
        self.state.lock().unwrap().now_ms += d.as_millis() as u64;
        self.changed.notify_all();
    }
}

impl Clock for VirtualClock {
    fn now_ms(&self) -> u64 {
        self.state.lock().unwrap().now_ms
    }

    fn sleep(&self, d: Duration) {
        let mut s = self.state.lock().unwrap();
        let until = s.now_ms + d.as_millis() as u64;
        s.parks.push(d);
        self.changed.notify_all();
        while s.now_ms < until {
            s = self.changed.wait(s).unwrap();
        }
    }
}

impl Cursor for VirtualClock {
    fn cursor(&self) -> Option<(f64, f64)> {
        self.state.lock().unwrap().cursor
    }
}

/// The plugin on `clock` (time and cursor) with a manual scheduler: no job runs until the
/// test calls [`run_due`] / [`advance`].
pub fn init_for_test<R: Runtime>(
    paths: crate::transport::StorePaths,
    shell: Box<dyn crate::surfaces::QuickActionShell>,
    clock: Arc<VirtualClock>,
) -> TauriPlugin<R, Option<WidgetsPluginConfig>> {
    let time = Time {
        clock: clock.clone(),
        cursor: Some(clock),
        mode: Mode::Manual,
    };
    crate::plugin(Some(paths), Some(shell), time)
}

/// Move `clock` by `d`, then run the jobs that fell due.
pub fn advance<R: Runtime>(app: &AppHandle<R>, clock: &VirtualClock, d: Duration) -> usize {
    clock.advance(d);
    run_due(app)
}

/// Run every job due now on the app's scheduler. Returns how many ran.
pub fn run_due<R: Runtime>(app: &AppHandle<R>) -> usize {
    app.state::<crate::Widget<R>>().sched.run_due(app)
}

/// The app's pending jobs and when they fall due, earliest first.
pub fn pending<R: Runtime>(app: &AppHandle<R>) -> Vec<(JobKey, u64)> {
    app.state::<crate::Widget<R>>().sched.pending()
}
