//! Delivery commands: taps, lifecycle, receipts, trace. All async (ADR 0012 core 7): none
//! runs on the main thread.

use tauri::{AppHandle, Runtime, State};

use crate::error::Error;
use crate::outbox::Outgoing;

#[cfg(desktop)]
use crate::desktop::Widget;
#[cfg(mobile)]
use crate::mobile::Widget;

/// JavaScript reports a tap it handled itself (a desktop widget window): it goes out as
/// `widget-action`. A `group` that is not a valid group of this app is `Invalid`.
#[tauri::command]
pub async fn widget_action<R: Runtime>(
    _app: AppHandle<R>,
    widget: State<'_, Widget<R>>,
    action: String,
    payload: Option<String>,
    widget_id: Option<String>,
    group: Option<String>,
    instance: Option<String>,
) -> Result<bool, Error> {
    let group = widget
        .resolve_group(group.as_deref())
        .map_err(|e| Error::Invalid(e.to_string()))?;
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
    widget.send([Outgoing::new("widget-action", data)]);
    Ok(true)
}

/// Take the queued envelopes of the streams JavaScript listens to. `streams` (`"action"`,
/// `"state"`; default `["action"]`) opens those streams of the calling page first:
/// `onWidgetAction` opens `action`, `onWidgetStateChange` opens `state` (ADR 0011 I5; a
/// reload of the page closes them again, ADR 0012 core 8). Taps come back to the caller
/// when it asked for `action`, else as `widget-action` events; `$state` envelopes always
/// go out as `widget-state-changed`.
#[tauri::command]
pub async fn poll_pending_actions<R: Runtime>(
    webview: tauri::Webview<R>,
    widget: State<'_, Widget<R>>,
    group: Option<String>,
    streams: Option<Vec<String>>,
) -> Result<Vec<crate::WidgetActionEnvelope>, Error> {
    use crate::store::Stream;
    let streams = match streams {
        None => vec![Stream::Action],
        Some(names) => names
            .iter()
            .map(|n| Stream::parse(n))
            .collect::<Result<Vec<_>, _>>()?,
    };
    // JavaScript listens even if this poll fails (e.g. no App Group configured yet).
    for s in &streams {
        widget.open_stream(webview.label(), *s);
    }
    let group = widget.resolve_group(group.as_deref())?;
    let wants_taps = streams.contains(&Stream::Action);
    let actions = widget.poll_pending_actions(&group)?;
    let (taps, events): (Vec<_>, Vec<_>) = actions
        .into_iter()
        .partition(|env| wants_taps && Stream::of(env) == Stream::Action);
    widget.send(events.iter().map(crate::store::outgoing));
    Ok(taps)
}

/// Placement lifecycle (ADR 0008 §2): `listener: "add"` counts a `widget-lifecycle`
/// listener of `group` and emits what changed since the snapshot the app last acknowledged
/// (then acks the current one); `"remove"` uncounts it; none is a wake that syncs only a
/// listened group. Returns how many events went out.
#[tauri::command]
pub async fn sync_widget_lifecycle<R: Runtime>(
    webview: tauri::Webview<R>,
    widget: State<'_, Widget<R>>,
    group: Option<String>,
    listener: Option<String>,
) -> Result<usize, Error> {
    let change = crate::lifecycle::ListenerChange::parse(listener.as_deref())?;
    let group = widget.resolve_group(group.as_deref())?;
    // Counted per page: a reload that skips unlisten drops them (`page_load_started`).
    widget.sync_lifecycle(&group, change.map(|c| (c, webview.label())))
}

#[tauri::command]
pub async fn report_receipt<R: Runtime>(
    _app: AppHandle<R>,
    widget: State<'_, Widget<R>>,
    mut receipt: crate::receipt::WidgetRenderReceipt,
) -> Result<bool, Error> {
    // The group feeds the macOS tap poll: only the app's own group is accepted.
    receipt.group = widget.resolve_group(Some(&receipt.group))?;
    widget.report_receipt(receipt)
}

#[tauri::command]
pub async fn get_widget_diagnostics<R: Runtime>(
    _app: AppHandle<R>,
    widget: State<'_, Widget<R>>,
    group: Option<String>,
) -> Result<Vec<crate::receipt::WidgetRenderReceipt>, Error> {
    let group = widget.resolve_group(group.as_deref())?;
    widget.get_widget_diagnostics(&group)
}

#[tauri::command]
pub async fn get_widget_trace<R: Runtime>(
    _app: AppHandle<R>,
    widget: State<'_, Widget<R>>,
    group: Option<String>,
    since_ms: Option<u64>,
) -> Result<crate::trace::WidgetTrace, Error> {
    let group = widget.resolve_group(group.as_deref())?;
    widget.get_widget_trace(&group, since_ms)
}

#[tauri::command]
pub async fn flush_widget_trace<R: Runtime>(
    _app: AppHandle<R>,
    widget: State<'_, Widget<R>>,
) -> Result<bool, Error> {
    widget.flush_widget_trace()
}
