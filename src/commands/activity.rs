//! Live activity commands.

use tauri::{AppHandle, Runtime, State};

use crate::error::Error;
use crate::group::validate_widget_id;
use crate::models::{ActivityContent, ActivityHandle};

#[cfg(desktop)]
use crate::desktop::Widget;
#[cfg(mobile)]
use crate::mobile::Widget;

/// Store a Live Activity layout under `name` (`activity-template:{name}`): activities
/// with `template: name` then send only `data`. `null` removes it.
#[tauri::command]
pub async fn register_activity_template<R: Runtime>(
    _app: AppHandle<R>,
    widget: State<'_, Widget<R>>,
    name: String,
    layout: serde_json::Value,
    group: Option<String>,
) -> Result<bool, Error> {
    let group = widget.resolve_group(group.as_deref())?;
    validate_widget_id(&name)?;
    let raw = match &layout {
        serde_json::Value::Null => String::new(),
        serde_json::Value::Object(slots) => {
            for slot in crate::models::ACTIVITY_SLOTS {
                if let Some(el) = slots.get(slot) {
                    crate::models::reject_state(el)?;
                }
            }
            serde_json::to_string(&layout)?
        }
        _ => return Err(Error::new("activity template must be an object or null")),
    };
    if raw.len() > crate::resolve::MAX_SOURCE_BYTES {
        return Err(Error::new(format!(
            "activity template is {} bytes; the limit is {}",
            raw.len(),
            crate::resolve::MAX_SOURCE_BYTES
        )));
    }
    widget.set_items(&crate::store::activity_template_key(&name), &raw, &group)
}

/// Fill (or not) and validate what a surface receives. A templated request is checked as
/// sent (only its data counts toward 4 KiB) and passed on unresolved: every renderer
/// (desktop window and island page, the native ones) resolves it at render time.
fn prepare_activity(content: ActivityContent) -> Result<ActivityContent, Error> {
    let content = if content.template.is_some() {
        content
    } else {
        content.filled()
    };
    content.validate()?;
    crate::capabilities::log_activity_capabilities(&content);
    Ok(content)
}

/// Start (or update, when the id runs) a live activity.
#[tauri::command]
pub async fn start_activity<R: Runtime>(
    _app: AppHandle<R>,
    widget: State<'_, Widget<R>>,
    content: ActivityContent,
    group: Option<String>,
) -> Result<ActivityHandle, Error> {
    let group = widget.resolve_group(group.as_deref())?;
    let content = prepare_activity(content)?;
    widget.start_activity(content, &group)
}

/// Replace the content of a running live activity.
#[tauri::command]
pub async fn update_activity<R: Runtime>(
    _app: AppHandle<R>,
    widget: State<'_, Widget<R>>,
    content: ActivityContent,
    group: Option<String>,
) -> Result<bool, Error> {
    let group = widget.resolve_group(group.as_deref())?;
    let content = prepare_activity(content)?;
    widget.update_activity(content, &group)
}

/// End a live activity; `dismissAfterMs` keeps the final state visible that long.
/// `content` is the final state; `dismissalPolicy` `"default"` | `"immediate"`
/// (`dismissAfterMs` wins). Android shows the final content and removes the notification
/// after `dismissAfterMs` (`default`: 4 h; `immediate` or neither: at once; API 24-25 keep it
/// until swiped); a push `end` removes it at once.
#[tauri::command]
#[allow(clippy::too_many_arguments)]
pub async fn end_activity<R: Runtime>(
    _app: AppHandle<R>,
    widget: State<'_, Widget<R>>,
    id: String,
    dismiss_after_ms: Option<u64>,
    content: Option<ActivityContent>,
    dismissal_policy: Option<String>,
    group: Option<String>,
) -> Result<bool, Error> {
    validate_widget_id(&id)?;
    if let Some(p) = dismissal_policy.as_deref() {
        if !matches!(p, "default" | "immediate") {
            return Err(Error::new(
                "dismissalPolicy must be \"default\" or \"immediate\"",
            ));
        }
    }
    let content = match content {
        Some(c) => {
            if c.id != id {
                return Err(Error::new("final content id must match the activity id"));
            }
            let group = widget.resolve_group(group.as_deref())?;
            Some((prepare_activity(c)?, group))
        }
        None => None,
    };
    #[cfg(mobile)]
    {
        widget.end_activity_with(
            &id,
            dismiss_after_ms,
            content.as_ref().map(|(c, _)| c),
            dismissal_policy.as_deref(),
        )
    }
    // Desktop: show the final content, then close (immediate = no delay).
    #[cfg(desktop)]
    {
        if let Some((c, group)) = content {
            // A missing template fails before anything ends, as in `start` / `update`.
            widget.activity_template(&c, &group)?;
            // A running activity whose final content fails is not ended: the caller gets the
            // error and can retry. One that does not run ends as `false` below.
            if let Err(e) = widget.update_activity(c, &group) {
                if widget.list_activities()?.contains(&id) {
                    return Err(e);
                }
            }
        }
        let delay =
            dismiss_after_ms.or((dismissal_policy.as_deref() == Some("immediate")).then_some(0));
        widget.end_activity(&id, delay)
    }
}

