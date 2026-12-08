//! Time of the plugin (ADR 0012 §3): one [`Clock`](crate::clock::Clock) per app. Deadlines and elapsed times
//! (the scheduler, the listener gate, fetch due, the mobile reload throttle) read its
//! monotonic time (`Widget::mono_ms`), so a wall clock set back stalls no timer. Wall time
//! (`Widget::now_ms`) only stamps and renders (`{{time}}`, `staleAt`, receipts); store meta
//! timestamps stay on `store::now_ms`: they are compared across processes. Tests run the
//! app on `test_support::VirtualClock`, which moves only when the test advances it.

use std::sync::Arc;
use std::time::Duration;

/// Hover poller period: the cursor is sampled this often while the island exists.
pub const HOVER_TICK: Duration = Duration::from_millis(80);
/// Tap poll period (macOS / Windows; a tap in the WidgetKit extension waits for it).
pub const ACTION_TICK: Duration = Duration::from_millis(100);

/// The plugin's clock.
pub trait Clock: Send + Sync + 'static {
    /// Wall time now, in Unix ms: stamps and rendering only.
    fn now_ms(&self) -> u64;
    /// Monotonic time now, in ms from an arbitrary origin: deadlines and elapsed times.
    fn mono_ms(&self) -> u64;
}

/// Wall time and the process's monotonic clock.
pub struct SystemClock;

impl Clock for SystemClock {
    fn now_ms(&self) -> u64 {
        crate::store::now_ms()
    }

    fn mono_ms(&self) -> u64 {
        static ORIGIN: std::sync::OnceLock<std::time::Instant> = std::sync::OnceLock::new();
        ORIGIN
            .get_or_init(std::time::Instant::now)
            .elapsed()
            .as_millis() as u64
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
