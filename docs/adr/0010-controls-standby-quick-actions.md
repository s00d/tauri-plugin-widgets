# 0010 — Controls, StandBy, quick actions

Status: Accepted

## Context

The plugin draws widgets ([0001](0001-render-time-resolution.md), [0002](0002-placement-instances.md))
and live activities ([0004](0004-live-activities.md), [0007](0007-activity-push-env-jsx.md)) from
data. Four more system surfaces exist on Apple platforms, each with a near equivalent elsewhere:

| Surface | Apple API (docs) | Closest elsewhere |
| --- | --- | --- |
| Control Center / Lock Screen / Action button controls | `ControlWidget`, `ControlWidgetButton` / `ControlWidgetToggle`, `StaticControlConfiguration` / `AppIntentControlConfiguration`, `ControlValueProvider`, `ControlCenter.shared.reloadControls(ofKind:)`. iOS / iPadOS / Mac Catalyst 18, **macOS 26** (Control Center and menu bar), watchOS 26 | Android Quick Settings tiles (`TileService`, API 24; `StatusBarManager.requestAddTileService`, API 33). Windows / Linux: no third-party quick-settings API |
| StandBy | not a separate API: iPhone StandBy shows the `systemSmall` widget scaled up, background removed, `vibrant` in night mode; activities read `isActivityFullscreen` | Android: `widgetCategory="keyguard"` (already set) |
| Home Screen quick actions | `UIApplicationShortcutItem` (dynamic, `UIApplication.shortcutItems`), `UIApplicationShortcutItems` in Info.plist (static) | Android app shortcuts (`ShortcutManagerCompat`, static `shortcuts.xml`, dynamic, pinned). macOS: Dock menu (`applicationDockMenu(_:)`). Windows: jump-list tasks, thumbnail toolbar (≤ 7 buttons). Linux: `.desktop` `Actions` (static). Tray menus: app-owned |

Facts this design rests on (Apple docs, Android docs, and **proofs**: small Swift files
type-checked with `swiftc -typecheck` against the iOS 18 simulator and macOS 26 SDKs, Xcode SDK 27.2;
the scratch files were removed):

- A control is one Swift type per control: `ControlWidget` needs `init()`, its template is chosen
  at compile time — `ControlWidgetTemplateBuilder` rejects `if/else` (**proof**: `swiftc -typecheck`
  fails with "closure containing control flow statement cannot be used with result builder").
  So *button vs toggle* and *static vs configurable* are compile-time per control.
- Inside that type everything else is runtime: `kind` may be a computed string, the template may
  come from a library function, title / symbol / tint / value label are ordinary values, and a
  nested `WidgetBundle().body` and `if #available(iOS 18, macOS 26, *)` inside a bundle with an
  iOS 17 / macOS 14 deployment target compile (**proof**, iOS 18 sim and macOS 26 SDK 27.2).
- Templates take only symbol images (SF Symbols or custom symbols), text and `tint` (docs:
  `ControlWidget`, `ControlWidgetTemplate`). No arbitrary layout, no raster images.
- The system re-reads a control after its intent's `perform()` returns, after
  `ControlCenter.reloadControls(ofKind:)` / `reloadAllControls()`, and after an APNs push with
  `apns-push-type: controls` to a control registered with `.pushHandler` (docs). Value comes from
  `ControlValueProvider.currentValue()` (async; may read the App Group); `previewValue` is the
  gallery value.
- Buttons take any `AppIntent` / `OpenIntent`; toggles take a `SetValueIntent` whose `value` is the
  new state (docs). Opening the app needs an `OpenIntent` whose type is a member of **both** the
  app and the extension target (docs). `OpenURLIntent` opens a *universal link* (docs; custom
  schemes: suspected). On macOS 26, `OpenURLIntent`, `openAppWhenRun = true` and
  `supportedModes = .foreground` all typecheck in an app extension (**proof**,
  `target/logs/adr10-q5-typecheck.log`); their runtime behaviour is unproven (open item).
