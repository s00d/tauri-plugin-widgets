//! Window and placement commands: widget windows, active placements, source refresh.

use tauri::{AppHandle, Runtime, State};

use crate::error::Error;
use crate::group::{validate_instance_id, validate_widget_id};
use crate::models::WidgetWindowConfig;
use crate::store::ActiveWidget;

#[cfg(desktop)]
use crate::desktop::Widget;
#[cfg(mobile)]
use crate::mobile::Widget;

#[tauri::command]
pub async fn set_register_widget<R: Runtime>(
    _app: AppHandle<R>,
    widget: State<'_, Widget<R>>,
    widgets: Vec<String>,
) -> Result<bool, Error> {
    widget.set_register_widget(widgets)
}

#[tauri::command]
pub async fn request_widget<R: Runtime>(
    _app: AppHandle<R>,
    widget: State<'_, Widget<R>>,
) -> Result<bool, Error> {
    widget.request_widget()
}

#[tauri::command]
pub async fn create_widget_window<R: Runtime>(
    _app: AppHandle<R>,
    widget: State<'_, Widget<R>>,
    mut config: WidgetWindowConfig,
) -> Result<bool, Error> {
    if let Some(id) = config.widget_id.as_deref() {
        validate_widget_id(id)?;
    }
    // Blank means none (the label is the placement), like every other command.
    config.instance = validate_instance_id(config.instance.as_deref())?.map(String::from);
    // Built-in renderer reads this group; default it like every other command.
    if config.url.as_deref().is_none_or(str::is_empty) || config.group.is_some() {
        config.group = Some(widget.resolve_group(config.group.as_deref())?);
    }
    widget.create_widget_window(config)
}

#[tauri::command]
pub async fn close_widget_window<R: Runtime>(
    _app: AppHandle<R>,
    widget: State<'_, Widget<R>>,
    label: String,
) -> Result<bool, Error> {
    widget.close_widget_window(&label)
}

/// Widgets placed right now (see [`ActiveWidget`]).
#[tauri::command]
pub async fn get_active_widgets<R: Runtime>(
    _app: AppHandle<R>,
    widget: State<'_, Widget<R>>,
    group: Option<String>,
) -> Result<Vec<ActiveWidget>, Error> {
    let group = widget.resolve_group(group.as_deref())?;
    widget.get_active_widgets(&group)
}

/// The `refresh: "source"` tap of a desktop widget window (ADR 0008 §5):
/// `started` | `throttled` | `no-source` | `secret-missing`.
#[tauri::command]
pub async fn refresh_widget_source<R: Runtime>(
    _app: AppHandle<R>,
    widget: State<'_, Widget<R>>,
    widget_id: String,
    instance: Option<String>,
    group: Option<String>,
) -> Result<&'static str, Error> {
    let group = widget.resolve_group(group.as_deref())?;
    validate_widget_id(&widget_id)?;
    let instance = validate_instance_id(instance.as_deref())?;
    widget.refresh_widget_source(&group, &widget_id, instance)
}
