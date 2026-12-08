//! Test support (feature `test-support`, ADR 0012 §2): the virtual clock and fake cursor,
//! the plugin on that clock with a manual scheduler, and the store fakes. Not public API.

use std::sync::{Arc, Mutex};
use std::time::Duration;

use tauri::plugin::TauriPlugin;
use tauri::{AppHandle, Manager, Runtime};

use crate::clock::{Clock, Cursor, Time};
use crate::config::WidgetsPluginConfig;
/// Windows: a widget's Board card is written at most once per this long.
#[cfg(target_os = "windows")]
pub use crate::desktop::board::BOARD_CARD_MIN_MS;
pub use crate::schedule::JobKey;
use crate::schedule::Mode;

pub mod store;

/// Windows / Linux desktop: reads of each store file (`widget_data.json`) so far.
#[cfg(all(desktop, not(target_os = "macos")))]
static STORE_READS: Mutex<Option<std::collections::HashMap<std::path::PathBuf, u64>>> =
    Mutex::new(None);

#[cfg(all(desktop, not(target_os = "macos")))]
pub(crate) fn count_store_read(path: &std::path::Path) {
    *STORE_READS
        .lock()
        .unwrap()
        .get_or_insert_with(Default::default)
        .entry(path.to_path_buf())
        .or_default() += 1;
}

/// Windows / Linux: how many times the store files under `root` were read.
#[cfg(all(desktop, not(target_os = "macos")))]
pub fn store_reads(root: &std::path::Path) -> u64 {
    let g = STORE_READS.lock().unwrap();
    g.as_ref().map_or(0, |m| {
        m.iter()
            .filter(|(p, _)| p.starts_with(root))
            .map(|(_, n)| n)
            .sum()
    })
}

#[derive(Default)]
struct State {
    now_ms: u64,
    mono_ms: u64,
    cursor: Option<(f64, f64)>,
}

/// A clock that moves only when the test advances it, and the global cursor. Wall time
/// starts at the wall time of its creation, so receipts stamped by the native side stay
/// comparable; monotonic time starts at the same number and moves with every advance, but
/// not with [`Self::set_wall_back`].
#[derive(Default)]
pub struct VirtualClock {
    state: Mutex<State>,
}

impl VirtualClock {
    /// At now (wall time), without a cursor.
    pub fn new() -> Arc<Self> {
        let clock = Self::default();
        {
            let mut st = clock.state.lock().unwrap();
            st.now_ms = crate::store::now_ms();
            st.mono_ms = st.now_ms;
        }
        Arc::new(clock)
    }

    pub fn set_cursor(&self, p: Option<(f64, f64)>) {
        self.state.lock().unwrap().cursor = p;
    }

    /// Move time on. Jobs do not run: see [`advance`].
    pub fn advance(&self, d: Duration) {
        let mut st = self.state.lock().unwrap();
        st.now_ms += d.as_millis() as u64;
        st.mono_ms += d.as_millis() as u64;
    }

    /// The wall clock is set back by `d` (NTP, the user); elapsed time does not move.
    pub fn set_wall_back(&self, d: Duration) {
        self.state.lock().unwrap().now_ms -= d.as_millis() as u64;
    }
}

impl Clock for VirtualClock {
    fn now_ms(&self) -> u64 {
        self.state.lock().unwrap().now_ms
    }

    fn mono_ms(&self) -> u64 {
        self.state.lock().unwrap().mono_ms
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