- Security knobs: `authenticationPolicy = .requiresAuthentication` on the intent, `privacySensitive()`
  on the template; Action-button hint `controlWidgetActionHint`; momentary
  `controlWidgetStatus` (docs).
- Quick actions: static ones are shown first, then dynamic up to a system limit; icons are
  `UIApplicationShortcutIcon(type:)`, `(systemImageName:)` (SF Symbol) or a template image (docs).
  Delivery: `application(_:performActionFor:completionHandler:)`, or with scenes the connection
  options / `windowScene(_:performActionFor:)` (docs).
- Tauri iOS: tao's app delegate (`AppDelegate`, tao 0.37.3) implements neither
  `performActionForShortcutItem` nor its scene variant (source read). **Proof**
  (`target/logs/adr10-q3-build.log`, `adr10-q3-simlog.log`, iOS 27 SDK): tao apps always run the
  UIScene lifecycle, even without `UIApplicationSceneManifest`; the app-delegate
  `application:performActionForShortcutItem:` is never called and `launchOptions` has no
  `shortcutItem`. The shortcut arrives only on `TaoSceneDelegate` (warm:
  `windowScene:performActionForShortcutItem:`; cold: `connectionOptions.shortcutItem` in
  `scene:willConnectToSession:options:`). Tauri merges `src-tauri/Info.ios.plist` /
  `Info.plist` into the generated one (Tauri docs) — the place for static quick actions.
- tao's macOS delegate has no `applicationDockMenu:`; Tauri has no Dock-menu API (source read).
- Control `displayName` is computed in the extension at runtime but captured by chronod when
  descriptors are requested (install / update) and cached; `reloadControls` and opening the gallery
  do not refresh it (**proof**, `target/logs/adr10-q1-*.log`).
- Android tiles: a disabled `TileService` is hidden from the QS editor and from `query-services`
  (**proof**, AOSP API 36, `target/logs/adr10-q4-editor-disabled.log`, even with a tile spec written by
  `cmd statusbar add-tile`); enabling it at runtime makes it appear
  (`adr10-q4-editor-enabled.log`). `requestAddTileService` on a disabled component returns 1002
  (`TILE_ADD_REQUEST_ERROR_BAD_COMPONENT`) with no dialog; on an enabled one it shows the system
  dialog (0 `NOT_ADDED` / 2 `TILE_ADDED`) (`adr10-q4-request.log`). OEM skins: suspected. Tiles:
  declared in the manifest (`BIND_QUICK_SETTINGS_TILE`, white 24 dp vector icon,
  label ≤ 18 chars recommended), states `ACTIVE` / `INACTIVE` / `UNAVAILABLE`, `TOGGLEABLE_TILE`
  (API 30), `ACTIVE_TILE` mode, `isLocked` / `unlockAndRun`, "a maximum of two per app" recommended.
  Shortcuts: static + dynamic ≤ `getMaxShortcutCountPerActivity` (API supports up to 15; publish
  4), pinned unlimited, rate-limited updates (docs).
- Windows taskbar: jump-list tasks are launch links with arguments; thumbnail toolbar has at most
  seven buttons per window, delivered as `WM_COMMAND` (docs).

Comparable projects: `expo-apple-targets` ships a control template and `reloadControls(kind?)` only
(controls written in Swift by hand); Voltra, react-native-widget-extension and home_widget have no
controls. `expo-quick-actions` / `react-native-quick-actions` / Flutter `quick_actions`: a flat
`{ id/type, title, subtitle, icon, params }` list, `setItems`, an initial action read at launch and
an event; Flutter injects `UIApplication` behind a `ShortcutItemProviding` protocol for tests.
No Tauri plugin for quick actions, jump lists or Dock menus was found.

## Decision

### A. Models (`src/models/surfaces.rs`), one JSON shape, JSX on top

