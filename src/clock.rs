//! Time of the plugin (ADR 0012 §3): one [`Clock`] per app, read by everything that has a
//! deadline (`Widget::now_ms`) and by the scheduler. Store meta timestamps stay on wall time
//! (`store::now_ms`): they are compared across processes. Tests run the app on
//! `test_support::VirtualClock`, which moves only when the test advances it.

use std::sync::Arc;
use std::time::Duration;

/// Hover poller period: the cursor is sampled this often while the island exists.
pub const HOVER_TICK: Duration = Duration::from_millis(80);
/// macOS tap poller period (a tap in the WidgetKit extension waits for it).
pub const ACTION_TICK: Duration = Duration::from_millis(100);

/// The plugin's clock.
pub trait Clock: Send + Sync + 'static {
    /// Now, in Unix ms.
    fn now_ms(&self) -> u64;
    /// Interim only (K1→K7): blocks a not-yet-converted thread (island hover, delayed
    /// dismissal, tap poller); a virtual clock blocks until a test advances it.
    fn sleep(&self, d: Duration);
}

/// Wall time and `thread::sleep`.
pub struct SystemClock;

impl Clock for SystemClock {
    fn now_ms(&self) -> u64 {
        crate::store::now_ms()
    }

    fn sleep(&self, d: Duration) {
        std::thread::sleep(d);
    }
}

/// Test seam of the island hover: the global cursor in physical px, `None` when there is
/// none (Wayland). Without one the runtime's cursor is read.
#[doc(hidden)]
pub trait Cursor: Send + Sync {
    /// The cursor position now.
    fn cursor(&self) -> Option<(f64, f64)>;
}

/// The time an app runs on: its clock, a cursor override and how the scheduler runs.
#[doc(hidden)]
#[derive(Clone)]
pub struct Time {
    pub clock: Arc<dyn Clock>,
    #[cfg_attr(mobile, allow(dead_code))]
    pub cursor: Option<Arc<dyn Cursor>>,
    pub mode: crate::schedule::Mode,
}

impl Default for Time {
    /// Production: wall time, the runtime's cursor, a scheduler thread.
    fn default() -> Self {
        Time {
            clock: Arc::new(SystemClock),
            cursor: None,
            mode: crate::schedule::Mode::Thread,
        }
    }
}
