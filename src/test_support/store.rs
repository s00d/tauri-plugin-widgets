//! Store seams (ADR 0012 structure 8: moved out of `Widget`).

use tauri::{AppHandle, Runtime};

/// The next store access sweeps the sibling transports, as it would 30 s later (macOS;
/// nothing elsewhere).
pub fn expire_sweeps<R: Runtime>(app: &AppHandle<R>) {
    #[cfg(target_os = "macos")]
    {
        use tauri::Manager;
        app.state::<crate::Widget<R>>().expire_sweeps();
    }
    #[cfg(not(target_os = "macos"))]
    let _ = app;
}
