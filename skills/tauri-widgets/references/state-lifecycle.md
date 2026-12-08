# Local state and placement lifecycle

## Local state (`state`, `set`)

A tap changes the widget without the app: `state` holds defaults, `set` on a `button`,
`toggle` or `link` writes them where the widget runs (WidgetKit AppIntent, Android widget
receiver, desktop window) and redraws.

```json
{
  "state": { "done": false, "cups": 0 },
  "small": { "type": "vstack", "children": [
    { "type": "toggle", "label": "Done", "isOn": false, "bind": { "isOn": "state.done" }, "set": { "done": "$toggle" } },
    { "type": "button", "label": "{{state.cups}} cups", "set": { "cups": "$inc" } }
  ] }
}
```

- `set` values: `"$toggle"`, `"$inc"` / `"$dec"`, `null` (back to default), any JSON value
  (strings may use placeholders). With `action` too, the action goes to the app after.
- Stored state merges over `state` per top-level key: widget-wide, then the placement's own.
- App side:

```ts
import { setWidgetState, getWidgetState, onWidgetStateChange } from "tauri-plugin-widgets-api";

await setWidgetState("tasks", { cups: "$inc" }); // same operators; null clears all
const state = await getWidgetState("tasks");      // defaults + stored
await onWidgetStateChange((e) => console.log(e)); // { group, widgetId, instance, state }
```

- `onWidgetStateChange` also delivers `set` taps queued while the app was not running,
  once each (a bare `listen("widget-state-changed")` gets them only after the 10 s fallback).
- iOS 17+ / macOS 14+, Android, desktop windows handle `set`; the Windows Widgets Board
  shows state but does not handle taps.

## Placement lifecycle

```ts
import { onWidgetLifecycle, setWidgetConfig, type WidgetConfig } from "tauri-plugin-widgets-api";

declare const defaultConfig: WidgetConfig;
const stop = await onWidgetLifecycle((e) => {
  // e.kind: "added" | "removed" | "resized" | "reconfigured"; e.previous on resized / reconfigured
  if (e.kind === "added") setWidgetConfig(defaultConfig, { group: e.group, widgetId: e.widgetId, instance: e.instance });
});
```

Events are the difference between `getActiveWidgets()` now and the last list the app saw
(kept in the app data dir), so the first subscribe after a cold start reports changes made
while the app was closed, once. Nothing is marked seen while no listener is attached.
`placement`: Android `appWidgetId`; WidgetKit `"<kind>|<family>#<n>"` (only added / removed,
no `instance`); desktop window label; Widgets Board id.

Docs: https://s00d.github.io/tauri-plugin-widgets/features/interactive, /features/instances
