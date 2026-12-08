# Changelog

## Unreleased

### Breaking
- Rust MSRV is 1.90 (`rust-version`; Tauri 2.12 needs it), the same for the push crate. Not higher: features stabilized in 1.91–1.100 would only tidy a few spots (`array_windows`, `assert_matches!`, `strip_circumfix`), not worth a newer toolchain than Tauri's.
- Android `minSdk` is 24 (Tauri's own minimum; was 23). API 23 code paths are gone.
- Live activities have no state: `ActivityContent::validate` and `registerActivityTemplate` refuse a `set` in any slot (the typed JSX already did). It passed before and, on iOS, wrote `state:activity.<id>`, which no activity view reads.
- `set_widget_config_from_path` is no longer in `widgets:default`: grant `widgets:allow-set-widget-config-from-path` on its own. It reads only regular files under the resource and app data dirs (canonicalized, no symlink escape), and every failure is one generic error.
- `transport: "auto"` and its probe are removed. `"auto"` in `tauri.conf.json` (or `WIDGET_TRANSPORT`) reads as unset with a warning, the same in the plugin, `validate` and `doctor`. Rust: `TransportKind::Auto` and `config::env_transport_override` are removed; `TransportKind::default()` is the effective default (`widgetContainer` on macOS, `appGroup` elsewhere).
- One colour grammar in every renderer (Rust / Adaptive Cards, desktop, Swift, Kotlin, Android activity tint): `#RGB`, `#RGBA`, `#RRGGBB`, `#RRGGBBAA`, `transparent`, the documented semantic and system names (`label`, `tertiaryLabel`, `systemRed` … `systemGray`, …), light / dark pairs. Anything else (CSS names such as `red`, `" #fff"`, unknown names) leaves the field unset (element default), where some renderers drew black or accepted CSS names before.
- TypeScript: colour fields are `ColorValue` built from `ColorString`, not `string`; a colour held in a plain `string` variable needs a cast or a typed constant. Optional fields follow the schema.
- The built-in desktop renderer (`widget.html`, `renderWidget`) no longer fetches `source` itself: the host fetches it (secrets, throttling, refresh taps). A page that embeds `renderWidget` gets the data from the host.
- Resolve contract v4: `env` is a read-only binding root filled by each renderer; a config that used `env` as its own data key must rename it. A config with `requires: { resolve: 4 }` falls back on older apps.
- Stored values are always compressed (ADR 0015): every value of the widget store, the Wear mirror, the Apple Watch mirror and every activity content state (plugin and push crate, every size) is the envelope `{"n": <bytes>, "z": "<base64 raw deflate>"}`. Readers take plain values (0.8.0 stores, older push servers) as they are, so nothing migrates; an envelope that does not decode is an error (`getItems`, `getWidgetConfig`) or an unreadable value for a renderer, never its raw text. A value over 4 MiB decoded (`MAX_STORED_VALUE_BYTES`) is refused on write. Apps or extensions on plugin 0.8.0 cannot read stores or pushes written by this version: ship the app update before the push server. `COMPACT_THRESHOLD` (1536) is removed.
- Windows Widgets Board: the provider is the app's copy of the template, so re-run `init-windows --force` after updating (it now copies every provider source, `WidgetCodec.cs` and `BoardHelper.cs` included); `doctor` flags a copy older than the plugin's `TemplateVersion`.
- Resolve contract v5: `values` on the config and on each timeline entry, read as `{{entry.…}}` (the active entry's `values`, else the config's; whole, never merged). `entry` is a new built-in root: a config that used `entry` as a loop variable keeps working (loop variables shadow it), but JSX `<Repeat as="entry">` is now a type error. A config with `requires: { resolve: 5 }` falls back on older apps.
- JSX has one path (ADR 0009 amendment): `order.jsx`, `order.t` / `ref` / `path` (and the same on activity kits) and the template `ui` argument are removed. Import the components and `ref` / `t` / `path` from `tauri-plugin-widgets-api/jsx` and register the kit; `Register` also takes a union of kits (`typeof order | typeof weather`), and a check passes when it holds in at least one of them. The JSON output is unchanged. Migration:
  ```tsx
  // before
  const order = defineWidget({ data, templates: { row: (arg: PathHandle<Item>, { Text }) => <Text>{arg.title}</Text> } });
  const { VStack, Text } = order.jsx;
  <Text>{order.ref("data.eta")}</Text>;
  // after
  import { Text, VStack, ref, type PathHandle, type WidgetElement } from "tauri-plugin-widgets-api/jsx";
  export const order = defineWidget({ data, templates: { row: (arg: PathHandle<Item>): WidgetElement => <Text>{arg.title}</Text> } });
  declare module "tauri-plugin-widgets-api/jsx" { interface Register { widget: typeof order } }
  <Text>{ref("data.eta")}</Text>;
  ```
- Mobile: a native `setWidgetConfig` failure now rejects the call (no silent `setItems` fallback with `ok: true` in the trace). `widgetAction` with a refused group is `Invalid` instead of being dropped.

### Added
- Windows Widgets Board with the app closed: `set` taps (`$toggle`, `$inc`, `{{state.…}}` filled at the tap) apply, timeline entries switch at their time and timers move on. The provider starts the app exe in a helper mode (`--tauri-widgets-board`, checked first in `init()`) that runs the plugin's own card and state core (`board::card` / `board::tap`, the same the host uses) under the store lock and exits; `$state` and the action are queued for the app. Board cards now show the stored state (were defaults only), and a `link` / `button` / `toggle` with `set` but no `action` taps (was a URL with nothing in it).
- Extra-large widget size: optional `extraLarge` layout (WidgetKit `.systemExtraLarge`: iPadOS, macOS), resolved like the other sizes in every port and `env.family: "extraLarge"`. A missing `extraLarge` draws `large` (Apple drew `medium` in that family before); the other sizes draw `extraLarge` only when nothing else exists (Android Glance and the Windows Board have no such size). iPhone has no `.systemExtraLarge`: its extra-large (iOS 27+, 4×6 portrait, `.systemExtraLargePortrait`, `@available(iOS 27.0)` in the iOS 27 SDK) draws `large`. `TauriTimeline.homeFamilies` lists small … `.systemExtraLarge` plus the portrait family on iOS 27; the `init-ios` / `init-macos` templates and the example pass it; desktop windows take `size: "extraLarge"`. Shared fixtures `tests/fixtures/sizes/`.
- iPhone extra-large (iOS 27, WidgetKit `.systemExtraLargePortrait`, 4×6): optional `extraLargePortrait` layout, resolved like the other sizes in every port, `env.family: "extraLargePortrait"`. A missing one draws `large` (as before); the other sizes reach it only last (`tests/fixtures/sizes/extra-large-portrait.json`). The example Analog Clock has one (every city's dial below the large face).
- Android: three widget picker entries, Small (2×2), Medium (4×2) and Large (4×4) (`TauriGlanceWidgetReceiverSmall` / `Medium` / `Large`). The entry gives the first layout; the placed size decides after, so resizing works from every entry. The generic entry stays for existing placements and `requestWidget`, hidden from the picker.
- Activity permission: `checkActivityPermission()` / `requestActivityPermission()` (Rust `check_activity_permission` / `request_activity_permission`, in `widgets:default`) answer `granted` / `denied` / `prompt` / `prompt-with-rationale`: Android 13+ `POST_NOTIFICATIONS` with the system prompt (Tauri `checkPermissions` / `requestPermissions`, alias `postNotification`), iOS the Live Activities switch, desktop `granted`. The example asks before it starts an island demo.
- Push sender crate `tauri-plugin-widgets-push`: APNs Live Activity start / update / end, WidgetKit widget and control reloads, FCM v1 for Android activities, 10 s connect / request timeout. The widget extension reports its push token to `push-token-endpoint`.
- One stored-value codec in every port (Rust `codec`, the push crate, Swift `TauriCodec` and the iOS plugin's copy, Kotlin `WidgetCodec`, C# `WidgetCodec`), held to the shared vectors and stores of `tests/fixtures/codec` (each port writes `by-<port>.json`, the Rust reference decodes them all). Values are decoded lazily: a reload decodes only the drawn placement's values.
- Timeline entries that carry only `values` (contract v5): the example's live presets (Analog Clock, Live Metrics and every `ticking()` preset) write their layouts once and step their values, at the same cadence as before.
- Typed JSX (ADR 0009): automatic JSX runtime (`tauri-plugin-widgets-api/jsx-runtime`), generated per-element components and typed layouts, `defineWidget`, `toJsx` (prints a `WidgetConfig` as a typed module), `Register` to type the plain `/jsx` imports with an app's kit. JSX also runs on servers (the kit loads the app API lazily). The docs constructor has a JSON / JSX switch.
- `env` binding root: the surface (`family`, size, `showsBackground`, `renderingMode`, `isStale`, …) on Apple, Android, desktop and Windows renderers; `env.accessoryKind` (`circular` / `rectangular` / `inline`) next to `env.family: "accessory"` on the Lock Screen. Activity `small` slot (Watch / CarPlay) with slot-limit warnings.
- Placement lifecycle (ADR 0008): `onWidgetLifecycle` (`added` / `removed` / `resized` / `reconfigured` as a diff against an acknowledged snapshot), placement ids on Android and iOS, listeners counted per webview.
- Images (ADR 0008): `image.asset` (an image bundled with the extension); `preloadImages` / `clearImages` image store read by every platform, with a `skipReload` opt-out; `image.accentedMode` (`accented` / `desaturated` / `accentedDesaturated` / `fullColor`, Apple `widgetAccentedRenderingMode`, iOS 18 / macOS 15).
- Secrets and refresh (ADR 0008): write-only widget secrets (Keychain, Android Keystore, desktop) used in `source` headers and sent only to `plugins.widgets.secretHosts`; host-fetched `source`; `refresh: "source"` on `button` / `link`; a changed or deleted secret refetches the placements naming it. CLI `validate` flags a secret outside headers.
- Bundled defaults and previews (ADR 0008): `init --initial` bundles a validated default config (Android asset, Apple extension, `init-windows --initial` Widgets Board card); `WidgetConfig.preview` is the data of the system picker preview; bundled Live Activity templates.
- Dev preview: `liveWidgets(import.meta.hot, build)` shows configs and activities on a device through HMR.
- Controls, StandBy and quick actions (ADR 0010), on every platform: `tauri-widgets.controls.json` manifest (`tauri-widgets controls`: validate, `tauri.conf.json` copy, `TauriControls.generated.swift`, `Info.ios.plist` quick actions, Android tile labels, Linux `.desktop` actions); iOS 18 / macOS 26 controls (toggle, button, `open`, `open.url`, configurable, `requiresAuth`, control push); Android Quick Settings tiles and app shortcuts; Home Screen quick actions on iOS; Windows jump list, macOS Dock menu, tray helper `quick_actions::attach_tray(app, tray_id, base)` (the app's own items from `base`, then the quick actions) and `handle_args` on desktop; JS `setControls`, `reloadControls`, `getActiveControls`, `requestAddControl`, `getControlPushTokens`, `setQuickActions`, `pinQuickAction`; JSX `ControlToggle` / `ControlButton`. StandBy reads `env.showsBackground` / `env.renderingMode`.
- iOS Live Activity buttons in the app process: `TauriLiveActivity(appProcessTaps: true)` (the `init-ios` template) runs taps as a `LiveActivityIntent`; each tap is queued in the App Group first, so it survives a killed app.
- Options-object call forms for every function that took positional arguments (`setWidgetConfig(config, { group, widgetId, skipReload, instance })`, `setItems`, `getItems`, `startActivity`, `updateActivity`, `endActivity`, `preloadImages`, `setControls`, …): same IPC as before.
- `widgetErrorKind(e)`: the stable kind of a rejected call (`Unsupported`, `Invalid`, `UnknownControl`, `ControlShapeChanged`, else `"Error"`), generated from Rust `Error::KINDS`; `SourceStatus` for `source` errors.
- `ApplyOutcome.ignored`: JSON pointers of sent fields no element of this version knows (dropped, not stored).
- `getActivityPushToken`, `onWidgetStateChange`, per-stream `pollPendingWidgetActions`.
- `refreshWidgetSource(widgetId, { group, instance })`: the `refresh: "source"` tap's path from JS (one-minute throttle per placement) on desktop, Android and iOS; it answers `started`, `throttled` or `no-source`. iOS makes the extension's cached response due and reloads the timelines.
- `src/limits.rs`: every contract limit in one place; TS, Swift and Kotlin limits are generated from it.
- CLI: `--dry-run` on every writing command, `--asset` for `init-ios` / `init-macos`, `init-ios --control-push`, url controls.
- Real-iPhone XCUITest of the example app (`scripts/sh/ios-device-uitest.sh`, `tests/ios-ui/DeviceUITests`): launch, Live Activity on the Lock Screen and Dynamic Island with update and end, `appProcessTaps` button → JS; screenshots to `target/device/apple/iphone-*.png`. `scripts/sh/iphone.sh` drives the phone step by step (`RemoteControl`) with a timeout, a screenshot per command and the debug build's JS log.
- Apple Watch widgets and complications: TauriWidgets builds for watchOS (package watchOS 10, templates 11); the watch draws the config's `accessory` layout in every family (`TauriTimeline.accessoryFamilies`: circular, rectangular, inline and the watch-only `corner`), `env.platform: "watchos"`, `env.accessoryKind: "corner"`. Render goldens in the watch simulator (`scripts/sh/watch-render.sh`).
- Apple Watch mirror (ADR 0013): with `plugins.widgets.watch: true` the iPhone sends the store's `config:` / `data:` / `state:` / `instances:` / `source-due:` keys to the watch app as WatchConnectivity application context after every write of the app process and at each launch / activation (extension writes wait for those), stored in plain text on the watch; watch taps go back as a seq-numbered outbox (one id per watch app install, capped at 64 taps / 32 KiB), applied exactly once into `pending_actions` (`$tap`, heard by `onWidgetAction`) and acknowledged; an iPhone store epoch keeps a wiped store from applying a tap twice. The plugin never replaces a `WCSession` delegate the app already set. The iPhone is the authority. `getWatchStatus()` (Rust `get_watch_status`, in `widgets:default`) reports `supported` / `paired` / `watchAppInstalled` / `mirroring` / `lastError`. Proven on paired iOS / watchOS 27.2 simulators by `scripts/sh/watch-e2e.sh`; not verified on devices ([Apple Watch and CarPlay](https://s00d.github.io/tauri-plugin-widgets/features/apple-watch-carplay)).
- Wear OS (ADR 0014): `init-android --wear` adds a watch app (`gen/android/wear`) and the opt-in modules `:tauri-widgets-wear` / `:tauri-widgets-wear-phone`; the phone mirrors every App Group over the Wearable Data Layer with the ADR 0013 wire (plus `blobs`, `fetchedTs`, `secretsRev`, `activities`). The watch draws a tile (`small` layout, ProtoLayout, a placement picker per tile, layouts scaled into the round screen's square; `--tiles <n>` adds tile slots, as the carousel offers each tile once), complications from the new `complication` slot (`text`, `title`, `value` / `min` / `max`, `icon`, `tap`; short / long text, ranged value, monochromatic / small image; push only) and an app screen with every placement; images travel as content-addressed blobs, `source` is fetched on the watch (the fresher of its own and the phone's response), live activities show as ongoing notifications, links open on the phone; watch taps reach `onWidgetAction` exactly once. Proven on Wear OS emulators paired headless (`pnpm e2e:wear`). `env.platform: "wearos"`, `env.family: "complication"`. `getWatchStatus()` reports the Wear watch on Android. Glance Wear widgets are not built (alpha). Not verified on device ([Wear OS](https://s00d.github.io/tauri-plugin-widgets/features/wear-os)).
- Apple Watch parity (ADR 0014): the watch mirrors every App Group it carries (`TauriWidgetsAppGroups`, `plugins.widgets.watchGroups`); the iPhone mirrors every group it ever wrote at launch; every placement and instance is listed and offered (`AppIntentConfiguration` watch widget with recommendations); store and url images and the iPhone's `source` responses are pulled by the watch; secrets reach the watch Keychain only with `plugins.widgets.watchSecrets: true`; the app screen ticks; the corner draws the `complication` slot as its curved label with a gauge; widget-extension writes reach the watch through the running app (Darwin notification); watchOS 26 controls from the same generated `TauriControls` (`tauri-widgets controls` writes `src-tauri/watch-widget`), taps applied by the iPhone.
- CLI: `init-ios --watch` adds the `WatchApp` and `WatchWidgetExtension` targets (embedded under `<App>.app/Watch/`, same App Group), the watch templates and `plugins.widgets.watch: true`.
- CarPlay notes: the iOS 26 CarPlay Dashboard draws `small` without its background (`env.showsBackground: false`, as StandBy); the `init-ios` template shows `.disfavoredLocations([.standBy, .carPlay], for: [.systemSmall])` to opt out. Not verified in a car.
- iOS: `TauriWidgetView(entry:, appProcessTaps: true)` runs a home-screen widget's `action` taps in the app process (as `TauriLiveActivity(appProcessTaps:)` does): JavaScript gets the tap at once, a killed app is started in the background.

### Changed
- Apple Watch mirror: a phone context carrying `resent` now makes the watch send its outbox again (it was ignored). The iPhone app could be handed the older of two outbox contexts sent 41 ms apart and then waited for a resend that never came. Wear OS follows the same rule. The iPhone also mirrors the `controls` key.
- Android: the Glance-free code (resolve, store keys, secrets, `source` fetch, bitmap drawing, Material Symbols) moved to `android/core`, compiled by the plugin and the Wear module; no behaviour change.
- `setWidgetConfig` no longer fetches remote `image.url`s on the command path (desktop and iOS; Android does not prefetch). A cached image is filled at once; otherwise the config is stored without `data`, one background fetch per URL runs (the 60 s failure backoff stays), and the config is stored again with the `data:` URI when it lands (push and reload as for any changed config), unless a newer config was stored meanwhile. Rust: `image_prefetch::prefetch_remote_images` returns the URLs it left unfilled and never fetches.
- Android: updates of one live activity closer than 1 s are coalesced (the latest shows at the end of the window); a start, an update after a quiet second and a push show at once. A 70 ms update loop re-posted the notification at that rate: Android drops a package's posts above about 5/s, and each re-post collapsed an expanded notification.
- Android: in a row, the span from the first text to the last expanding spacer shrinks before the children after it, so a long title no longer pushes a trailing button out of the widget (SwiftUI HStack / desktop flex-shrink); a row that fits is unchanged.
- Android icons are real Material Symbols glyphs. The library bundles a subset of Material Symbols Outlined (Apache-2.0), about 14 KB per font, made by `scripts/sh/material-symbols-subset.sh`. It covers the icons of `src/icons.rs`, mapped through the codepoints. SF `….fill` names draw the FILL 1 instance. Unknown names keep the emoji fallback. Labels draw their icon as a glyph too. The desktop and island renderer (`@font-face` from `widget-src/generated/material-symbols.ts`, about 40 KB in `widget.html`) and the Widgets Board icon PNGs (`icons::icon_svg`, rasterize) draw the same glyphs. Adaptive Card text keeps the emoji.
- Icons: rows for `cloud.bolt.rain.fill`, `sun.max.circle.fill`, `diamond.fill`, `timer`, `square.grid.2x2`, `lightbulb`, `lightbulb.fill` (they drew "•" / "●"); a test keeps the Kotlin table equal to `src/icons.rs`.
- Example presets are alive with the app closed, from demo data and the plugin's own mechanisms (no network): timeline entries move Weather, Crypto, System, Revenue, Social, Quote, Live Metrics and the Music queue on by themselves; timers, relative dates and time-driven bars run Fitness, Battery, Countdown, User Profile and Dark Mode Demo; every preset but Calculator / Tasks has an in-widget `set` tap (switch coin / page / goal / city, follow, mark paid, mute, request crossing, …) beside its app `action`s. Each preset is a shared resolve fixture (`tests/fixtures/resolve/example-*.json`, all four ports), and `tests/unit/corpus_example_presets.test.ts` keeps them in step and fails a preset with nothing time-driven or nothing to tap.
- Core structure (ADR 0012): one owner per piece of state. A clock and a keyed scheduler (monotonic time, wall time only for wall-clock dues) run fetch wakes, Board timers, poll sources, island hover, delayed dismissal and the tap poll as jobs instead of a thread per wait. Every plugin event goes through one outbox, emitted in order with no plugin lock held. The listener gate is per page: a reload closes that page's streams until it polls again. One write core for `set_widget_config` / `set_widget_data` / `set_widget_instances` on desktop and mobile; unchanged data or instances store and reload nothing. Delivery, surface and store-reload commands are async.
- Store (ADR 0011, 0012): one locked read-modify-write for state and controls, delta writes, freshest copy by nonce across transports, take-by-stream (native polls take only open streams, the rest stays queued); macOS reloads are jobs after every pending write; a macOS write over an unreadable transport fails instead of overwriting the store.
- The typed store gate is lenient: unknown element types, known elements with a bad field and non-object roots are stored as sent (`WidgetElement::Unknown`) and reported by `validate_config` as warnings; bad top-level fields fall back to their defaults.
- Activity templates resolve at render time on desktop (with the stored data, `env`, time and locale) and in their own scope (`strings`, `templates`, `defaultLocale`) on every platform. `end` removes `config:` / `data:` / `stale:` of the activity; a desktop end whose final content fails is not ended and returns the error.
- Whole numbers are 0..2^53-1 and a whole float is an integer in every port; `{{data.obj}}` prints one canonical JSON text.
- Mobile reload throttle covers every reload, on the app clock.
- Android: the default group is `group.<identifier>` as in Rust (legacy package-name stores still read); `tauri_widget_group` on `<application>` works. The plugin stays on `androidx.core` 1.9 / `compileSdk 35`: `androidx.core` 1.17 needs `compileSdk 36` and AGP 8.9.1 in every app, and Tauri 2 projects generated before mid-2025 use AGP 8.5.1.
- macOS `open` control without a url opens `<scheme>://control/<id>` with the app's first deep-link scheme (`handle_args` turns it into the `$open` action, as on iOS); without a scheme `tauri-widgets controls` refuses the manifest.
- iOS `getActiveWidgets` names Lock Screen placements `accessory`; the accessoryCircular root is centred. The `init-ios` template no longer enables the accessory families by default.
- Windows: Board cards with a running timer are rebuilt each minute; activity toast progress (and its title / body) updates in place; Adaptive Card backgrounds follow the host theme.

### Deprecated
- Positional call forms of `setWidgetConfig`, `getWidgetConfig`, `setWidgetConfigFromPath`, `setItems`, `getItems`, `startWidgetUpdater`, `startActivity`, `updateActivity`, `endActivity`, `registerActivityTemplate`, `setWidgetInstances`, `onWidgetStateChange`, `setWidgetSecret`, `deleteWidgetSecret`, `setControls`, `getControls`, `onWidgetLifecycle`, `pollPendingWidgetActions`, `preloadImages`, `clearImages`, `getWidgetTrace`: pass an options object. `docs:lint` fails on a deprecated call in the docs.
- Rust `models::resolve_activity`: use `resolve_activity_with` (without a context, time / locale / env resolve empty).

### Removed
- `transport: "auto"` (see Breaking), `TransportKind::Auto`, `env_transport_override`.
- `env.locale`: `{{locale}}` is the one way to read the locale.
- Generated `WireTypes.kt` and the unused Swift surface enums; dead store / transport helpers (ADR 0012 §5).

### Fixed
- Wear OS: after a phone store reset, a watch whose outbox was already emptied no longer makes the phone force a resend forever: an empty outbox never asks for one (the e2e emulators sent ~15 contexts a second).
- `setWidgetConfig` / `setWidgetConfigFromPath`: writes of one widget reach the plugin in call order (each waits for the one before it to be answered). Two async commands in flight could land out of order, so a live tick sent just before a new config (`startWidgetUpdater` stopped, then a new preset) overwrote that config until the next write.
- Linux (`layer-shell` feature): a widget window with a non-normal layer on GNOME Wayland (Mutter has no layer-shell protocol) no longer aborts the app; it is an ordinary window with the desktop hints there. The layer surface is used only where the compositor supports it (KDE, wlroots).
- Desktop renderer (Windows, Linux, macOS windows): a card under unstyled root wrappers (root `vstack` → `link` → card: Quote and Countdown `small`) fills the widget as on Apple, instead of ending at its content with the surface below.
- macOS example install (`scripts/sh/macos-install-example.sh`) quits the widget extension that still runs the replaced binary: chronod rejected its timelines ("Bundle version did not match"), so every placement froze and a newly added one stayed a placeholder. Troubleshooting documents the same for apps.
- Apple: a canvas inside a link (`set`, `action` or `url`) draws at its size; the hugging link gave it no size and it shrank to a dot (Analog Clock `large`: the second city dial).
- Taps on a widget whose app has not taken an earlier action yet (a killed app: Calculator `5 − 2 − 1 =`): a `set` or action tap that reads the state (`{{state.…}}`, `when` variants) no longer fills from the state before that action's handler ran. It goes to the queue as a `$tap` envelope behind the action (iOS / macOS, Android, Windows Board alike); `onWidgetAction` takes envelopes one at a time (a callback's returned promise is awaited), applies each `$tap` filled from the state then (new command `apply_widget_tap`, in `widgets:default`) and runs its filled action before the next one. Shared fixture `tests/fixtures/tap-queue/`. Return the handler's promise from `onWidgetAction` callbacks that write state.
- Apple: a card under unstyled root wrappers (root `vstack` → `link` → card with a background, Countdown small) fills the widget; its background no longer stops short above a white strip.
- Windows: `setWidgetConfig`, `setWidgetData` and a `source` fetch no longer build the Widgets Board card inline (Adaptive Card plus rasterized canvases and icons, tens to hundreds of ms): the widget's `BoardCard` job builds it on the scheduler thread, still at most once per `BOARD_CARD_MIN_MS`.
- Adaptive Cards: a `spacer` in a column is an empty `height: "stretch"` container (only the height left over), not a blank text line; on the Windows Widgets Board that line pushed the bottom row out of a full card (Traffic Light medium "Cycle: 60s" half cut off).
- Windows Widgets Board: a timer shows whole minutes that stay true until the next redraw (`3 min`, `<1 min`, `1 h 05 min`) instead of seconds that went stale between the minute redraws ("0:24" with 5 s left); the card is redrawn when that count changes. `showHours` has no effect on the Board.
- Windows Widgets Board: a small canvas (no `flex`, at most 96 px wide) is a picture of its own size in an `auto` column; stretched, its column took half the card (Traffic Light medium: text cut off).
- A store file with a UTF-8 BOM (Windows PowerShell 5 `Set-Content -Encoding UTF8`, Notepad) reads on desktop and macOS; it was "unreadable store file". The Windows provider already read it.
- Apple: a widget no longer crashes on a progress bar (or linear gauge / chart) inside a `link` (Countdown preset; SwiftUI "view origin is invalid: (nan, …), (inf, 6.0)" in `GeometryReaderLayout`). A link around a bar or chart is a block (no `fixedSize`, so the bar gets a finite width and the link's spacers open up), and every computed fill width, fraction, thickness, ring side and chart extent is finite and clamped; negative frame sizes and a non-positive `aspectRatio` are dropped. Shared fixture `tests/fixtures/render-safety/extremes.json`, run in every port (`StoryRenderSafety` in Swift and Kotlin, `story_render_safety` in Rust and TS). The same inputs fixed elsewhere: Kotlin (chart `yMin` above the data or `yMin > yMax` threw; huge frames overflowed bitmap and RemoteViews sizes, now capped), Rust rasterizer (negative stroke / canvas sizes, NaN dash arrays, a usvg panic on a huge canvas is an error), TS renderer (negative / NaN / Infinity bar and ring sizes, negative frames).
- Apple, app-process taps: in a widget whose layout holds an app-process tap, every `set` tap runs in the app too, so a later tap never applies in the extension ahead of an earlier one still on its way to a killed app (Calculator digits overtook the operators).
- Taps faster than the redraw on keys drawn as `when` variants (consecutive siblings with `when`, the same `type` and `label`): the tap acts as the variant the state shows at the tap, not the drawn one (Calculator: an operator tapped before the redraw of the last one stored the operand again instead of chaining). Resolve puts the group's variants in the drawn `set` (`__variants__`, `when` tests not on `state` decided when drawn); `fill_tap` / `fillTap` picks one in every port. Shared fixture `tests/fixtures/tap/when-variants-before-redraw.json`.
- Apple, app-process taps (`appProcessTaps: true`): a key whose `when` variants send an action runs its `set` tap in the app (`TauriWidgetAppActionIntent` / `TauriActivityActionIntent` with `patch`), so the chosen action reaches an app that is suspended or killed; it went into the extension's queue and waited for the next launch.
- Apple: the store reads and writes the bare-id `UserDefaults` suite (`com.x` for `group.com.x`) only when there is no App Group container. On iOS that suite is private to each process: a map left there (written while the App Group was unavailable) could carry a higher nonce than the App Group store, win the pick in that process and be written back over the shared store — a tap that started the app put an old config (another preset) on the widget.
- Example: a debug config (`debug-config.json`) forgets the remembered preset, so a later launch no longer re-applies that preset over it.
- Windows Widgets Board: a card whose column stacks two or more `size: "Stretch"` images (Traffic Light: three lamp canvases) drew blank, the whole card; those images are `Auto` now. Not a size limit: a 30 kB version drew blank too, one `Stretch` image per column draws.
- Example presets keep moving for two hours with the app closed (`WINDOW_MS` in `presets/live.ts`): Traffic Light (was ~1 minute; cycle now 60 s), Analog Clock (15 min), Live Metrics (30 min), Music (one pass of the queue).
- Taps faster than the widget redraws (iOS holds a widget's reloads ~3 s after an app-process tap; the Calculator typed `1`, `2` as `2`): `{{state.…}}` in `set`, `action` and `payload` is filled at the tap from the state right before it, not when drawn, on every port (Swift intents, Android receiver and tiles, desktop window through the host's locked `set_widget_state`, `renderWidget`). Shared `tests/fixtures/tap` chain, run by every port. iOS 27+: `TauriWidgetView(appProcessTaps: true)` taps are a plain intent run in the app (`allowedExecutionTargets = .main`), with no reload hold; below 27 they stay a `LiveActivityIntent`.
- Android: a 4×4 widget on a phone grid (about 285×444 dp on a 5-column launcher) draws the large layout (it needed 320 dp of width and drew medium). The reported placement size is the portrait slot (`MIN_WIDTH` × `MAX_HEIGHT`).
- Android: a widget action carries its placement (`instance`, the appWidgetId until one is picked), the scope its `set` wrote. The example answers taps with `setWidgetState(…, { instance })`; its widget-wide answer was shadowed by the tap's keys, so the Calculator kept the typed entry after an operator or `=` (`1 + 2 +` showed `23`).
- macOS: `refreshWidgetSource` and a stored or deleted secret also refresh the native WidgetKit widget (a secret change stamps every stored config whose source header names it): the host stamps `source-due:{widgetId[#instance]}` and reloads through the write queue (ADR 0012), and the extension refetches a cached response older than the stamp, as iOS and Android do.
- Example presets: Crypto line charts scale from `yMin` (the price no longer looks flat against a 0 baseline); System medium gauges sit side by side inside the widget; Social small followers cell shows a `person.2.fill` icon, not an 8 pt dot; User Profile stats stay on one line (`lineLimit` + `minimumScaleFactor`, tighter spacing); Upcoming Payments avatars have a fixed frame (a zstack took the cell width) and medium shows three rows.
- Apple renderer parity with desktop / Android: a `flex` stack keeps its own alignment in the grown slot (a vstack from its `alignment`, an hstack from the start), so grid rows line up; a `spacer` without `minLength` is 0, not SwiftUI's ~8 pt; a linear `progress` keeps desktop's 48 pt minimum (was 72); bar chart labels use the secondary text colour, not 70 % white.
- Example: Tasks "Open App" is a link (`tauri-widgets-example://tasks`) and opens the app (it was an `action`, which never does); the widget-action listeners open only after the saved preset is restored, so a tap that started the app reaches the preset's handler; the Calculator widget uses `appProcessTaps`.
- Delivery and core (ADR 0012): a Rust lifecycle listener that syncs no longer deadlocks; `getActiveWidgets` and lifecycle sync list only the asked group; an older `source` fetch never overwrites a newer one (one global generation, checked inside the store write); a widget window is listed and fetched only after it was built; a dismissal deletes keys only while no new run exists; poll sources push only on change.
- Store: a macOS read right after a write no longer misses it; a reload from inside a reload only queues; Android tick and Live Update fixes, placements kept after a backup restore; activity content limit on the escaped size; Adaptive Card `${` / backtick escaping; Windows widget data replaced atomically and kept out of AppData virtualization.
- Android: activity `tint` / segment colours read the wire format; `progressSegments` keep their ratios; an update no longer revives an activity after a reboot; `endActivity` honours final content, `dismissAfterMs` and `dismissalPolicy`, and the final notification has no action buttons; `set {k: null}` removes the key; io commands reject on an exception; images decode at their drawn size; dynamic shortcuts capped at the launcher's limit.
- Desktop: an instance window shows its own config over the widget-wide one; Windows widget windows use https for the `widgetview` protocol; Adaptive Card flex children no longer truncate (`$1…`).
- Apple: `WidgetActionIntent` is not discoverable in Shortcuts; `widgetAccentedRenderingMode` applies before sizing.
- iOS: widget taps queued while the app was in the background are delivered when it returns to the foreground under the scene lifecycle (tao 0.35+, iOS 27 SDK), where `RunEvent::Resumed` no longer comes; the host also drains on window focus.
- Apple: a layout taller or wider than the widget keeps its top-leading corner (the overflow is cut at the bottom / right). The root frame grew to the layout and WidgetKit centred it, so the title and first rows were cut off (Calendar preset).
- Apple: a circular `gauge` with a fixed `frame` draws its ring in that frame (it was always 56 pt, so an 18 pt Dynamic Island compact slot showed nothing).
- iOS: `init-ios` compiles `TauriAppIntents.swift` into the app target, so Live Activity buttons with `appProcessTaps` run in the app. A Tauri app target has no Swift sources, Xcode extracted no App Intents metadata for it, and the taps ran in the widget extension. The example uses `appProcessTaps`, has a Lock Screen layout in the Battery preset and says "long-press the Dynamic Island" on iOS.
- Example app: the island demos no longer report "slow update" for a call that spanned a background stretch (it timed the suspended webview; native `updateActivity` takes under 30 ms).
- Example app: presets and the Editor write with `setWidgetConfig` directly, so a native write failure shows in the app log (it went to `startWidgetUpdater`, which only logs a failed tick to the console, and the app said "Applied").
- iOS plugin package: the test target is declared only when `ios/Tests` exists, so the crates.io package loads in SwiftPM.
- CLI: macOS `TauriControls.generated.swift` and `signing --apply` / `--write-entitlements` use the macOS app group (`tauri.macos.conf.json` first) and no longer overwrite it; `doctor` reads `tauri.macos.conf.json` and accepts the default App Group and no `plugins.widgets` block; more than 4 controls give the first 4 Android tiles and a warning; Swift string literals escape every control character; `init-ios` falls back to the CLI's own Swift package; `init-windows` validates `--clsid` / `--package-name` and XML-escapes names; the preview server reports the port it bound.
- npm package ships `schemas/controls-manifest.v1.json` and leaves out the Windows template tests.
- Example app: one WidgetBundle with the widget, Live Activities and controls; widget windows get `widgets:renderer` only. iOS project regenerated by `init-ios` (the extension compiles `ios-widget/`), UIScene manifest (`TaoSceneDelegate`), deployment target 15.0, Tauri 2.12 and swift-rs 1.0.9, so it builds and launches with Xcode 27.
- macOS: `scripts/sh/macos-install-example.sh` installs the example and waits until `linkd` indexed its App Intents; setup docs say to `lsregister -f` after every install.
- `timer.alignment` is part of the model (Rust, schema, TS, JSX `Timer`): the plugin dropped it, so Android drew an aligned live timer at the start. Android also aligns the time's text inside its box (count-up slack no longer pulls it off-centre).
- An identical `setWidgetConfig` is a no-op on every port: the plugin keeps the hash of the config each widget last stored (any other write of that key forgets it) and compares with it first, then with the store. Android stores Kotlin's preprocessed JSON, so the store comparison never matched there and every identical config was applied again.
- Android: widget redraws (Glance state sync, nonce bumps, `update` / `updateAll`) run on their own queue, coalesced per widget, so `setWidgetConfig`, `setItems`, `setWidgetState` and the reloads answer once the store is written instead of waiting behind the launcher's recompositions.
- `startWidgetUpdater` sends a config only when it changed since the last one it sent (no reload either). A fast live tick that built the same config re-sent it every time; on Android, with the Analog Clock live (~100 KB every 100 ms), Live Activity updates took 140–260 ms. Android activity updates also read the notifications once per update and build a coalesced update only when it is shown. The example clock ticks every second. An Android activity notification build no longer looks icon names up or queries the launch intent on every update (once per process): ~34 ms → ~12 ms on a Mi A2, and the update command no longer copies its content.

### Security
- Widget secrets are sent only to hosts in `plugins.widgets.secretHosts` (exact or `*.domain`, set in `tauri.conf.json`, not from JavaScript); with no list secrets are never sent and the source fails with `secret-host-not-allowed`. Enforced in Rust, Swift and Kotlin over one fixture corpus; a url with `\` has no host; secret names are validated before lookup.
- Secret values and filled headers with control characters are rejected; Keychain items are `AfterFirstUnlockThisDeviceOnly`; desktop `source` fetches with a secret follow no redirects.
- New `widgets:renderer` permission set for widget and island windows (read store and config, receipt, taps, close, island): grant it instead of `widgets:default`.
- `set_widget_config_from_path` confined and out of the default set (see Breaking).
- SVG images are rasterized only from `data:` hrefs (no local files) and capped at 4096 px per side.
- Windows reserved names (`con`, `nul`, `com1`, …) are refused as image keys and group names.
- Android: shortcut launches trust only the shortcut id; the configuration activity ignores an `appWidgetId` not bound to the app; lock-screen hosts get bitmaps instead of content URI grants.
- Push crate errors no longer contain the APNs token URL.

### Known limitations
- iOS / macOS: the widget extension reads `secretHosts` as the app last stored it; after an app update that changes the list, the extension uses the old list until the app is launched once. (Android stamps the list with the install time and sends no secret until the plugin loads again.)
- Chart colours (`rasterize`) still accept loose CSS names such as `red`; they move to the colour grammar with a chart golden re-record.
- Device-only checks pending: iOS `appProcessTaps` in-app run, Android OEM Quick Settings tiles, Linux widget window minimum size.

## 0.8.0

### Added
- Live activities: `startActivity` / `updateActivity` / `endActivity` / `listActivities`, templates with data-only updates (`registerActivityTemplate`), push tokens, state and content events. iOS Lock Screen and Dynamic Island, Android ongoing notifications.
- Desktop Dynamic Island: a live activity as a pill at the camera notch on macOS, and the same pill on Windows and Linux (`activitySurface: "island"`); compact around the notch, expanded on hover.
- Local state: `state` defaults and `set` on `button` / `toggle` / `link` (`"$toggle"`, `"$inc"`, `"$dec"`) change the widget in place without the app; `setWidgetState` / `getWidgetState`, `widget-state-changed` event.
- Data without the layout: `setWidgetData(widgetId, data)` with `{{data.path}}` bindings; `source` lets the widget fetch JSON from a URL itself.
- Dynamic content: `when` conditions, `repeat` lists from arrays, reusable `templates` / `use`, localized `strings`, `requires` for newer configs on older apps.
- Scheduled entries (`entries: [{ at, small, … }]`) switched without the app, and the `transition` hint (`opacity`, `slide`, `numeric`).
- Instances: one widget placed several times with its own config and data (`setWidgetInstances`, `getActiveWidgets`, Apple "Edit Widget" choice).
- Android: widget scheduler, configuration activity, loading / error / preview layouts, Samsung widget info.
- `getWidgetPushToken` for widget push updates on iOS.
- Docs: Features section with recordings, a standalone widget constructor page, animated home page.

### Changed
- The resolve contract (bindings, conditions, state) is shared and tested across Rust, TS, Swift and Kotlin (contract v3).
- Windows Adaptive Cards: exact colours, unique ids, progress bars, shape and image sizes, ZStack sizing closer to the other renderers.
- Element types (`ContentMode`, `ChartType`, …) are generated from the schema (`guest-js/generated`); `ContentMode` adds `stretch` / `center`, `ChartType` adds `point`.

### Fixed
- Rendering differences between platforms found by golden screenshots on iOS, Android, macOS, Windows, Linux and the desktop renderer.

## 0.7.0

### Breaking
- Rust: `WidgetsPluginConfig::transport` is `Option<TransportKind>` (unset = platform default).
- macOS: with `transport` unset the host writes into the widget extension's container (`widgetContainer`), not the App Group. Sandboxed Mac App Store hosts set `"transport": "appGroup"`.
- Android: `WidgetActionReceiver` removed (taps go through the action callback queue).

### Setup is simpler
- No `plugins.widgets` block needed: `appGroup` defaults to `group.<identifier>`, `transport` to `widgetContainer` on macOS and `appGroup` on iOS. JS `group` is optional (defaults to the App Group), `widgetId` defaults to `"default"`.
- `init-macos` writes `tauri.macos.conf.json` (Linux / Windows builds no longer run `build-widget.sh`); the Swift package path is resolved on every build instead of baked into `project.yml`.
- `init-ios` adds the widget extension target and the TauriWidgets package to `gen/apple/project.yml` (XcodeGen) and keeps app entitlements: no manual Xcode steps. Widget code lives in `src-tauri/ios-widget`.
- `init` detects platforms from the host OS and `gen/apple`; `--platforms` overrides.

### Fixed
- macOS: Developer ID builds showed "No configuration" (the sandboxed extension cannot open a `group.*` container without a provisioning profile). Default transport is now `widgetContainer`.
- Widget taps lost or delivered twice: cross-process lock on the Apple store; Android queues every tap and notifies a running app (`widget-action-pending`); Windows clears drained actions on disk.
- iOS widget pinned to a stale copy in its own container.
- Android: plugin commands off the UI thread (remote images loaded, no `NetworkOnMainThreadException`); reload throttle removed; builds with AGP 9 / Kotlin 2 apps from the current `tauri android init`; button labels centered.
- Images downsampled before decode (Swift, Android); image prefetch walks `List.children`, caches failures, evicts old entries.
- `set_widget_config` no longer blocks the main thread; `set_widget_config_from_path` reads regular files up to 4 MB only.
- `createWidgetWindow`: works without `group`, reuses a window with the same label.
- Linux layer-shell window closes with `closeWidgetWindow`.
- Trace JSON fields are camelCase (matched the TS types).
- `startWidgetUpdater`: several updaters per widget, throwing handlers no longer drop the batch.
- Render library: several `renderWidget` hosts no longer share timers and handlers.
- CLI: Windows data paths (Roaming), `clean` covers Linux and the macOS container, `preview --open` on Windows, runs from inside `src-tauri`, reads `tauri.conf.json5` / platform confs.

### Changed
- Docs site moved from VitePress to Nuxt (Nuxt UI + Nuxt Content), same URLs. JS reference, Tauri commands, permissions and changelog pages are generated from the sources at build time; diagrams are committed SVGs instead of client-side mermaid. Element anchors are now `#vstack` (was `#el-vstack`).

## 0.6.2

### Fixed
- `tauri-widgets --version` reads `package.json` (was hardcoded `0.5.0`)
- `exports` exposes `./schemas/*`; `./render` has CJS + `default`
- `renderWidget` no longer reads `location.search` / `#root` at import; `group` / `widgetId` are session options
- `tauri-widgets tools` errors on npm installs (`scripts/` is not published)

### Changed
- npm package description covers all host platforms

## 0.6.1

### Fixed
- Keep `gtk` **0.18** as a direct Linux dependency (layer-shell remap, GTK main-thread checks, CI `libgtk-3-dev`). Do not bump to 0.19: `gtk-sys` `links = "gtk-3"` clashes with Tauri 2.
- Guest `@tauri-apps/api` range is `^2` again (wide Tauri 2 support; not `>=2.12.1`).
- Playwright desktop tests pin `locale` + `timezoneId` so `date-timer` geometry does not depend on the host TZ.

### Changed
- Compatible lock/tooling bumps (Tauri 2.12.1, TypeScript 5.9, Playwright, Rollup, mermaid 12). TypeScript 7 skipped (`@rollup/plugin-typescript`). Breaking crates (`base64` 0.23, `resvg` 0.48, `schemars` 1, `ureq` 3, `x11rb` 0.14) left on current majors.

## 0.6.0

### Added
- JS render library: `tauri-plugin-widgets-api/render` (`renderWidget` in a host div, no Tauri)
- Docs widget constructor (schema inspector, click-to-insert outline, Up/Down/Duplicate)
- `set_widget_config_from_path` / `setWidgetConfigFromPath` (permission in `widgets:default`)
- `ListElement.children` in generated TS / schema (rich list rows)
- Stress / probe visual cases and light-theme goldens

### Changed
- Desktop `widget-src` split: library host vs chrome IIFE (`widget.html`)
- Docs Playground/Constructor render in-page; dropped iframe sandbox copy pipeline
- VitePress 2 + mermaid renderer

## 0.5.0

Mega-refactor toward one IR SoT and aligned renderers.

### Added
- Host-side `normalize()` before store write (`textStyle`, semantic colors, stack spacing defaults, capability degradations)
- Desktop widget sources as TypeScript (`widget-src/`) bundled into `widget.html`
- Consumer CLI (`tauri-widgets`) with `tools` proxy to maintainer stands
- Wire catalogs: Swift `Generated/WireCatalog.swift`, Android `WireTypes.kt` via `gen-native`
- Measured `schemas/capabilities.coverage.json` (CI; omitted from publish)
- Light-theme visual cases (desktop / iOS / macOS)

### Changed
- Split renderers into layout/text/media/data/interactive/spacing groups (Android Glance, SwiftUI, Adaptive Cards, desktop HTML)
- Split `guest-js` into `api/*` barrel; docs generator into `scripts/.../generate/*`
- Publish packaging: npm schemas whitelist; crates.io excludes goldens/docs/scripts (~10 MB → ~1.4 MB)

### Fixed
- Desktop theme resolution (`?theme=` → `data-theme` → `matchMedia`)
- Android unit tests via JDK 17 wrapper (`scripts/sh/android-gradle.sh`)

## 0.4.3

### Fixes
- docs.rs build: stop passing `--cfg docsrs` via `rustc-args` (it infected dependencies and broke `winnow` on current nightly); detect docs.rs via `DOCS_RS` in `build.rs`

## 0.4.1

### Breaking (Apple host transport)
- macOS host no longer fan-outs writes across three channels at runtime
- Choose one driver in `plugins.widgets.transport`: `appGroup` | `userDefaults` | `widgetContainer` | `auto`
- Require `plugins.widgets.appGroup`; wrong/missing config fails plugin init (loud)
- Override with `WIDGET_TRANSPORT`; iOS accepts `appGroup` only
- Unchanged `setItems` values skip disk write / nonce bump

### Cleanup
- Removed Mac-side SVG Adaptive Cards compositor (`gen-windows-goldens`) and fake `tests/golden/windows/*.png`; keep `tests/snapshots/adaptive/` + PreviewHost for real WinUI3 pixels
- `rasterize` no longer in default features (opt-in resvg)
- Dropped empty Cargo features `windows` / `macos` / `ios` / `android` / `all-platforms` — backends follow `target_os`
- `gtk` is optional under feature `linux`
- Removed dead Kotlin helpers (`sparkline`, `countRenderableChildren`, `maxRenderableItems`)

## 0.4.0

First public cut of the redesign (unpublished drafts were never released separately).

### Breaking (data / identity / actions)
- Required `widgetId` on `setWidgetConfig`, `getWidgetConfig`, `startWidgetUpdater`, and built-in `createWidgetWindow`
- Storage keys: `config:{widgetId}`, `pending_actions`, `__meta_nonce__`, `__meta_updated_at__`
- Action envelope: `{ action, payload?, ts, widgetId, group }`
- iOS rejects groups that do not start with `group.`
- `Option` IR fields omit `null` on serialize (`skip_serializing_if`)
- `startWidgetUpdater` default `intervalMs` is **5000**
- No public Rust fluent `builder` module — author via JS / serde JSON
- Removed unused `WidgetItem` type

### IR SoT / DX
- Rust `models.rs` is IR source of truth; TS types from `IR_SPEC` emitter (`pnpm codegen`)
- Capability matrix (Core vs Extended) + `validate_config` warnings on config change
- JSON Schema `schemas/widget-config.v1.json`; golden fixtures + core layout snapshots

### Transport / platforms
- Config hash per `(group, widgetId)`; Apple multi-transport fan-out + freshest-by-nonce read
- iOS `pollPendingActions`; mobile drains pending actions on `Ready`/`Resumed`; updater also polls
- Android: live `setWidgetConfig`, image preprocess, `appWidgetId → widgetId` mapping, targeted Glance sync
- Desktop `poll_pending_actions`; transparent widget windows (macOS needs `macos-private-api`)

### Render parity (selected)
- Android: spacer flex, canvas density, gauge aspect, bar baseline, zstack alignment, capsule `2s×s`, textStyle>fontSize, list caps
- Swift/HTML: vertical divider in hstack, text alignment, frame-before-background, zstack alignment, timer cleanup

### Tooling
- CI: `cargo test --lib`, android/ios `cargo check --lib`, codegen drift, `pnpm build`
- Dropped library `[profile.release]` override; `android/.gradle` / `local.properties` gitignored

### Known / deferred
- macOS UserDefaults transport still write-mostly; `{app_id}.widgetkit` own-container hardcode; 500ms macOS action poller redesign