```rust
/// A Control Center / Lock Screen / Action button control (Android: a Quick Settings tile).
pub struct ControlConfig {
    pub id: String,                    // [A-Za-z0-9._-]; kind = "<bundle>.control.<id>"
    pub kind: ControlKind,             // "button" | "toggle"   (compile-time on Apple)
    pub configurable: bool,            // AppIntentControlConfiguration + instance picker (compile-time)
    pub display_name: String,          // gallery name (build manifest only, literal in generated Swift)
    pub description: Option<String>,
    // runtime, resolved with data / state / env like a widget (0001):
    pub title: String,                 // "{{t.lights}}", "{{data.room}}"
    pub value_label: Option<OnOff<String>>,   // toggle: "On"/"Off"; button: one string
    pub system_name: String,           // SF Symbol; Material glyph on Android
    pub system_name_on: Option<String>,
    pub tint: Option<ColorValue>,
    pub is_on: Option<bool>,           // toggle default
    pub bind: Option<Map<String, String>>,    // { "isOn": "state.lights" } (0009 typed)
    pub action: Option<String>,        // queued widget-action
    pub payload: Option<Value>,
    pub set: Option<Map<String, Value>>,      // state patch (same ops as Button/Toggle)
    pub open: Option<OpenTarget>,      // bring the app forward: { url? } (see C)
    pub requires_auth: bool,           // authenticationPolicy / unlockAndRun
    pub private: bool,                 // privacySensitive()
    pub action_hint: Option<String>,
    pub status: Option<String>,        // controlWidgetStatus
    pub state_of: Option<String>,      // share state with widget `<id>`; default "control.<id>"
    pub data: Option<Value>, pub state: Option<Value>, pub strings: Option<Value>,
}

/// Home Screen quick action / Android shortcut / Dock item / jump-list task.
pub struct QuickAction {
    pub id: String,
    pub title: String,
    pub subtitle: Option<String>,      // iOS only; Android long label
    pub system_name: Option<String>,   // SF Symbol → UIApplicationShortcutIcon(systemImageName:);
                                       // Material bitmap on Android; menu image elsewhere
    pub url: Option<String>,           // deep link instead of an action event
    pub payload: Option<Value>,
}
```

- Validation in Rust (shared by `validate`, IPC and CLI): id charset, `toggle` needs `isOn` or
  `bind.isOn`, `button` has no `isOn` / `valueLabel.on/off`, `configurable` only with instances
  (below), `set` keys as in `set` on elements, `systemName` non-empty. Count / length limits are
  **warnings** per platform from `capabilities.rs` (Android tiles > 2, shortcuts > 4, tile label > 18,
  shortcut short label > 10, jump-list > 10, thumbnail buttons > 7), like activity slot limits.
- No element tree: controls and quick actions are not `WidgetElement` variants, so no renderer
  learns new node types.
- Codegen: a second spec table next to `IR_ELEMENTS` (`SURFACE_SPECS`) emits the JSON-schema
  definitions (`ControlConfig`, `QuickAction`, `ControlsManifest`), TS interfaces, Swift / Kotlin
  decoders (`gen_native`) and per-surface JSX components (`guest-js/jsx/elements/ControlToggle.ts`,
  `ControlButton.ts`, `QuickAction.ts`, one file each, ADR [0009](0009-typed-layouts.md) rules).
- JSX: `defineControl({ data, state, strings })` (same inference as `defineWidget`) returns
  `{ jsx: { ControlToggle, ControlButton }, config(), set(), reload() }`; `bind.isOn` is typed to
  boolean `state` paths, `set` to `State` keys. `<ControlToggle id="lights" bind={{ isOn:
  c.path("state.on") }} systemName="lightbulb" title={c.t("lights")} />` is exactly the JSON
  object. `<QuickAction id="new" title="New note" systemName="square.and.pencil" />` likewise.
  A control declared with `stateOf: "<widgetId>"` can use that widget's `defineWidget` context.

### B. Build-time manifest vs runtime config

Apple compiles one type per control, so the set of controls is a **build input**:

