//! Delivery commands: taps, lifecycle, receipts, trace.

use tauri::{AppHandle, Emitter, Runtime, State};

use crate::error::Error;

#[cfg(desktop)]
use crate::desktop::Widget;
#[cfg(mobile)]
use crate::mobile::Widget;

#[tauri::command]
pub fn widget_action<R: Runtime>(
    app: AppHandle<R>,
    widget: State<'_, Widget<R>>,
    action: String,
    payload: Option<String>,
    widget_id: Option<String>,
    group: Option<String>,
    instance: Option<String>,
) -> Result<bool, Error> {
    let group = widget.resolve_group(group.as_deref()).unwrap_or_default();
    let mut data = serde_json::json!({
        "action": action,
        "payload": payload,
        "ts": crate::store::now_ms(),
        "widgetId": widget_id.unwrap_or_default(),
        "group": group,
    });
    if let Some(instance) = instance {
        data["instance"] = instance.into();
    }
    app.emit("widget-action", data)
        .map_err(|e| Error::new(format!("emit widget-action: {e}")))?;
    Ok(true)
}

/// Drain the queued envelopes of the streams JavaScript listens to. `streams` (`"action"`,
/// `"state"`; default `["action"]`) opens those streams first: `onWidgetAction` opens
/// `action`, `onWidgetStateChange` opens `state` (ADR 0011 I5). Taps come back to the
/// caller when it asked for `action`, else as `widget-action` events; `$state` envelopes
/// always go out as `widget-state-changed`.
#[tauri::command]
pub async fn poll_pending_actions<R: Runtime>(
    app: AppHandle<R>,
    widget: State<'_, Widget<R>>,
    group: Option<String>,
    streams: Option<Vec<String>>,
) -> Result<Vec<crate::WidgetActionEnvelope>, Error> {
    use crate::store::Stream;
    let streams = match streams {
        None => vec![Stream::Action],
        Some(names) => names
            .iter()
            .map(|n| match n.as_str() {
                "action" => Ok(Stream::Action),
                "state" => Ok(Stream::State),
                other => Err(Error::new(format!(
                    "unknown stream \"{other}\": \"action\" or \"state\""
                ))),
            })
            .collect::<Result<Vec<_>, _>>()?,
    };
    // JavaScript listens even if this poll fails (e.g. no App Group configured yet).
    for s in &streams {
        widget.mark_stream_ready(*s);
    }
    let group = widget.resolve_group(group.as_deref())?;
    let wants_taps = streams.contains(&Stream::Action);
    let mut actions = widget.poll_pending_actions(&group)?;
    actions.retain(|env| match crate::store::state_event(env) {
        Some(ev) => {
            let _ = app.emit("widget-state-changed", ev);
            false
        }
        None if !wants_taps => {
            let _ = app.emit("widget-action", env);
            false
        }
        None => true,
    });
    Ok(actions)
}

/// Placement lifecycle (ADR 0008 §2): `listener: "add"` counts a `widget-lifecycle`
/// listener of `group` and emits what changed since the snapshot the app last acknowledged
/// (then acks the current one); `"remove"` uncounts it; none is a wake that syncs only a
/// listened group. Returns how many events went out.
#[tauri::command]
pub async fn sync_widget_lifecycle<R: Runtime>(
    _app: AppHandle<R>,
    webview: tauri::Webview<R>,
    widget: State<'_, Widget<R>>,
    group: Option<String>,
    listener: Option<String>,
) -> Result<usize, Error> {
    let change = crate::lifecycle::ListenerChange::parse(listener.as_deref())?;
    let group = widget.resolve_group(group.as_deref())?;
    // Counted per page: a reload that skips unlisten drops them (`forget_lifecycle_listeners`).
    widget.sync_lifecycle(&group, change.map(|c| (c, webview.label())))
}

#[tauri::command]
pub fn report_receipt<R: Runtime>(
    _app: AppHandle<R>,
    widget: State<'_, Widget<R>>,
    mut receipt: crate::receipt::WidgetRenderReceipt,
) -> Result<bool, Error> {
    // The group feeds the macOS action poller: only the app's own group is accepted.
    receipt.group = widget.resolve_group(Some(&receipt.group))?;
    widget.report_receipt(receipt)
}

#[tauri::command]
pub fn get_widget_diagnostics<R: Runtime>(
    _app: AppHandle<R>,
    widget: State<'_, Widget<R>>,
    group: Option<String>,
) -> Result<Vec<crate::receipt::WidgetRenderReceipt>, Error> {
    let group = widget.resolve_group(group.as_deref())?;
    widget.get_widget_diagnostics(&group)
}

#[tauri::command]
pub fn get_widget_trace<R: Runtime>(
    _app: AppHandle<R>,
    widget: State<'_, Widget<R>>,
    group: Option<String>,
    since_ms: Option<u64>,
) -> Result<crate::trace::WidgetTrace, Error> {
    let group = widget.resolve_group(group.as_deref())?;
    widget.get_widget_trace(&group, since_ms)
}

#[tauri::command]
pub fn flush_widget_trace<R: Runtime>(
    _app: AppHandle<R>,
    widget: State<'_, Widget<R>>,
) -> Result<bool, Error> {
    widget.flush_widget_trace()
}
