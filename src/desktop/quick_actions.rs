//! Tray-menu helper for quick actions (ADR 0010 C, "Tray menus"): the app owns its tray;
//! the plugin builds a menu from the current list, keeps it current and routes its clicks.
//!
//! ```ignore
//! TrayIconBuilder::with_id("main")
//!     .on_menu_event(|app, e| {
//!         tauri_plugin_widgets::quick_actions::handle_menu_event(app, e.id().as_ref());
//!     })
//!     .build(app)?;
//! // feature `tray`: the menu now follows every setQuickActions
//! tauri_plugin_widgets::quick_actions::attach_tray(app.handle(), "main")?;
//! ```

use tauri::menu::{Menu, MenuItem};
use tauri::{AppHandle, Runtime};

use crate::surfaces::{QuickActionShell, ShownQuickAction};

/// Prefix of the menu-item ids [`menu`] creates: `tauri-widgets-action:<id>`.
pub const MENU_ID_PREFIX: &str = "tauri-widgets-action:";

fn entries_of(items: &[ShownQuickAction]) -> Vec<(String, String)> {
    items
        .iter()
        .map(|q| (format!("{MENU_ID_PREFIX}{}", q.id), q.title.clone()))
        .collect()
}

/// `(menu id, title)` of every quick action shown now: the manifest's static items, then
/// the dynamic ones.
pub fn menu_entries<R: Runtime>(app: &AppHandle<R>) -> Vec<(String, String)> {
    entries_of(&crate::surfaces::current_shown(app))
}

/// A menu of `items` (ids as in [`menu_entries`]).
pub fn menu_of<R: Runtime>(
    app: &AppHandle<R>,
    items: &[ShownQuickAction],
) -> tauri::Result<Menu<R>> {
    let menu = Menu::new(app)?;
    for (id, title) in entries_of(items) {
        menu.append(&MenuItem::with_id(app, id, title, true, None::<&str>)?)?;
    }
    Ok(menu)
}

/// A menu of the current quick actions for the app's tray ([`attach_tray`] keeps one
/// current by itself).
pub fn menu<R: Runtime>(app: &AppHandle<R>) -> tauri::Result<Menu<R>> {
    menu_of(app, &crate::surfaces::current_shown(app))
}

/// Route a menu click: an id from [`menu`] becomes `widget-action { widgetId: "shortcut",
/// action: <id> }` (like `handle_args`); `false` for any other id (the app's own items).
pub fn handle_menu_event<R: Runtime>(app: &AppHandle<R>, menu_id: &str) -> bool {
    menu_id
        .strip_prefix(MENU_ID_PREFIX)
        .is_some_and(|id| crate::surfaces::deliver(app, id))
}

type OnChange<R> = Box<dyn Fn(&AppHandle<R>, &[ShownQuickAction]) + Send>;

/// The installed shell, then `f` with what it showed.
struct Notify<R: Runtime> {
    inner: Box<dyn QuickActionShell>,
    app: AppHandle<R>,
    f: OnChange<R>,
}

impl<R: Runtime> QuickActionShell for Notify<R> {
    fn show(&mut self, items: &[ShownQuickAction]) -> crate::Result<()> {
        self.inner.show(items)?;
        (self.f)(&self.app, items);
        Ok(())
    }
}

/// Call `f` with the shown list now and after every list the desktop shows from then on
/// (each successful `setQuickActions`), next to the platform surface.
pub fn on_change<R: Runtime>(
    app: &AppHandle<R>,
    f: impl Fn(&AppHandle<R>, &[ShownQuickAction]) + Send + 'static,
) -> crate::Result<()> {
    let app2 = app.clone();
    crate::surfaces::wrap_quick_action_shell(app, move |inner| {
        Box::new(Notify {
            inner,
            app: app2,
            f: Box::new(f),
        })
    })
}

/// Keep the menu of tray `tray_id` (the app's `TrayIconBuilder::with_id`) equal to the
/// quick-action list: set now and rebuilt on every `setQuickActions`, on the main thread.
/// Clicks still go through [`handle_menu_event`].
#[cfg(feature = "tray")]
pub fn attach_tray<R: Runtime>(
    app: &AppHandle<R>,
    tray_id: impl Into<String>,
) -> crate::Result<()> {
    let tray_id = tray_id.into();
    on_change(app, move |app, items| {
        let (handle, items, id) = (app.clone(), items.to_vec(), tray_id.clone());
        let _ = app.run_on_main_thread(move || {
            let Some(tray) = handle.tray_by_id(&id) else {
                log::warn!("quick actions: no tray \"{id}\"");
                return;
            };
            if let Err(e) = menu_of(&handle, &items).and_then(|m| tray.set_menu(Some(m))) {
                log::warn!("quick actions: tray menu: {e}");
            }
        });
    })
}
