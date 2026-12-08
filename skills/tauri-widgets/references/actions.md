# Actions

- `button` / `toggle` / list rows with `action` emit `widget-action`; `link` / button `url`
  open URLs. `set` taps change local state without the app ([state](state-lifecycle.md)).
- Subscribe with `onWidgetAction(cb)` — it also delivers a tap that launched the app (the
  host holds queued taps until the first `poll_pending_actions`, which `onWidgetAction` makes
  right after subscribing — the gate opens even if that poll fails; fallback 10 s after start:
  mobile schedules a drain for that moment after a cold start). On macOS and Windows a host
  thread takes taps from the WidgetKit extension / Widgets Board store files every 100 ms.
- `pollPendingWidgetActions({ group?, streams? })`: `streams` `["action"]` (default) and / or
  `"state"`; `onWidgetAction` / `onWidgetStateChange` call it for you.
- Payload: `{ action, payload?, ts, widgetId, group }`. Activity buttons:
  `widgetId = "activity.<id>"`; controls `"control.<id>"`; quick actions `"shortcut"`
  ([controls](controls-quick-actions.md)).
- iOS interactive buttons need iOS 17 (AppIntents); Widgets Board uses `Action.Execute`.
- Desktop quick actions (jump list, Linux `.desktop`) launch the app with
  `--tauri-widgets-action=<id>`: call `tauri_plugin_widgets::handle_args(app.handle(), &args)`
  in `setup` and in the single-instance callback.