- `src-tauri/tauri-widgets.controls.json` (`ControlsManifest { controls: [ControlConfig],
  quickActions: [QuickAction] }`, schema-checked; JSX users export it from a `.tsx` with
  `tauri-widgets export-manifest`). It fixes `id`, `kind`, `configurable`, `displayName`,
  `description`, static quick actions (`displayName` is emitted as a literal into the generated
  Swift and is never stored in the App Group), and gives every control its **default** runtime fields
  (bundled like [0008](0008-defaults-lifecycle-assets-secrets.md) 1, read when the store is empty).
- At runtime `setControls(group, controls)` replaces the runtime fields per id (title, symbol, tint,
  bindings, action, …); ids missing from the manifest are an error (`UnknownControl`), a different
  `kind` / `configurable` is an error (`ControlShapeChanged`). Stored under App Group key
  `controls`; the control's state lives in the ordinary state store under `state:control.<id>` (or
  `stateOf`), so `setWidgetState` / `getWidgetState` / `widget-state-changed` work unchanged.

### C. Per platform

**iOS 18+ / macOS 26+ (WidgetKit)** — new files in `swift/Sources/TauriWidgets/Controls/`:

- `TauriControlTemplates.button(id:appGroup:)` / `.toggle(id:appGroup:isOn:)` return the
  template; `TauriControlDisplay.resolve(config, state, env) -> (title, value, symbol, tint, isOn)`
  is a pure function over the shared resolve contract (env: `platform`, `family: "control"`).
- `TauriControlValueProvider` (static) / `TauriControlInstanceProvider` (configurable, reusing
  `TauriInstanceEntity` / `TauriInstanceQuery` of 0002 through a `TauriControlInstanceIntent:
  ControlConfigurationIntent`) read `controls` + state from the App Group in `currentValue()`.
- Intents (all in the extension, no app launch): button → `WidgetStateIntent` when `set`, else
  `WidgetActionIntent` (existing queue + `ListenerGate`, 0005) with `widgetId = "control.<id>"`;
  toggle → new `TauriControlToggleIntent: SetValueIntent` that writes `bind.isOn` path = `value`
  through `applyStatePatch`, queues `action` and the `$state` envelope, then
  `WidgetCenter.reloadAllTimelines()` (widgets may share the state). Its store logic sits in a
  static `run(...)` like `WidgetStateIntent.run` for tests. `requiresAuth` → a twin intent type with
  `authenticationPolicy = .requiresAuthentication` (a static property, so a second type).
- Open the app (iOS): `init-ios` writes `TauriOpenAppIntent.swift` (an `OpenIntent` with an
  `AppEnum`-free `String` target) into **both** the app and the extension target sources in
  `project.yml` — the documented "target membership both" route, compiled by Xcode so App Intents
  metadata is extracted. In the app process its `perform()` stores the control id in
  `UserDefaults.standard` and posts a notification; the host plugin delivers `widget-action`
  (`action: "$open"`, `widgetId: "control.<id>"`) through the same `ListenerGate`. An intent in the
  plugin's own Swift package would not work: Tauri links it as a prebuilt static library, which
  Xcode's App Intents extraction does not see (suspected, matches the linkd notes in memory).
  macOS: the app is not built by Xcode, so `open` there uses `OpenURLIntent(url)` when `open.url`
  is a universal link (`openAppWhenRun` / `supportedModes = .foreground` also typecheck); runtime
  behaviour, custom schemes and NSWorkspace from the extension are unproven — checked in the final
  real-Mac device run, else `open` is unsupported on macOS and validation warns.
- Generated Swift: `init-ios` / `init-macos` (re)write `TauriControls.generated.swift` from the
  manifest — one `struct TauriControl_<id>: ControlWidget` per control (body = one call into the
  library) and `struct TauriControls: WidgetBundle`. The user's `MyWidget.swift` bundle lists
  `if #available(iOS 18.0, macOS 26.0, *) { TauriControls().body }` once (template change; an
  existing file gets a printed instruction, never an edit). Kinds are
  `"<extension bundle id>.control.<id>"`, computed at runtime.
