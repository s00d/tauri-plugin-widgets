//! Virtual clock and fake cursor for the plugin's background threads (island hover poller,
//! delayed dismissal, macOS tap poller): time moves only when a test advances it, and every
//! wait is logged, so a test knows when a thread has finished its step and parked again.

use std::sync::{Arc, Condvar, Mutex};
use std::time::Duration;

use tauri::test::MockRuntime;
use tauri::Manager;
pub use tauri_plugin_widgets::desktop::{TestHost, ACTION_TICK, HOVER_TICK};

use super::App;

/// Guard against a hung thread only; never used to wait for a result.
const STUCK: Duration = Duration::from_secs(10);

#[derive(Default)]
struct State {
    now: Duration,
    /// Every `sleep` call's duration, in call order.
    parks: Vec<Duration>,
    cursor: Option<(f64, f64)>,
}

#[derive(Default)]
pub struct Clock {
    state: Mutex<State>,
    changed: Condvar,
}

impl TestHost for Clock {
    fn sleep(&self, d: Duration) {
        let mut s = self.state.lock().unwrap();
        let until = s.now + d;
        s.parks.push(d);
        self.changed.notify_all();
        while s.now < until {
            s = self.changed.wait(s).unwrap();
        }
    }

    fn cursor(&self) -> Option<(f64, f64)> {
        self.state.lock().unwrap().cursor
    }

    fn now_ms(&self) -> Option<u64> {
        Some(self.state.lock().unwrap().now.as_millis() as u64)
    }

    fn elapsed(&self) -> Duration {
        self.state.lock().unwrap().now
    }
}

impl Clock {
    /// A clock at 0 without a cursor, installed into `app` before its first activity.
    pub fn install(app: &App) -> Arc<Self> {
        let clock = Arc::new(Self::default());
        app.app
            .state::<tauri_plugin_widgets::Widget<MockRuntime>>()
            .set_test_host(clock.clone());
        clock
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

    /// Move time on; threads whose wait is over wake up.
    pub fn advance(&self, d: Duration) {
        self.state.lock().unwrap().now += d;
        self.changed.notify_all();
    }

    /// One step of the poller that waits `period`: advance by it, then wait until that
    /// poller has handled the sample and parked again (its events are already sent).
    pub fn step(&self, period: Duration) {
        let mark = self.mark();
        self.advance(period);
        self.wait_park(mark, period);
    }
}
