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

## Implementation notes C1 (platform-neutral foundation)

C1 builds what every platform shares; C2 (Apple), C3 (Android), C4 (desktop) fill in the
platform hooks listed at the end. One owner per piece of state, no new shared mutable state.

### Types (`src/models/surfaces.rs`, serde camelCase, schemars)

- `ControlKind = button | toggle`; `OnOff<T> { on, off }`; `ValueLabel = Text(String) |
  OnOff(OnOff<String>)` (untagged); `OpenTarget { url? }`.
- `ControlConfig` as in A, with `display_name` / `description` optional (required non-empty
  only in the manifest; a runtime `setControls` item may omit them and they are never
  stored) and `configurable` / `requires_auth` / `private` defaulting to `false`.
  `tint` is the widget `ColorValue`.
- `QuickAction` as in A. `ControlsManifest { controls: [ControlConfig], quickActions:
  [QuickAction] }` (both default empty).
- Validation, one place, every failure `Error::Invalid`: `ControlConfig::validate()`,
  `QuickAction::validate()`, `validate_quick_actions(&[QuickAction])`,
  `ControlsManifest::validate()`. Rules: id and `stateOf` use the widget-id charset;
  `systemName` non-empty; `toggle` needs `isOn` or `bind.isOn`; `button` has no `isOn`, no
  `valueLabel {on, off}`, no `bind.isOn`; `bind` keys ⊆ {`isOn`} and `bind.isOn` is
  `state.<key>` (one segment: a tap writes it and `applyStatePatch` is top-level);
  `configurable` needs `stateOf` (controls share the widget's instances, see Open
  questions); `data` / `state` / `strings` are objects; quick action `title` non-empty, at most
  `MAX_QUICK_ACTIONS` = 15 (Android's API ceiling); ids unique per list; manifest controls need
  a non-empty `displayName`. Count / length limits are warnings:
  `capabilities::surface_warnings(controls, quick_actions, platform) -> Vec<CapabilityWarning>`
  (`element` = slot `controls` | `control.title` | `controls.configurable` | `quickActions` |
  `quickAction.title`), logged as `surfaces <slot> — <note>`.

### Errors

`Error` gains `Invalid`, `UnknownControl`, `ControlShapeChanged`; their wire text is
`"<Kind>: <message>"` like `Unsupported`, so tests and apps compare the prefix
(`Error::kind()`), never the rest.

### Shared resolve: control display (contract v4, `env.family: "control"`)

`resolve::resolve_control(config: &Value, ctx: &ResolveContext) -> ControlDisplay { title,
value: Option<String>, symbol, is_on: Option<bool>, tint: Option<Value> }` — JSON in, like
every resolve function. `ctx.data` / `ctx.state` arrive merged by the caller (the control's
`data` / `state` defaults, then the stored `state:<stateOf | control.<id>>`), as for widgets.
Steps: resolve `{title, valueLabel, systemName, systemNameOn, tint, isOn, bind, strings,
defaultLocale}` with `resolve_fields` (placeholders, typed `bind`); `is_on` = toggle ? the
resolved `isOn` if boolean else `false` : `None`; `value` = a string label, or the `on` /
`off` label picked by `is_on`; `symbol` = `systemNameOn` when on and non-empty, else
`systemName`; `title` / `symbol` default `""`. `ENV_FAMILIES` = `FAMILIES` + `"control"`
(the TS `EnvFamily`); `FAMILIES` (layout keys) is unchanged. TS port `controlDisplay` in
`widget-src/control.ts`. Fixtures `tests/fixtures/controls/*.json`: `{ config, ctx: {
locale?, data?, state?, env? }, expected: { title, value, symbol, isOn, tint } }`
(`platforms` as in the resolve corpus), run by Rust `corpus_controls` and TS
`corpus_controls.test.ts`; Swift `CorpusControls` (C2) and Kotlin `CorpusControls` (C3) read
the same files.

Tap reference (what Swift `TauriControlToggleIntent.run` and the Kotlin tile `onClick` port):
`surfaces::control_tap(&ControlConfig, value: Option<bool>) -> ControlTap { state_widget,
patch, action, payload }` — `state_widget` = `stateOf` or `control.<id>`; `patch` = `set`,
plus `{<bind.isOn key>: value}` for a toggle; the action (if any) is queued with `widgetId
"control.<id>"`. Writes go through the existing state store, so `setWidgetState` /
`getWidgetState` / `widget-state-changed` work unchanged.

### Build-time manifest vs runtime config

- Source: `src-tauri/tauri-widgets.controls.json` (`ControlsManifest`, schema
  `schemas/controls-manifest.v1.json`). The CLI copies it (minus `$schema`) into
  `tauri.conf.json` `plugins.widgets.controls` on every `init*` that finds it, so the Rust
  host reads it as plugin config (`WidgetsPluginConfig.controls`); `doctor` reports a copy
  that differs from the file. Android tile slots: `plugins.widgets.tiles: { "<id>": 1..=4 }`
  (`init --platforms android`; existing ids keep their slot, more than 4 controls refused).
- Store (owner: the command layer, `src/surfaces.rs`): key `controls` in the group's store =
  `{ "<id>": ControlConfig }`, runtime fields only (`displayName` / `description` stripped).
  `set_controls` replaces whole entries per id in one `update_items` write. `get_controls` =
  manifest order, stored entry else the manifest's default, `displayName` / `description`
  from the manifest. Quick actions: desktop key `quick_actions` (JSON array) in the default
  group; mobile delegates to the native list.
- Order of checks in `set_controls`: group → each item `validate` (`Invalid`, duplicate ids
  too) → id in manifest (`UnknownControl`) → same `kind` / `configurable`
  (`ControlShapeChanged`) → platform (`Unsupported`) → store → native reload. Validation runs
  before the platform check, so a desktop dev build reports what a phone would.

### IPC (`src/commands.rs`, `build.rs`, `permissions/default.toml`, `guest-js/api/surfaces.ts`)

| Command (JS) | Args → result | Platforms (else `Unsupported`) |
| --- | --- | --- |
| `set_controls` (`setControls(controls, group?)`) | → `true` | iOS, macOS, Android |
| `get_controls` (`getControls(group?)`) | → `ControlConfig[]` | iOS, macOS, Android |
| `reload_controls` (`reloadControls(ids?)`) | unknown id → `UnknownControl`; → `true` | iOS, macOS, Android |
| `get_active_controls` (`getActiveControls()`) | → `{ id, instance? }[]` | iOS, macOS, Android |
| `request_add_control` (`requestAddControl(id)`) | → result code (Android `requestAddTileService`) | Android |
| `get_control_push_tokens` (`getControlPushTokens()`) | → `{ id, instance?, token }[]` | iOS, macOS |
| `set_quick_actions` (`setQuickActions(items)`) | → `true` | all |
| `get_quick_actions` (`getQuickActions()`) | → `QuickAction[]` (dynamic only) | all |
| `pin_quick_action` (`pinQuickAction(id)`) | → `boolean` | Android |

The platform column is the capability matrix: feature keys `surface.controls`,
`surface.controlsConfigurable`, `surface.quickActions`, `surface.quickActionsStatic`,
`surface.dockMenu`, `surface.jumpList` in `capabilities.rs`, so `capabilities.json` is the
`getCapabilities` matrix of D. No new events.

### Desktop delivery (`tauri_plugin_widgets::handle_args(&app, &argv) -> bool`)

`--tauri-widgets-action=<id>` (or `--tauri-widgets-action <id>`) → envelope `{ action: id,
widgetId: "shortcut", payload: <item.payload as JSON text>, group: default }` appended to
`pending_actions` with `update_items` (one RMW), then `Widget::poll_once()` delivers it at
once when the action stream is open (warm start); otherwise it waits for the first
`poll_pending_actions` (cold start, 0005 gate). The item is looked up in the stored dynamic
list, then the manifest's static ones; an unknown id is still delivered (no payload).
Story `story_quick_actions::cold_and_warm_delivery`.

### Codegen (`src/codegen/surfaces.rs`, `SURFACE_SPECS`)

One table: per surface type its TS name, wire fields (`name?: TsType`), and for JSX the
component, its fixed `kind` and the bindable fields. Emits `guest-js/generated/surface-types.ts`,
`guest-js/jsx/elements/{ControlToggle,ControlButton,QuickAction}.ts` (one file each, JSDoc
from the schema), `schemas/controls-manifest.v1.json` (gen-schema),
`swift/Sources/TauriWidgets/Generated/Surfaces.swift` (`Codable` `TauriControlConfig`,
`TauriQuickAction`, `TauriControlsManifest`), `android/core/src/main/java/render/Surfaces.kt`
(field-name constants `ControlField`, `QuickActionField`). `corpus_codegen` checks that every
`SURFACE_SPECS` field reaches schema, TS, Swift, Kotlin and JSX and that the files are current.

### CLI (`src-cli/lib/controls.ts`)

- `readManifest(cwd, file?)` (default `src-tauri/tauri-widgets.controls.json`; none → no-op)
  and `validateManifest(m)`, a port of the Rust rules pinned by the shared corpus
  `tests/fixtures/controls/manifest/*.json` (`{ manifest, errors: [path], warnings:
  [{ platform, slot }] }`), run by Rust `corpus_controls` and `tests/cli/controls.test.mjs`.
- `swiftControls(m, appGroup, hash) -> string`: `TauriControls.generated.swift`, header
  `// manifest-sha256: <hex of the manifest file>`; per control `@available(iOS 18.0,
  macOS 26.0, *) struct TauriControl_<id, non-alphanumerics → _>: ControlWidget { var body:
  some ControlWidgetConfiguration { TauriControlKit.<fn>(id:appGroup:displayName:description:) } }`
  with `<fn>` = `[auth][configurable]{Button|Toggle}` in lower camel case (`toggle`,
  `authConfigurableButton`, …: kind, configurable and `requiresAuth` are compile-time), then
  `struct TauriControls: WidgetBundle` listing them. Written by `init-ios` (widget sources)
  and `init-macos` (`Sources/`), always regenerated; `MyWidget.swift` gets a printed
  instruction, never an edit.
- `plistQuickActions(m, existing?) -> string`: `src-tauri/Info.ios.plist` with a marked
  `UIApplicationShortcutItems` block (`UIApplicationShortcutItemType` = id,
  `…Title`, `…Subtitle`, `…IconSymbolName`, `…UserInfo { payload (JSON text), url }`),
  re-run safe, `--dry-run` aware (`init-ios`).
- `tileSlots(m, previous) -> { [id]: 1..4 }` (`init --platforms android`).
- `syncConf(conf, m)` writes `plugins.widgets.controls`.
- `validate <file>` takes a manifest too (a top-level `controls` / `quickActions` key) and
  prints errors and per-platform warnings; `doctor` reports drift (conf copy, header hash).
- Goldens: `tests/cli/fixtures/controls/`.

### JSX (`guest-js/jsx/surfaces.ts`)

`defineControl({ data?, state?, strings?, defaultLocale? })` → `ControlKit<C>` `{ jsx: {
ControlToggle, ControlButton, QuickAction }, t, ref, path, config(control), set(controls,
group?), reload(ids?) }`; `config` adds the declaration's `data` / `state` / `strings`;
`bind.isOn` is typed to boolean paths, `set` to `State` keys. The plain components are
exported from `/jsx` too; each returns exactly the JSON object (with `kind` filled in).

### Hooks C2 / C3 / C4 implement

`src/surfaces.rs` `mod native`: mobile calls the native plugin methods below; macOS host
bodies are marked `C2`, Windows / Linux bodies `C4` (`publish_quick_actions`).

| Native method | Args | Result | Owner |
| --- | --- | --- | --- |
| `reloadControls` | `{ ids: string[] \| null }` (also after `set_controls`; Android syncs slot enablement from the stored `controls` and `plugins.widgets.tiles`) | `{}` | C2 iOS, C3 |
| `getActiveControls` | `{}` | `{ controls: [{ id, instance? }] }` (Android); `{ placed: [{ key, kind, token? }] }` (iOS, joined in Rust — C2 follow-up) | C2 iOS, C3 |
| `requestAddControl` | `{ id, slot }` | `{ result: number }` | C3 |
| `setQuickActions` | `{ items: QuickAction[] }` | `{}` | C2 iOS, C3 |
| `getQuickActions` | `{}` | `{ items: QuickAction[] }` | C2 iOS, C3 |
| `pinQuickAction` | `{ id }` | `{ pinned: boolean }` | C3 |

Taps reach the app through the existing action queue (`widgetId` `control.<id>` /
`shortcut`). C2 also owns `TauriControlKit` (the functions the generated file calls),
`TauriControlDisplay.resolve` (port of `resolve_control`), `TauriControlToggleIntent.run`
(port of `control_tap`), the open-app intent and its `project.yml` patch, the StandBy `env`
keys, the `MyWidget.swift` template line and Swift `CorpusControls`. C3: tiles, shortcuts,
`TileDisplay` (port of `resolve_control`), Kotlin `CorpusControls`. C4: jump lists, Dock menu,
tray-menu helper, Linux `.desktop` actions.

### Not in C1

`tauri-widgets export-manifest` (needs a TSX loader in the CLI; until then JSX users build
the manifest with `defineControl(...).config(...)` and write it with `JSON.stringify`); APNs
control pushes (second step of C).

### C1 as built (differences from the notes above)

- TS port: `resolveControl` in `widget-src/resolve.ts` (not `widget-src/control.ts`).
- Manifest fixtures are `{ manifest, error: "Invalid" }` or `{ manifest, warnings: [{ platform,
  slot }] }`; the CLI runs them on its port (`manifestError`, `surfaceWarnings`).
- Codegen emits `guest-js/generated/surface-types.ts` and `schemas/controls-manifest.v1.json`
  only; `corpus_codegen::surface_types_follow_the_models` checks `SURFACE_SPECS` against the
  schemars schema. The Swift (`Surfaces.swift`) and Kotlin (`Surfaces.kt`) decoders move to C2 /
  C3, generated from the same table. JSX components are hand-written in
  `guest-js/jsx/surfaces.ts` (three plain functions, no element files); the app-side calls of
  `defineControl` load lazily (`surfaces` chunk), like `defineWidget`'s.
- CLI: one command, `tauri-widgets controls` (`--dry-run`), run by `init-ios` and `init-macos`;
  it writes the generated Swift into `src-tauri/ios-widget` and `src-tauri/macos-widget/Sources`
  when they exist (custom `--dir`s: copy it yourself) and always assigns Android tile slots in
  `plugins.widgets.tiles` (no Android `init` exists yet).
- Stories: `story_quick_actions::{a_cold_start_action_waits_for_the_first_poll,
  a_warm_start_action_arrives_at_once}`; the controls model is
  `model_ipc::controls_follow_the_model_over_ipc`.

## Implementation notes C2 (Apple)

C2 fills the Apple half on top of C1. One owner per piece of state: the App Group store (keys
`controls`, `state:*`, `pending_actions`) is written only through `TauriWidgetDataStore` in the
extension and the plugin's store lock in the app; UIKit's `shortcutItems` is owned by the
system; the plugin's in-app inbox (below) has one lock and one drainer.

### Extension library (`swift/Sources/TauriWidgets/Controls/`)

- `TauriControlDisplay.resolve(config:ctx:) -> TauriControlDisplay { title, value, symbol,
  isOn, tint }`: port of `resolve_control` over a Swift port of `resolve_fields`
  (`TauriResolve.resolveFields`). Swift `CorpusControls` runs `tests/fixtures/controls/*.json`.
- `TauriControlStore.load(id:appGroup:instance:defaults:)`: the control's runtime config (stored
  `controls[id]`, else `defaults`) and its context — data `config.data`; state `config.state` <
  `state:<stateOf | control.<id>>` < `#<instance>`; `env = { platform, family: "control" }`.
  `defaults` is the manifest entry as JSON text, emitted by the CLI into the generated Swift
  (a fresh install draws the manifest default before the app ever ran; the generated file is
  regenerated with the manifest, so it cannot drift).
