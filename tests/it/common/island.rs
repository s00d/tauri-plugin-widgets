//! The app's virtual clock and fake cursor ([`VirtualClock`], in `test_support`) with the
//! helper names the stories call: time moves only when a test advances it, jobs due then
//! run, and every wait of a background thread is logged, so a test knows when that thread
//! has finished its step and parked again.

use std::sync::Arc;
use std::time::Duration;

use tauri::test::MockRuntime;
use tauri::AppHandle;
pub use tauri_plugin_widgets::clock::{ACTION_TICK, HOVER_TICK};
pub use tauri_plugin_widgets::test_support::VirtualClock;

use super::App;

pub struct Clock {
    clock: Arc<VirtualClock>,
    app: AppHandle<MockRuntime>,
}

impl Clock {
    /// The clock `app` runs on (every test app has one from its start), without a cursor.
    pub fn install(app: &App) -> Arc<Self> {
        Arc::new(Self {
            clock: app.clock.clone(),
            app: app.app.handle().clone(),
        })
    }

    pub fn set_cursor(&self, p: Option<(f64, f64)>) {
        self.clock.set_cursor(p);
    }

    /// Position in the park log; pass it to [`Self::wait_park`].
    pub fn mark(&self) -> usize {
        self.clock.mark()
    }

    /// Block until a thread parks for `d` after `mark`. The tap poll is a `TapPoll` job
    /// (ADR 0012, K2), not a thread: nothing parks for [`ACTION_TICK`], and a job's step is
    /// over when `advance` returns, so that wait is already satisfied (K7 drops the calls).
    pub fn wait_park(&self, mark: usize, d: Duration) {
        if d == ACTION_TICK {
            return;
        }
        self.clock.wait_park(mark, d);
    }

    /// Move time on: threads whose wait is over wake up, jobs due by then run.
    pub fn advance(&self, d: Duration) {
        tauri_plugin_widgets::test_support::advance(&self.app, &self.clock, d);
    }

    /// One step of the poller that waits `period`: advance by it, then wait until that
    /// poller has handled the sample and parked again (its events are already sent).
    pub fn step(&self, period: Duration) {
        let mark = self.mark();
        self.advance(period);
        self.wait_park(mark, period);
    }
}