- Push: `.pushHandler(TauriControlPushHandler.self)` stores `ControlInfo.pushInfo` tokens in the App
  Group; `getControlPushTokens()` returns `[{ id, instance?, token }]`; the push crate (0007 A)
  gains `Target::ApnsControls { token }` sending `{"aps":{"content-changed":true}}` with
  `apns-push-type: controls`, topic `<bundle>.push-type.controls` (docs). Optional; second step.
- Commands on Apple: `reloadControls(ids?)` → `ControlCenter.shared.reloadControls(ofKind:)` /
  `reloadAllControls()`; `getActiveControls()` → `ControlCenter.shared.currentControls()` mapped
  to `{ id, instance? }`. `setWidgetState` on a control's state also reloads that control.

**StandBy (iOS)** — no new surface:

- StandBy already gets the `systemSmall` layout; the widget background is drawn inside
  `containerBackground(for: .widget)`, which the system removes there (current code).
- `env` gains `showsBackground` (`showsWidgetContainerBackground`) and `renderingMode`
  (`fullColor` | `accented` | `vibrant`) for widgets; `isFullscreen` stays activity-only. Layouts
  branch with `when: { path: "env.showsBackground", eq: false }` (StandBy, CarPlay, tinted
  contexts). These values exist only in the view, so `TauriWidgetEntry` keeps the raw config +
  data + state and `TauriWidgetView` resolves (as `TauriActivityLockScreen` already does); the
  provider still computes entry dates. Cost: one resolve per draw (suspected cheap).
- `WidgetConfig.standBy: false` is **not** data: `disfavoredLocations([.standBy], for:
  [.systemSmall])` is a configuration modifier; the template gets a commented line instead.
- Activities: unchanged (`env.isFullscreen` from `isActivityFullscreen`, 0007 B).

**Home Screen quick actions (iOS)**:

- Static: `init-ios` merges the manifest's `quickActions` into `src-tauri/Info.ios.plist`
  (`UIApplicationShortcutItems`: `Type` = id, `Title`, `Subtitle`, `IconSymbolName`,
  `UserInfo` = `{ payload, url }`), marked block, re-run safe, `--dry-run` aware.
- Dynamic: `setQuickActions(items)` → `UIApplication.shared.shortcutItems` (through a
  `ShortcutItemProviding` protocol for tests); `getQuickActions()` reads it back (dynamic only, as
  UIKit does).
- Delivery (tao apps always use scenes, see facts): on `load` the host plugin adds
  `windowScene:performActionForShortcutItem:completionHandler:` to `TaoSceneDelegate` with
  `class_addMethod` (warm start; absent in tao, so nothing is replaced). The app-delegate
  `application:performActionForShortcutItem:completionHandler:` is added only as a fallback for
  non-scene hosts. Cold start: the plugin swizzles `scene:willConnectToSession:options:` on
  `TaoSceneDelegate`, reads `connectionOptions.shortcutItem` before calling the original, and
  queues the action. A tap becomes a queued `widget-action { widgetId: "shortcut", action: id,
  payload }` through the normal action queue and `ListenerGate`, or the item's `url` is opened.
  Upstream: file a tao PR forwarding `connectionOptions.shortcutItem` (noted, not a dependency).

**macOS** — Dock menu from the same `QuickAction` list: `applicationDockMenu:` added to tao's
delegate class (`class_addMethod`, suspected safe), an `NSMenu` rebuilt on
`setQuickActions`; static items from the manifest at startup. Controls: as iOS (macOS 26+).

**Android**:

- Controls → Quick Settings tiles. The plugin manifest declares a fixed pool of services
  `TauriTile1…TauriTile4`, `android:enabled="false"`, generic white icon, `TOGGLEABLE_TILE`. A
  manifest control id maps to a slot (CLI writes the map into plugin config); `setControls`
  enables used slots with `setComponentEnabledSetting` and disables the rest (a disabled
  component is hidden from the QS editor — proven on AOSP API 36). `onStartListening` resolves
  `TileDisplay` (same contract as Swift) → label, subtitle (API 29), state, icon bitmap via
  `drawSystemIconBitmap`; `onClick` runs the same state-patch / queue path as
  `WidgetActionCallback`, `unlockAndRun` when `requiresAuth`, `startActivityAndCollapse` (a
  `PendingIntent` on API 34+) for `open`, then `requestListeningState`. `requestAddControl(id)` →
  `requestAddTileService` (API 33; result code returned) — it first enables the control's slot,
  since a disabled component fails with 1002 and shows no dialog. `configurable` controls are
  unsupported on Android (no per-tile configuration) — warning.
