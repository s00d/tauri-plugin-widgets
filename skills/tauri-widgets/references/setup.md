# Setup

```bash
pnpm tauri add tauri-plugin-widgets
pnpm add tauri-plugin-widgets-api
npx tauri-widgets init        # detects platforms → init-ios / init-macos / init-windows
npx tauri-widgets doctor      # checks App Groups, signing, transport
```

- App Group: `plugins.widgets.appGroup` is optional (default `group.<identifier>`); the same
  group goes in the app and the extension entitlements (`init-*` write them).
- macOS transport: `widgetContainer` by default (works ad-hoc), `appGroup` for sandboxed
  App Store builds (`npx tauri-widgets signing --apply`). iOS: `appGroup`.
- `init-*` options: `--asset <file>` (SVG / PNG into the extension's asset catalog for
  `image.asset`), `--initial <file>` (bundled default config shown before the app first
  writes one; bare config or `{ widgets: {id: config}, activities: {name: template} }`;
  Android: `src-tauri/gen/android/app/src/main/assets/tauri-widgets/initial.json`),
  `init-ios --control-push` (push entitlement for server control reloads). Every writing
  command takes `--dry-run`.
- `npx tauri-widgets controls` applies the controls manifest ([controls](controls-quick-actions.md)).
- `preview` in a config (sample data) shows only in the widget gallery / picker.
- Android: provider sizes in `android/src/main/res/xml`; `setRegisterWidget` / `requestWidget` to pin.
- Desktop: `createWidgetWindow({ label, width, height, group, widgetId, size })` without
  `url` uses the built-in renderer; give the window labels `widgets:renderer` in a capability.
- Debug delivery: `WIDGET_DEBUG=1`, `npx tauri-widgets trace --follow`, `getWidgetDiagnostics()`.
- Cargo features: default `linux`, `image-prefetch`, `taskbar`; opt-in `rasterize`,
  `notify`, `tray`, `workerw`, `layer-shell`, `macos-private-api`.

Docs: https://s00d.github.io/tauri-plugin-widgets/guide/setup, /guide/cli
