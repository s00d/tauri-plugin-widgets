//! The app's virtual clock and fake cursor ([`VirtualClock`], in `test_support`) with the
//! helper names the stories call: time moves only when a test advances it, and the jobs
//! due then run before `advance` returns.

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

    /// Move time on: the jobs due by then run, and their events are sent when it returns.
    pub fn advance(&self, d: Duration) {
        tauri_plugin_widgets::test_support::advance(&self.app, &self.clock, d);
    }
}