- Quick actions → `ShortcutManagerCompat.setDynamicShortcuts` with an intent to the launcher
  activity carrying `tauri_widgets_shortcut=<id>`; `onNewIntent` and `load` (cold start, reading
  the activity intent) queue the action. `pinQuickAction(id)` → `requestPinShortcut`. Static
  `shortcuts.xml`: not written (Tauri regenerates `gen/android`; suspected) — the manifest's
  static items are published as dynamic on first run.
- StandBy-like: nothing new (keyguard category already set).

**Windows** (feature `taskbar`, `windows` crate): `setQuickActions` → jump-list tasks
(`ICustomDestinationList`, link = app exe + `--tauri-widgets-action=<id>`); the app forwards
`argv` from `tauri-plugin-single-instance` to `tauri_plugin_widgets::handle_args(&app, &argv)`
(documented one-liner); thumbnail toolbar buttons are out of scope (per-window, need subclassing;
add on demand). Controls: unsupported (no API).

**Linux**: controls unsupported; quick actions only as static `.desktop` `Actions`, printed by
`init` for the bundler's desktop template (no runtime API).

**Tray menus (all desktops)**: not owned by the plugin (the app owns its tray and the
`tray-icon` feature). `tauri_plugin_widgets::quick_actions::menu(&app) -> tauri::menu::Menu` builds
a menu from the current list and `handle_menu_event(&app, id) -> bool` routes clicks to the same
`widget-action`, so an app can attach it to its own tray in two lines.

### D. IPC commands (build.rs `COMMANDS`, permissions, guest-js)

`set_controls`, `get_controls`, `reload_controls`, `get_active_controls`, `request_add_control`,
`get_control_push_tokens`, `set_quick_actions`, `get_quick_actions`, `pin_quick_action`. Every
command exists on every platform; a surface the platform lacks returns `Unsupported` (error kind),
so apps branch on capability, not on OS strings. `getCapabilities()` (existing matrix) gains
`controls`, `controlsConfigurable`, `quickActions`, `quickActionsStatic`, `dockMenu`, `jumpList`.
Events: no new ones — `widget-action` with `widgetId` `control.<id>` / `shortcut`, and
`widget-state-changed` for toggles.

### E. CLI

- `init-ios` / `init-macos`: read the manifest (`--controls <file>`, default the path above),
  write `TauriControls.generated.swift` (always regenerated, header says so), `TauriOpenAppIntent.swift`
  into both targets (iOS), `Info.ios.plist` block (static quick actions), push-handler line when
  `--control-push`. `--dry-run` shows all of it (0007 D).
- `init` (Android): write the id → tile-slot map into `plugins.widgets.tiles`; refuse more than 4.
- `validate` accepts a manifest and prints platform warnings; `doctor` checks generated file vs
  manifest drift (hash in the generated header).

## Testing

Per the model / story / corpus layout (`tests/it`, test-plan sections 4–12). No sleeps; events and
fakes only.

- **Corpus (all ports)**: `tests/fixtures/controls/*.json` — `{ config, state, env, expect:
  { title, value, symbol, isOn, tint } }` run by Rust (`corpus_controls`), TS (`corpus_controls.test.ts`),
  Swift (`CorpusControls`, `TauriControlDisplay.resolve`), Kotlin (`CorpusControls`, `TileDisplay`).
  Wire corpus (`corpus_wire`) for `ControlConfig` / `QuickAction` / manifest round-trips; codegen
  corpus (`corpus_codegen`) asserts every `SURFACE_SPECS` field reaches schema, TS, Swift, Kotlin,
  JSX; CLI golden for `TauriControls.generated.swift`, `Info.ios.plist` block and `project.yml`
  patch (`tests/cli`).
