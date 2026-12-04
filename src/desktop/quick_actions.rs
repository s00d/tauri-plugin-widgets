//! Tray-menu helper for quick actions (ADR 0010 C, "Tray menus"): the app owns its tray;
//! the plugin builds a menu from the current list and routes its clicks.
//!
//! ```ignore
//! let menu = tauri_plugin_widgets::quick_actions::menu(app.handle())?;
//! TrayIconBuilder::new()
//!     .menu(&menu)
//!     .on_menu_event(|app, e| {
//!         tauri_plugin_widgets::quick_actions::handle_menu_event(app, e.id().as_ref());
//!     })
//!     .build(app)?;
//! ```

use tauri::menu::{Menu, MenuItem};
use tauri::{AppHandle, Runtime};

/// Prefix of the menu-item ids [`menu`] creates: `tauri-widgets-action:<id>`.
pub const MENU_ID_PREFIX: &str = "tauri-widgets-action:";

/// `(menu id, title)` of every quick action shown now: the manifest's static items, then
/// the dynamic ones.
pub fn menu_entries<R: Runtime>(app: &AppHandle<R>) -> Vec<(String, String)> {
    crate::surfaces::current_shown(app)
        .into_iter()
        .map(|q| (format!("{MENU_ID_PREFIX}{}", q.id), q.title))
        .collect()
}

/// A menu of the current quick actions for the app's tray. Build it again after
/// `setQuickActions` (the plugin keeps no menu handle).
pub fn menu<R: Runtime>(app: &AppHandle<R>) -> tauri::Result<Menu<R>> {
    let menu = Menu::new(app)?;
    for (id, title) in menu_entries(app) {
        menu.append(&MenuItem::with_id(app, id, title, true, None::<&str>)?)?;
    }
    Ok(menu)
}

/// Route a menu click: an id from [`menu`] becomes `widget-action { widgetId: "shortcut",
/// action: <id> }` (like `handle_args`); `false` for any other id (the app's own items).
pub fn handle_menu_event<R: Runtime>(app: &AppHandle<R>, menu_id: &str) -> bool {
    menu_id
        .strip_prefix(MENU_ID_PREFIX)
        .is_some_and(|id| crate::surfaces::deliver(app, id))
}
