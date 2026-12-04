# Controls and quick actions

- **Controls**: iOS 18+ / macOS 26+ Control Center, Lock Screen and Action button controls;
  Android Quick Settings tiles. `kind` is `button` or `toggle`. Windows / Linux: none (calls
  answer `Unsupported:`).
- **Quick actions**: Home Screen quick actions (iOS), app shortcuts (Android), Dock menu
  (macOS), taskbar jump list (Windows, feature `taskbar`), Linux `.desktop` actions, a tray
  menu (feature `tray`, `quick_actions::attach_tray`).

## Manifest (build time)

The control list is fixed at build time (one Swift type per control). Write
`src-tauri/tauri-widgets.controls.json` (`$schema`
`https://s00d.github.io/tauri-plugin-widgets/schemas/controls-manifest.v1.json`):

```json
{
  "controls": [
    { "id": "lights", "kind": "toggle", "displayName": "Lights", "title": "{{t.lights}}",
      "systemName": "lightbulb", "systemNameOn": "lightbulb.fill",
      "bind": { "isOn": "state.on" }, "state": { "on": false },
      "strings": { "en": { "lights": "Lights" } } },
    { "id": "door", "kind": "button", "displayName": "Garage door", "title": "Door",
      "systemName": "door.garage.open", "action": "open-door", "requiresAuth": true }
  ],
  "quickActions": [{ "id": "compose", "title": "New note", "systemName": "square.and.pencil" }]
}
```

Then `npx tauri-widgets controls` (`--dry-run` to preview; `init-ios` / `init-macos` run it):
copies it to `tauri.conf.json` (`plugins.widgets.controls`, Android tile slots in
`plugins.widgets.tiles`, max 4), writes `TauriControls.generated.swift`, the
`Info.ios.plist` quick-action block and the Android tile labels. Add `TauriControls()` to
the extension's `@main` `WidgetBundle` once (`if #available(iOS 18.0, *)`).

Fields: `title` / `valueLabel` resolve like widget text (`{{t.…}}`, `{{data.…}}`,
`{{state.…}}`); `tint`; `isOn` / `bind.isOn` (`state.<key>`); `action` + `payload`;
`set`; `open` (`{ url? }`); `requiresAuth`, `private`; `stateOf` (share a widget's state;
`configurable` picks an instance); `data`, `state`, `strings`, `defaultLocale`.

## Run time

```ts
import { setControls, reloadControls, setQuickActions, onWidgetAction, setWidgetState } from "tauri-plugin-widgets-api";

await setControls([{ id: "lights", kind: "toggle", title: "Kitchen", systemName: "lightbulb", bind: { isOn: "state.on" } }]);
await setWidgetState("control.lights", { on: true }); // controls use the widget state store
await reloadControls(["lights"]);
await setQuickActions([{ id: "timer", title: "Start timer", payload: 5 }]); // at most 15
await onWidgetAction((a) => {
  if (a.widgetId === "shortcut") console.log(a.action, a.payload);
  if (a.widgetId === "control.door") console.log("door");
});
```

- `setControls`: `id`, `kind`, `configurable` must match the manifest
  (`ControlShapeChanged:`). Error kinds: `Invalid:`, `UnknownControl:`, `ControlShapeChanged:`,
  `Unsupported:`.
- `getControls`, `getActiveControls` (placed), `getControlPushTokens` (iOS / macOS; server
  reload in [push](push.md)), `getQuickActions`, `pinQuickAction(id)` (Android).
- `requestAddControl(id)` (Android 13+): raw `StatusBarManager` code — `0` not added,
  `1` already added, `2` added, `1000`+ `TILE_ADD_REQUEST_ERROR_*`.
- Taps run without the app (AppIntent in the extension / tile service): state written,
  `action` queued for `onWidgetAction`. JSX: `defineControl` ([JSX](jsx.md)).

Docs: https://s00d.github.io/tauri-plugin-widgets/features/controls-quick-actions
