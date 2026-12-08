---
name: tauri-widgets
description: Builds, reviews, configures and debugs native widgets with tauri-plugin-widgets (Tauri 2). One WidgetConfig JSON or typed JSX layout (defineWidget, defineActivity) drives iOS/macOS WidgetKit, Android Glance, the Windows Widgets Board and desktop webview windows; the plugin also runs live activities (iOS Live Activity and Dynamic Island, Android ongoing notification / Live Update, desktop island), Control Center controls and Android Quick Settings tiles, quick actions (Home Screen, app shortcuts, Dock menu, Windows jump list), APNs/FCM push via the tauri-plugin-widgets-push crate, an image store, widget secrets, local state, placement lifecycle events and the tauri-widgets CLI. Use when a Tauri app needs a home-screen or desktop widget, live activity, control, tile or quick action, when writing setWidgetConfig / setWidgetData / startActivity / setControls / JSX layout code or a push server, or when a widget shows nothing, is stale or fails to build.
metadata:
  author: s00d
  version: 1.1.0
---

# tauri-plugin-widgets

One layout (`WidgetConfig`) drives WidgetKit (iOS/macOS), Glance (Android), the Windows
Widgets Board (Adaptive Cards) and desktop webview windows. Load only the reference the
task needs.

## Ground truth

- Never write SwiftUI / Glance / XAML UI for widget content. Build `WidgetConfig` JSON (or
  JSX that compiles to it) and push it with `setWidgetConfig(config, { group?, widgetId? })`
  from `tauri-plugin-widgets-api`, or `app.widget().set_widget_config(...)` in Rust.
- Native code is only the generated extension shell: `npx tauri-widgets init` (iOS, macOS,
  Windows) writes it. Edit `MyWidget.swift` only to add widgets to the bundle
  (`TauriLiveActivity()`, `TauriControls()`, an instance widget), never to draw content.
- `widgetId` defaults to `"default"`, what the Swift / Kotlin templates read; on the JS side
  it must match the native widget's `widgetId`. `group` defaults to
  `plugins.widgets.appGroup`, itself `group.<identifier>` when unset.
- Before using an element or field, check [support](references/support.md): some cells are
  `degraded` / `unsupported` per platform.
- Validate with `npx tauri-widgets validate ./widget.json --platforms ios,android` and
  preview JSON with `npx tauri-widgets preview ./widget.json --watch`; JSX layouts preview
  live in the running app with `liveWidgets` ([JSX](references/jsx.md)).
- What changes while the app is closed belongs in the config (`entries`, `strings`,
  `source`, `state` + `set`), not in a JS timer. `startWidgetUpdater` only runs while the
  app runs.
- Placeholders `{{…}}` fill strings only (text, labels, URLs); `bind` sets typed fields
  (numbers, booleans) from a path.
- Live activity requests: always travel compressed (`{"n","z"}` envelope, ADR 0015)
  (deflate + base64); the content state must fit 4096 bytes and the request 64 KiB
  ([live activities](references/live-activities.md)).
- Register the plugin (`tauri_plugin_widgets::init()`) and `widgets:default` in capabilities
  for app windows; desktop widget windows (`createWidgetWindow`, the island) get only
  `widgets:renderer` in a capability of their own.

## Reference routing

| Task | Reference |
| --- | --- |
| Layout JSON, elements, style, every `WidgetConfig` field, `repeat` / `use` / `when` / `bind` / `set` | [layout.md](references/layout.md) |
| JSX layouts, `defineWidget` / `defineActivity` / `defineControl`, `Register`, `toJsx`, `liveWidgets`, JSX on servers | [jsx.md](references/jsx.md) |
| Platform support per element / feature | [support.md](references/support.md) |
| Scheduled states, localized strings, `setWidgetData`, widget-fetched `source`, refresh button | [dynamic.md](references/dynamic.md) |
| Local state (`state`, `set`, `setWidgetState`), placement lifecycle (`onWidgetLifecycle`) | [state-lifecycle.md](references/state-lifecycle.md) |
| Image store (`preloadImages`, `asset`), secrets in `source` headers | [images-secrets.md](references/images-secrets.md) |
| Same widget placed twice, `getActiveWidgets`, Apple Edit Widget picker | [instances.md](references/instances.md) |
| Live activities (Lock Screen, Dynamic Island, Android notification, desktop island) | [live-activities.md](references/live-activities.md) |
| Server push: APNs / FCM activities, WidgetKit and control reloads, tokens | [push.md](references/push.md) |
| Control Center controls, Quick Settings tiles, quick actions, jump list | [controls-quick-actions.md](references/controls-quick-actions.md) |
| Buttons, links, `onWidgetAction`, cold-start taps | [actions.md](references/actions.md) |
| Install, `init-*`, `--initial`, App Groups, signing, transport, `doctor`, `trace` | [setup.md](references/setup.md) |

Hosted docs for anything deeper: https://s00d.github.io/tauri-plugin-widgets/
