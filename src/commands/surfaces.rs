//! Controls and quick-action commands (ADR 0010; bodies in `crate::surfaces`).

use tauri::{AppHandle, Runtime, State};

use crate::error::Error;

#[cfg(desktop)]
use crate::desktop::Widget;
#[cfg(mobile)]
use crate::mobile::Widget;

// ---- controls and quick actions (ADR 0010; bodies in `crate::surfaces`) ----------------------

use crate::surfaces::Surfaces;

#[tauri::command]
pub async fn set_controls<R: Runtime>(
    _app: AppHandle<R>,
    widget: State<'_, Widget<R>>,
    surfaces: State<'_, Surfaces>,
    controls: Vec<crate::models::ControlConfig>,
    group: Option<String>,
) -> Result<bool, Error> {
    let group = widget.resolve_group(group.as_deref())?;
    crate::surfaces::set_controls(widget.inner(), &surfaces, &group, &controls)
}

#[tauri::command]
pub async fn get_controls<R: Runtime>(
    _app: AppHandle<R>,
    widget: State<'_, Widget<R>>,
    surfaces: State<'_, Surfaces>,
    group: Option<String>,
) -> Result<Vec<crate::models::ControlConfig>, Error> {
    let group = widget.resolve_group(group.as_deref())?;
    crate::surfaces::get_controls(widget.inner(), &surfaces, &group)
}

#[tauri::command]
pub async fn reload_controls<R: Runtime>(
    _app: AppHandle<R>,
    widget: State<'_, Widget<R>>,
    surfaces: State<'_, Surfaces>,
    ids: Option<Vec<String>>,
) -> Result<bool, Error> {
    crate::surfaces::reload_controls(widget.inner(), &surfaces, ids.as_deref())
}

#[tauri::command]
pub async fn get_active_controls<R: Runtime>(
    _app: AppHandle<R>,
    widget: State<'_, Widget<R>>,
    group: Option<String>,
) -> Result<Vec<crate::surfaces::ActiveControl>, Error> {
    let group = widget.resolve_group(group.as_deref())?;
    crate::surfaces::get_active_controls(widget.inner(), &group)
}

#[tauri::command]
pub async fn request_add_control<R: Runtime>(
    _app: AppHandle<R>,
    widget: State<'_, Widget<R>>,
    surfaces: State<'_, Surfaces>,
    id: String,
) -> Result<i64, Error> {
    crate::surfaces::request_add_control(widget.inner(), &surfaces, &id)
}

#[tauri::command]
pub async fn get_control_push_tokens<R: Runtime>(
    _app: AppHandle<R>,
    widget: State<'_, Widget<R>>,
    group: Option<String>,
) -> Result<Vec<crate::surfaces::ControlPushToken>, Error> {
    let group = widget.resolve_group(group.as_deref())?;
    crate::surfaces::get_control_push_tokens(widget.inner(), &group)
}

#[tauri::command]
pub async fn set_quick_actions<R: Runtime>(
    _app: AppHandle<R>,
    widget: State<'_, Widget<R>>,
    surfaces: State<'_, Surfaces>,
    items: Vec<crate::models::QuickAction>,
) -> Result<bool, Error> {
    crate::surfaces::set_quick_actions(widget.inner(), &surfaces, &items)
}

#[tauri::command]
pub async fn get_quick_actions<R: Runtime>(
    _app: AppHandle<R>,
    widget: State<'_, Widget<R>>,
) -> Result<Vec<crate::models::QuickAction>, Error> {
    crate::surfaces::get_quick_actions(widget.inner())
}

#[tauri::command]
pub async fn pin_quick_action<R: Runtime>(
    _app: AppHandle<R>,
    widget: State<'_, Widget<R>>,
    id: String,
) -> Result<bool, Error> {
    crate::surfaces::pin_quick_action(widget.inner(), &id)
}

/// iOS: the Apple Watch mirror state `{ supported, paired, watchAppInstalled, mirroring,
/// lastError }` (`plugins.widgets.watch`). Elsewhere every field is false and `lastError`
/// null; never fails. The native half ships with the iOS watch bridge.
#[tauri::command]
pub async fn get_watch_status<R: Runtime>(
    _app: AppHandle<R>,
    widget: State<'_, Widget<R>>,
) -> Result<crate::surfaces::WatchStatus, Error> {
    crate::surfaces::get_watch_status(widget.inner())
}