- `TauriControlTap.run(controlId:value:instance:appGroup:defaults:)`: port of `control_tap`.
  A non-empty patch goes through `TauriWidgetDataStore.applyStatePatch` on the state widget
  (defaults = the control's `state` for `control.<id>`, the widget's config for `stateOf`),
  then the `$state` envelope; `action` is queued with `widgetId: "control.<id>"`. Same order as
  `WidgetStateIntent.run`. Every control tap goes through it — one intent type per template, not
  `WidgetStateIntent` / `WidgetActionIntent` chosen per tap (an intent type is compile-time).
- Intents (extension only, `isDiscoverable = false`, parameters `controlId`, `appGroup`,
  `instance`): `TauriControlToggleIntent: SetValueIntent` and `TauriControlButtonIntent`, each
  with an `…AuthIntent` twin (`authenticationPolicy = .requiresAuthentication`). `perform` =
  `TauriControlTap.run` + `WidgetCenter.reloadAllTimelines()` (the system re-reads the control
  itself).
- Values: `TauriControlValueProvider` (static) and `TauriControlInstanceProvider` with
  `TauriControlInstanceIntent: ControlConfigurationIntent` (its `instance` is the 0002
  `TauriInstanceEntity`, so the picker lists the widgets' instances). The value carries the
  display for the current state and for the other one (`ControlWidgetToggle` draws its value
  label from the `isOn` it passes, which the system flips optimistically).
- `TauriControlKit`: `toggle`, `button`, `configurableToggle`, `configurableButton`, the `auth…`
  twins (`[auth][configurable]{Button|Toggle}`) and `openButton(…, intent:)`, all
  `(id:appGroup:displayName:description:defaults:)`. Kind = `"<extension bundle id>.control.<id>"`.
  Templates apply `tint`, `privacySensitive(private)`, `controlWidgetActionHint`,
  `controlWidgetStatus`.
- Push: `TauriControlPushHandler` (the app reads tokens from `ControlCenter.currentControls()`;
  the handler records placements, see "C2 follow-up").
- `Generated/Surfaces.swift`: field-name constants (`TauriControlField`, `TauriQuickActionField`,
  `TauriControlsManifestField`) generated from `SURFACE_SPECS` like Kotlin's `Surfaces.kt` —
  the Swift side reads controls as JSON dictionaries (the resolve port is dictionary based), so
  a `Codable` mirror would be a second, unused model.

### StandBy

`TauriWidgetEntry` keeps the resolve inputs (`raw`, `data`, `state`, `nowMs`, `isPreview`);
`TauriWidgetView` re-resolves with `env.showsBackground` (`showsWidgetContainerBackground`) and
`env.renderingMode` (`fullColor` | `accented` | `vibrant`). The provider still resolves once with
the defaults (`true`, `fullColor`) for dates and receipts. Pure part:
`TauriWidgetEntry.resolved(showsBackground:renderingMode:)`, tested in `StoryResolve`. The
templates get a commented `.disfavoredLocations([.standBy], for: [.systemSmall])`.

### iOS host (`ios/Sources/`)

- `QuickActions.swift` (UIKit only, no Tauri import, so the UI-test host compiles it as is):
  JSON ↔ `UIApplicationShortcutItem` (`type` = id, `userInfo { payload: JSON text, url }`, same
  as the plist block), `ShortcutItemProviding` (UIApplication in the app, a fake in tests), and
  `QuickActionHooks.install(sceneDelegate:appDelegate:deliver:)`: `class_addMethod` of
  `windowScene:performActionForShortcutItem:completionHandler:` (warm) and of the app-delegate
  variant (non-scene hosts), each only when absent (an existing method is kept and logged), and a
  swizzle of `scene:willConnectToSession:options:` that reads `connectionOptions.shortcutItem`
  then calls the original (cold). Installed once, from `WidgetPlugin.init` (Tauri creates
  plugins in `didFinishLaunching`, before any scene connects; tao registers `TaoSceneDelegate`
  before `UIApplicationMain`).
- `AppActionInbox` (one lock, owned by the plugin): envelopes born in the app process — a quick
  action (`widgetId: "shortcut"`), an open-app control (`action: "$open"`,
  `widgetId: "control.<id>"`) and a Live Activity button run as a `LiveActivityIntent`
  (`widgetId: "activity.<id>"`, ADR 0004 notes). `pollPendingActions` returns the App Group queue plus the inbox
  (group set to the polled group), so they pass the same `ListenerGate`; a warm arrival triggers
  the plugin event `widget-action-pending` (the JS listener `onWidgetAction` already drains on
  it). An item with `url` is opened instead.
- Open app (iOS): when a manifest button has `open`, the CLI emits `openButton(…, intent:
  TauriOpenAppIntent(controlId:))` and writes `TauriOpenAppIntent.swift` (an `OpenIntent`; its
  target is a generated `AppEnum` with one case per such control) into both targets via
  `project.yml`. Its `perform` (app process) sets `UserDefaults.standard`
  `tauri_widgets_open_control` and posts `TauriWidgetsOpenControl`; the plugin takes the key on
  that notification, at init and on every poll (the key is a single slot, read-and-removed on
  the main thread, so a cold start and the notification deliver once). macOS: `open` is not
  compiled in (a plain button); open question 1 stays for the device run.
- Commands: `reloadControls` (`reloadControls(ofKind:)` for the placed kinds whose id matches,
  `reloadAllControls()` for none), `getActiveControls` (`currentControls()`, id = kind suffix
  after `.control.`; `instance` is not readable from the app — the configuration intent type
  lives in the extension — so it is omitted), `getControlPushTokens` (`pushInfo.token` hex),
  `setQuickActions` / `getQuickActions` (dynamic list through `ShortcutItemProviding`).
  `setWidgetState` also calls `reloadAllControls()` (a control may show that state).
- macOS host: the same three control bodies as `@_cdecl` functions in `macos/WidgetReload.swift`
  (`macOS 26` gated, JSON in / out), called from `surfaces::native`. `currentControls()` is
  async: a binary linked for macOS < 12 (Rust's default 11.0, Tauri's default 10.13) binds the
  concurrency runtime as a weak `@rpath/libswift_Concurrency.dylib` that a Tauri app does not
  load, and the first `Task` aborts (seen in `story_acl` before the gate). build.rs compiles
  that path only with `MACOSX_DEPLOYMENT_TARGET` ≥ 12 (`-D TAURI_WIDGETS_CONCURRENCY`); below
  it `getActiveControls` / `getControlPushTokens` answer empty on macOS.

### CLI

`swiftControls` adds `defaults:` (the manifest entry minus `displayName` / `description`, JSON
text) and, for a button with `open`, `#if os(iOS) openButton … #else button … #endif`.
`tauri-widgets controls` also writes `src-tauri/ios-widget/TauriOpenAppIntent.swift` when a
control has `open`, and patches `gen/apple/project.yml` (marked block) so the app target compiles
it too. Golden: `tests/cli/fixtures/controls/`. `scripts/sh/typecheck-controls.sh`
type-checks the golden against the TauriWidgets module for iOS 17 (simulator) and macOS 14
(CI `swift` job).

### C2 follow-up (after the C3 / C4 merge)

- Instances on Apple. The app cannot decode `TauriControlInstanceIntent` (it lives in the
  extension), so the extension records placements: `TauriControlPlacements.record` writes App
  Group key `control_placements` = `{ ControlInfo.id: instance }` (sorted JSON, skipped when
  unchanged) from `TauriControlInstanceProvider.currentValue` and
  `TauriControlPushHandler.pushTokensDidChange`. The native side (iOS `getActiveControls`, macOS
  `@_cdecl`) returns `placed: [{ key: ControlInfo.id, kind, token? }]`; Rust
  (`surfaces::placed_controls`) joins `key` → instance for both `get_active_controls` and
  `get_control_push_tokens` (one join for iOS and macOS). Both commands take `group?`. Native
  `getControlPushTokens` is gone.
- Push. The push crate gets `Sender::reload_controls(token)` beside `reload_widgets(token)`, not
  `Target::ApnsControls`: a reload carries no `Message`, and `reload_widgets` is already shaped
  that way, so a `Target` variant would need a dummy message. Both post
  `{"aps":{"content-changed":true}}` with `apns-push-type: widgets | controls`, topic
  `<bundle>.push-type.<type>` (fixture `tests/activity-push/apns-reload.json`). CLI:
  `init-ios --control-push` adds `aps-environment: development` to the WidgetExtension
  entitlements; `tauri-widgets controls` adds `.pushHandler(TauriControlPushHandler.self)` to
  every iOS control iff that entitlement is in `project.yml` (one source of truth). macOS: no
  handler is generated (its entitlements are not in `project.yml`; ponytail, add a flag when a
  macOS app needs control pushes).
- Open a url. A plain button with `open.url` emits `TauriControlKit.urlButton(…, url:)`
  (`OpenURLIntent(URL)`, iOS 18 / macOS 15) on both platforms — answers open question 1 for
  urls. `open` without url stays the iOS `TauriOpenAppIntent`. On macOS a plain button did
  nothing on tap (no `set`, no `action`; `StoryControlIntent`), so the macOS branch is
  `urlButton(…, url: "<scheme>://control/<id>")` with the app's first deep-link scheme
  (`plugins.deep-link.desktop.schemes`); without one, `tauri-widgets controls` refuses the
  manifest when a macOS widget folder exists (custom-scheme `OpenURLIntent` from a control is
  still a device-run question). The app passes the link to `handle_args` (deep-link
  `on_open_url`; argv on Windows / Linux), which queues the iOS action `{ action: "$open",
  widgetId: "control.<id>" }` (`surfaces::open_control_url`), so the app has one handler.
- Stale intent: when no control opens the app, `tauri-widgets controls` deletes
  `ios-widget/TauriOpenAppIntent.swift` if it starts with the generated header (a user's file is
  kept).
- `scripts/sh/typecheck-controls.sh [files…]` also type-checks an app's own generated file (the
  example's).
- Device run (not provable here): `currentControls()` inside the extension,
  `pushTokensDidChange` firing, a real APNs `controls` push reloading, `OpenURLIntent` on iOS and
  macOS 26 (universal link vs custom scheme).

### Tests

Swift `CorpusControls`, `StoryControlIntent` (toggle / button taps on a `StoreSandbox`, then
the value provider reads the result), `StoryResolve` StandBy step; iOS `StoryQuickActions`
(fake provider, fake delegate classes: method added once, an existing one kept, the swizzle
calls the original, inbox through `pollPendingActions`). Device / simulator only: Control
Center gallery, tap, Action button, Lock Screen (no XCUITest access; manual), StandBy
(device), quick actions on SpringBoard (`scripts/sh/ios-quick-actions-uitest.sh`, XCUITest
long-press, cold and warm, on a host that compiles `QuickActions.swift`).

## Implementation notes C3 (Android)

### Files

- `android/src/main/java/Controls.kt`: `TileDisplay` (port of `resolve_control`), `ControlTap`
  (port of `control_tap`), `Tiles` (slot registry, enablement, display, tap) and
  `TauriTileService` with the four slot classes `TauriTile1…TauriTile4`.
- `android/src/main/java/Shortcuts.kt`: `Shortcuts` (publish / list / pin / deliver).
- `android/core/src/main/java/render/Surfaces.kt`: field-name constants `ControlConfigField`,
  `QuickActionField`, generated from `SURFACE_SPECS` by `gen-native`
  (`corpus_codegen::kotlin_surface_fields_are_generated_and_current` checks it is current).
- `WidgetBridgePlugin`: the native methods of the C1 hook table, slot sync in `load`,
  shortcut delivery in `load` (cold) and `onNewIntent` (warm).

### Who owns what

| State | Owner (only writer) | Where |
| --- | --- | --- |
| Build-time half: tile map, manifest controls, quick actions, group | the plugin, `load()` from `plugins.widgets` (`PluginHandle.config`); `reloadControls` updates `group` | meta prefs key `surfaces` = `{ group, tiles: {id: slot}, controls: [ControlConfig] }` |
| Runtime controls | Rust (`set_controls` → `setItems`) | group prefs key `controls` |
| Control state | the state store (`applySetLocked` under `STORE_LOCK`) | `state:<stateOf \| control.<id>>` |
| Placed tiles | `TauriTileService.onTileAdded` / `onTileRemoved` | meta prefs key `tiles_added` (ids) |
| Dynamic shortcuts | the system `ShortcutManager`; each shortcut's intent carries its `QuickAction` JSON (extra `tauri_widgets_item`) | — no copy |
| Manifest quick actions seeded once | the plugin, `load()` | meta prefs key `quick_actions_seeded` |

A tile runs in the app process without Rust (QS panel open, app not started), so everything it
reads is in prefs: `Tiles` reads `surfaces`, the group's `controls` and the state store.

### Flows

- **Slot sync** (`Tiles.sync`): a slot is enabled when the tile map gives it to a manifest
  control, else disabled (`setComponentEnabledSetting`, `DONT_KILL_APP`, written only when it
  differs). Run in `load()` and on every `reloadControls` (which `set_controls` calls), then
  `TileService.requestListeningState` for each enabled slot (`ids` filter).
- **Display** (`onStartListening`, after a tap): effective config = the stored runtime entry of
  the same `kind`, else the manifest default; `state` = `readState(groupPrefs, stateWidget,
  null, config.state)`; `data` = `config.data`; `env` = `{ family: "control", platform:
  "android" }`; locale = the device's. `TileDisplay.resolve` → label = `title` (else
  `displayName`), subtitle = `value` (API 29+), state = `ACTIVE` / `INACTIVE` by `isOn` for a
  toggle, `INACTIVE` for a button, `UNAVAILABLE` when the slot has no control; icon =
  `drawSystemIconBitmap(symbol)` white. `tint`, `private`, `status`, `actionHint`: no tile
  equivalent (ignored). The tile is a plain (non-`ACTIVE_TILE`) service: the system binds it
  each time the panel opens, so a state change made while the app was closed (a widget tap)
  shows without a push.