- **Model (`model_ipc`)**: actions `SetControls { ids: Known | Unknown, shape: Same | Changed,
  valid: bool }`, `GetControls`, `ReloadControls`, `SetQuickActions { n: 0..=16, valid }`,
  `GetQuickActions`, `TapControl { id, kind }` (via `widget_action`), invalid group. Model predicts
  stored runtime fields, error kinds (`UnknownControl`, `ControlShapeChanged`, `Invalid`,
  `Unsupported` on desktop for controls), warnings captured through `common/log.rs`, and that a
  toggle tap changes `getWidgetState("control.<id>")` exactly as the model's map.
  `model_jsx` (TS) generates control / quick-action JSX and compares with hand JSON.
- **Stories**: `story_controls::toggle_tap_reaches_state_and_app` (Given a manifest + running app,
  When the extension intent writes the toggle, Then `widget-state-changed` and one `widget-action`
  arrive, a cold start delivers once through the gate); `story_quick_actions::cold_and_warm_delivery`
  (desktop via `handle_args`); Swift `StoryControlIntent` (`TauriControlToggleIntent.run` against a
  temp App Group store, as `WidgetStateIntent` tests do), `StoryQuickActions` with a fake
  `ShortcutItemProviding` and a fake delegate class (method added once, existing method not
  replaced); Kotlin Robolectric `StoryTile` (TileService with a fake `Tile`, `ShadowPackageManager`
  for slot enabling) and `StoryShortcuts` (`ShadowShortcutManager`).
- **Compile checks (no simulator)**: `swiftc -typecheck` of the generated file against iOS 17 and
  macOS 14 targets in CI (proved locally for the pattern); Android lint `NewApi` for API 33/34 calls.
- **Needs a simulator / emulator**: Control Center gallery and tap (no XCUITest access to Control
  Center — manual check, suspected), `OpenIntent` opening the app; quick actions on iOS
  (XCUITest long-press on the SpringBoard icon, as `ios-activity-uitest.sh` drives SpringBoard;
  cold and warm); StandBy (Xcode preview / device only); Android `adb shell cmd statusbar
  add-tile` / `click-tile` and `cmd shortcut` for tiles and shortcuts in an emulator story.

## Consequences

- Controls are partly a build artifact: adding a control id or changing its kind needs `init-*`
  and a rebuild; everything visible and behavioural changes at runtime. The manifest is the
  contract and drift is checked.
- The iOS app target gets one generated Swift file (open-app intent); the plugin otherwise stays
  in the extension and the App Group.
- `class_addMethod` on tao's delegate classes couples the plugin to tao's class names / missing
  methods; a future tao implementation of the same selectors makes ours a no-op (checked at load,
  logged). The cold-start quick action on iOS relies on a swizzle of tao's
  `scene:willConnectToSession:options:`; an upstream tao PR would replace it.
- Widget resolution moves into the view on Apple (for `env.showsBackground` / `renderingMode`).
- Not taken: watchOS controls, Windows thumbnail toolbars, Linux runtime quick actions, a
  plugin-owned tray, per-tile configuration on Android, `if/else` templates (impossible).

## Open questions

Resolved by proof or decision: `displayName` is build-time (cached by chronod); iOS quick actions go
through `TaoSceneDelegate`; a disabled `TileService` is hidden (AOSP); controls **share** instances
with widgets — a control may reference widget instances via `stateOf` / the same instance entity
query (0002), no separate `instances:control.<id>`.

Open:

1. macOS 26 "open the app" from a control: `OpenURLIntent`, `openAppWhenRun = true` and
   `supportedModes = .foreground` typecheck in an extension; runtime behaviour is checked in the
   final real-Mac device run.
2. Is a disabled `TileService` hidden from the QS editor on OEM skins (suspected)? Checked in the
   final device run.