/// iOS 17.2+ push-to-start token (hex) for your APNs server; `null` elsewhere / not yet issued.
#[tauri::command]
pub async fn get_activity_push_to_start_token<R: Runtime>(
    _app: AppHandle<R>,
    widget: State<'_, Widget<R>>,
) -> Result<Option<String>, Error> {
    widget.activity_push_to_start_token()
}

/// iOS: the last APNs push token of the running activity `id` (hex), kept from the moment
/// iOS issued it, so a token issued before the app listened is not lost; `null` elsewhere
/// or before iOS issued one.
#[tauri::command]
pub async fn get_activity_push_token<R: Runtime>(
    _app: AppHandle<R>,
    widget: State<'_, Widget<R>>,
    id: String,
) -> Result<Option<String>, Error> {
    validate_widget_id(&id)?;
    #[cfg(mobile)]
    {
        widget.activity_push_token(&id)
    }
    #[cfg(desktop)]
    {
        let _ = widget;
        Ok(None)
    }
}

/// Android 16+: whether ongoing activity notifications may be promoted to Live Updates
/// (status-bar chip, lock screen). `true` where the question does not apply.
#[tauri::command]
pub async fn can_promote_activities<R: Runtime>(
    _app: AppHandle<R>,
    widget: State<'_, Widget<R>>,
) -> Result<bool, Error> {
    widget.can_promote_activities()
}

/// May activities show: `granted`, `denied`, `prompt` or `prompt-with-rationale` (Android 13+
/// POST_NOTIFICATIONS; iOS Live Activities setting; `granted` on desktop).
#[tauri::command]
pub async fn check_activity_permission<R: Runtime>(
    _app: AppHandle<R>,
    widget: State<'_, Widget<R>>,
) -> Result<tauri::plugin::PermissionState, Error> {
    widget.activity_permission(false)
}

/// Android 13+: shows the POST_NOTIFICATIONS prompt when the state is `prompt`; answers the
/// state after it. Elsewhere the same answer as [`check_activity_permission`].
#[tauri::command]
pub async fn request_activity_permission<R: Runtime>(
    _app: AppHandle<R>,
    widget: State<'_, Widget<R>>,
) -> Result<tauri::plugin::PermissionState, Error> {
    widget.activity_permission(true)
}

/// Android: opens the system setting that allows Live Updates for this app. `false` when
/// there is no such screen (other platforms, older Android).
#[tauri::command]
pub async fn open_activity_promotion_settings<R: Runtime>(
    _app: AppHandle<R>,
    widget: State<'_, Widget<R>>,
) -> Result<bool, Error> {
    widget.open_activity_promotion_settings()
}

/// Ids of the running live activities this app started.
#[tauri::command]
pub async fn list_activities<R: Runtime>(
    _app: AppHandle<R>,
    widget: State<'_, Widget<R>>,
) -> Result<Vec<String>, Error> {
    widget.list_activities()
}

/// Desktop activity island page → host: `expanded` grows / shrinks the island (hover,
/// click), `focus` brings a minimal activity to the pill, `expanded_height` fits the
/// expanded pill to its content. Returns what the island shows (`null` on mobile or
/// without an island). Used by the built-in renderer.
#[tauri::command]
pub async fn activity_island<R: Runtime>(
    _app: AppHandle<R>,
    widget: State<'_, Widget<R>>,
    expanded: Option<bool>,
    focus: Option<String>,
    expanded_height: Option<f64>,
) -> Result<Option<serde_json::Value>, Error> {
    #[cfg(desktop)]
    {
        widget.activity_island(expanded, focus.as_deref(), expanded_height)
    }
    #[cfg(mobile)]
    {
        let _ = (widget, expanded, focus, expanded_height);
        Ok(None)
    }
}