- **Tap** (`onClick`): `requiresAuth` and `isLocked` → `unlockAndRun`. `ControlTap.of(config,
  toggle ? !isOn : null)`; `patch` → `applySetLocked` + `widget-state-changed` to a live plugin
  + Glance `updateAll` (widgets may share the state); `action` → `enqueueAction(group, action,
  payload JSON text, "control.<id>")` + `widget-action-pending`; `open` → `url` as
  `ACTION_VIEW`, else the launch intent and a queued `$open` (as Apple's open intent),
  through `startActivityAndCollapse` (a `PendingIntent` on API 34+); then the tile redraws.
- **`requestAddControl { id, slot }`**: no slot → reject (`tauri-widgets controls` not run);
  below API 33 → reject `Unsupported:` (Rust maps it to `Error::Unsupported`); else enable the
  slot first (a disabled one answers 1002 with no dialog), then
  `StatusBarManager.requestAddTileService(component, displayName, icon, …)` and resolve the
  code. The system call sits behind a function parameter so tests see the slot state at the
  moment of the call.
- **`getActiveControls`**: `tiles_added` ∩ manifest ids → `[{ id }]` (no instances: no per-tile
  configuration on Android).
- **`getControlPushTokens`**: `Unsupported` on Android in Rust (C1); no native method.
- **Quick actions**: `setQuickActions { items }` → `ShortcutManagerCompat.setDynamicShortcuts`
  (short label = `title`, long label = `subtitle ?: title`, icon = `systemName` glyph bitmap,
  intent = the launch intent + extras `tauri_widgets_shortcut` = id, `tauri_widgets_item` =
  the item JSON; rate-limited → reject). `getQuickActions` = the dynamic shortcuts' items.
  `pinQuickAction { id }` → `requestPinShortcut` of the dynamic shortcut with that id;
  `pinned: false` when there is none or the launcher cannot pin. Manifest quick actions are
  published as dynamic once (first `load()` with none published).
- **Delivery**: an intent with `tauri_widgets_shortcut` → `url` opens with `ACTION_VIEW`, else
  `enqueueAction(group, id, payload JSON text, "shortcut")` + `widget-action-pending`; the Rust
  drain and the listener gate (0005) deliver it once. Cold start: `load()` reads
  `activity.intent`; warm: `onNewIntent`. The extra is removed after handling, so a recreated
  activity does not deliver it again.
- **`setWidgetState`** also asks every enabled tile to redraw (a control's state may have
  changed), as Apple reloads the control.

### Manifest and CLI

The library manifest declares the pool (`TauriTile1…4`, `android:enabled="false"`,
`BIND_QUICK_SETTINGS_TILE`, `QS_TILE` filter, `TOGGLEABLE_TILE`, white vector icon, label
`@string/tauri_widgets_tile_<n>`), so manifest merging adds them to every app and nothing is
written into `gen/android`'s `AndroidManifest.xml` (Tauri owns parts of it). The QS editor shows
the service label before the tile is bound, so `tauri-widgets controls` writes
`src-tauri/gen/android/app/src/main/res/values/tauri_widgets_tiles.xml` (when `gen/android`
exists): one `tauri_widgets_tile_<n>` string per used slot = `displayName`, overriding the
library's generic "Control <n>".

### Testing

- Kotlin `CorpusControls`: every `tests/fixtures/controls/*.json` through `TileDisplay`.
- Kotlin `StoryTile`: manifest + slot map → sync enables exactly the used slots
  (`ShadowPackageManager`); the tile shows the default, a toggle tap writes state, queues the
  action, redraws; a button with `set` / `open`; `requiresAuth` while locked runs only after
  unlock; `requestAddControl` enables the slot before the system call; added / removed tiles
  are what `getActiveControls` lists.
- Kotlin `StoryShortcuts` (`ShadowShortcutManager`): publish → read back → pin → a launch intent
  queues one `widget-action` and is consumed; `url` items open instead; manifest items seed
  once.
- Emulator story `scripts/sh/android-controls-story.sh` (`cmd statusbar add-tile` /
  `click-tile`, `cmd shortcut`), run by hand; device-only checks are listed there.

### C3 as built

- `StoryTile` runs on SDK 31 only: Robolectric shadows `startActivityAndCollapse(Intent)`, not
  the API 34 `PendingIntent` variant (emulator / device check). Robolectric's
  `requestPinShortcut` moves the shortcut out of the dynamic list, so the story launches from
  the pinned one.
- The library manifest marks the tile services `tools:targetApi="24"` (minSdk 23; lint
  `NewApi` flagged them); every `Tiles` call is behind an API 24 check.
- Manual / device-only (listed in `scripts/sh/android-controls-story.sh`): OEM QS editors and
  disabled slots (open question 2), the `requestAddTileService` dialog and its codes, the
  unlock prompt of a `requiresAuth` tile on the lock screen, `open` on API 34+, launcher
  long-press shortcuts and the pin dialog.

## Implementation notes C4 (desktop: jump list, Dock menu, tray helper, `.desktop` actions)

C4 fills the desktop bodies left by C1. Controls stay `Unsupported` on Windows / Linux (the
capability cells); macOS controls are C2's. `pinQuickAction` stays `Android` only.

### One seam: `QuickActionShell`

```rust
/// What the OS shows for one quick action (`src/surfaces.rs`).
pub struct ShownQuickAction { pub id: String, pub title: String, pub subtitle: Option<String>,
                              pub arguments: String /* "--tauri-widgets-action=<id>" */ }
pub trait QuickActionShell: Send {
    fn show(&mut self, items: &[ShownQuickAction]) -> Result<()>;
}
pub fn shown_quick_actions(static_: &[QuickAction], dynamic: &[QuickAction]) -> Vec<ShownQuickAction>;
pub fn install_quick_action_shell<R>(app: &AppHandle<R>, shell: Box<dyn QuickActionShell>) -> Result<()>;
```

- Owner: `Surfaces` keeps the shell inside its write mutex (`write: Mutex<Box<dyn
  QuickActionShell>>`), so publishing and the `quick_actions` store write are one critical
  section and nothing else holds the shell. Mobile gets a no-op shell (the native plugin shows
  its own list).
- The shown list: the manifest's static items whose id no dynamic item reuses, in manifest
  order, then the dynamic ones (a dynamic item with a static id replaces it — the same lookup
  order as `handle_args`). `arguments` is the one flag; ids use the widget-id charset, so no
  quoting.
- `set_quick_actions` (desktop): validate → `Unsupported` check → `shell.show(new list)` →
  store. A failing shell returns its error and leaves the stored list unchanged.
- `install_quick_action_shell` replaces the shell and shows the current list at once. The
  plugin's `setup` calls it with the platform shell, so the manifest's static items are shown
  at start (capability `surface.quickActionsStatic`); tests and apps with their own surface call
  it with theirs (the fake in `story_quick_actions`).
- Platform shells: Windows `JumpList` (`src/windows/jump_list.rs`), macOS `DockMenu`
  (`src/desktop/dock_menu.rs`), Linux none (`NoShell`: static items come from the `.desktop`
  file, the tray helper reads the list).

### Delivery

`surfaces::deliver(app, id) -> bool` is `handle_args` minus the argv parsing; `handle_args`,
the tray helper and the Dock menu all call it (one queue + `poll_once`, 0005 gate).

### Windows jump list (feature `taskbar`, default on)

`windows` 0.62 (already in the graph through tauri), features `Win32_UI_Shell`,
`Win32_UI_Shell_Common`, `Win32_UI_Shell_PropertiesSystem`, `Win32_System_Com`,
`Win32_System_Com_StructuredStorage`, `Win32_System_Variant`, `Win32_Storage_EnhancedStorage`,
`Win32_Foundation`. `show`: `CoInitializeEx(APARTMENTTHREADED)` (S_FALSE / changed mode
tolerated; uninit only when it succeeded) → `ICustomDestinationList` (`DestinationList`) →
empty list: `DeleteList(None)`; else `BeginList` → `IObjectCollection`
(`EnumerableObjectCollection`) of `IShellLinkW` (`ShellLink`: path = `current_exe()`,
`SetArguments(arguments)`, `SetDescription(subtitle or title)`, `PKEY_Title` = title through
`IPropertyStore` with a `VT_LPWSTR` `PROPVARIANT`, `Commit`) → `AddUserTasks` → `CommitList`.
The launched process gets the flag: cold start → the app's `handle_args(std::env::args())`
in `setup`; with `tauri-plugin-single-instance` → its callback's `argv` (warm). Thumbnail
toolbar: not taken (0010 Consequences). Without the feature `show` is a no-op (logged once).

### macOS Dock menu (`src/desktop/dock_menu.rs`, raw objc runtime like `island.rs`)

- `DockMenu::show` only replaces the list in the module's one static (`(id, title)` pairs and
  the tap callback); no AppKit call, so it is thread-free and testable.
- `install(app)` in `setup` (main thread): `NSApp` nil (no AppKit app: tests on
  `MockRuntime`) → skip, logged at debug. Else the delegate's class (`object_getClass([NSApp
  delegate])`, tao's `TaoAppDelegateParent`): if it already responds to
  `applicationDockMenu:` → logged, nothing replaced (a future tao implementation wins);
  else `class_addMethod(cls, applicationDockMenu:, imp, "@@:@")`, then `setDelegate:nil` /
  `setDelegate:d` so AppKit re-reads what the delegate implements (setup runs before
  `applicationDidFinishLaunching:`).
- `applicationDockMenu:` builds a fresh autoreleased `NSMenu` from the static list on each
  open; every `NSMenuItem` targets one `TauriWidgetsDockTarget` (own `NSObject` subclass, action
  `tauriWidgetsQuickAction:`) and carries its id as `representedObject` (an index could point
  at another item after a `setQuickActions`). The action reads the id and calls `deliver`.
- The add-once rule is tested in `src/desktop/dock_menu.rs` (private objc helpers, a fresh
  class pair: added once; a class with its own method is left alone). The real Dock is a
  manual check (unrun list).

### Tray helper (all desktops, `tauri_plugin_widgets::quick_actions`)

`menu(&app) -> tauri::Result<Menu<R>>` (items `MenuItem::with_id("tauri-widgets-action:<id>",
title)`, the shown list) and `handle_menu_event(&app, id: &str) -> bool` (`false` for any
id without the prefix, else `deliver`). The app attaches it to its own `TrayIconBuilder` and
calls `menu` again after `setQuickActions` (Tauri menus are app-owned; the plugin keeps no
menu handle). `menu_entries(&app) -> Vec<(menu id, title)>` is the testable half.

### Linux `.desktop` actions (CLI)

`desktopActions(m) -> string | null` in `src-cli/lib/controls.ts`: `Actions=<a>;<b>;` and one
`[Desktop Action <a>]` group per static quick action (`Name=<title>`, `Exec={{exec}}
--tauri-widgets-action=<id>`; the identifier is the id with characters outside `[A-Za-z0-9-]`
replaced by `-`, made unique with `-2`, `-3`). `tauri-widgets controls` prints it with the
instruction to paste it into the bundler's `desktopTemplate` (`bundle.linux.deb` / `rpm`);
nothing is written (Tauri generates the `.desktop` file). Golden
`tests/cli/fixtures/controls/desktop-actions.txt`.

### Tests (red before green)

- `story_quick_actions::the_shell_shows_static_then_dynamic_items` (fake shell: start, set,
  override, failing shell keeps the stored list, invalid list never reaches the shell).
- `story_quick_actions::the_tray_menu_routes_clicks` (`menu_entries`, `handle_menu_event`: ours
  delivered once, a foreign id is `false`).
- `src/desktop/dock_menu.rs` unit: add-once on a fresh class, an existing method kept.
- CLI: `desktopActions` golden + identifier mapping in `tests/cli/controls.test.mjs`.

### C4 review follow-up

- Tests never reach the OS surface: `init_with_store_paths_and_shell(paths, shell)` takes the
  shell before `setup`; with one given, `setup` never builds the platform shell (no Dock
  `class_addMethod`, no `ICustomDestinationList`). The harness passes `NoShell` or the story's
  fake (`App::clean_with_shell`). `install_quick_action_shell` keeps the new shell even when its
  first `show` fails (error returned).
- Tray without manual rebuilds: `quick_actions::on_change(app, f)` wraps the current shell
  (`Notify { inner, f }`: `inner.show` first, `f` only after it succeeded) and calls `f` with
  the list now and on every shown list. `attach_tray(app, tray_id, base)` (feature `tray` =
  `tauri/tray-icon`) is `on_change` + `run_on_main_thread` → `tray_by_id(id).set_menu(menu_with(base(app), items))`:
  the app's own items (`base`, rebuilt each time) first, then the quick actions.
  `menu(app)` = `menu_of(app, current list)`; it is tested on Windows only (muda creates macOS /
  GTK menus on the process's main thread, which libtest never gives a test).
