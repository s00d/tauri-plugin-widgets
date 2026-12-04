# 0008 — Bundled defaults, lifecycle events, image store, source secrets, compact activities, device preview

Status: Accepted

## Context

Ideas from comparable projects (Voltra, DivKit, home_widget, react-native-android-widget,
expo-live-activity, react-native-widget-extension) that this plugin lacks:

- Before the app's first run, Apple widgets show "No configuration" and the Android picker
  preview has nothing to draw.
- The app learns about added / removed / resized placements only by polling
  `getActiveWidgets()` ([0002](0002-placement-instances.md)).
- Images travel as base64 inside the config (`image_prefetch`), which bloats every store
  write and cannot fit an activity's 4 KB.
- `source` headers with tokens live in the config ([0003](0003-widget-fetched-source.md)), and
  on desktop the webview runs the fetch, so a token would reach page JavaScript.
- `source` refreshes only when its cache expires; the user cannot ask for fresh data.
- Android 15 picker previews are published on every config change, but the system allows
  about two per hour per provider.
- A rich activity layout hits APNs' 4096 bytes quickly.
- `preview` shows only the web renderer, and JSX layouts ([0007](0007-activity-push-env-jsx.md))
  are never shown on a device while they are edited.

Every part below reads and writes the shared store and delivers events to JavaScript, so it
follows the store and delivery invariants of [0011](0011-store-and-delivery-fixes.md)
(RMW under the store lock, delta writes, freshest-by-nonce reads, no event consumed before
its listener, retained values for late subscribers). That ADR's chunks land first.

## Decision

Nine parts, one section each. Ownership and order are in [Ownership](#ownership).

### 1. Bundled defaults and preview data

- `WidgetConfig.preview` — a data layer (shape of `data`) used **only** when the system asks
  for a preview: `context.isPreview` in WidgetKit snapshots and the Edit Widget gallery,
  Android `providePreview` / the `requestWidget` pin dialog, the CLI `preview` command. The
  render-time contract ([0001](0001-render-time-resolution.md)) gains it as the top data
  layer when the renderer's `isPreview` flag is set; otherwise it is ignored. Store writes,
  `setWidgetData` and the fetched layer never read or write it.
- A bundled default `WidgetConfig` (plus optional activity templates) per platform:
  - Apple: `init`, `init-ios`, `init-macos` take `--initial <widget.json>` and copy it into
    the widget extension bundle (`tauri-widgets-initial.json`), next to the `--asset` files
    of [0007](0007-activity-push-env-jsx.md) D. Bundled activity templates let push-to-start
    work on a fresh install before `registerActivityTemplate`.
  - Android: there is no `init` command. The app puts the file at
    `src-tauri/gen/android/app/src/main/assets/tauri-widgets/initial.json` (one documented
    step; `doctor` reports a missing or invalid file). The plugin reads it with
    `AssetManager`.
  - Windows Widgets Board: `init-windows --initial` copies it into the provider package; the
    provider uses it while `widget_data.json` has no config for that widget.
  - Desktop windows: none — the app is always running when a window exists.
- Read order in every native renderer, one function per port: **store → bundled default →
  built-in placeholder**. The bundled file is validated by the same `validate` code as a
  store write (CLI at copy time, Rust test on the corpus).

### 2. Lifecycle events: stored state + acked snapshot + diff

No second event queue. Placements already are stored state: `getActiveWidgets(group)`
returns them on every platform ([0002](0002-placement-instances.md)). Lifecycle events are
the diff between that list and the **last snapshot the app acknowledged**.

- Snapshot entry: `{ widgetId, instance?, placement, size? }`; key `placement` (the native
  id: Android `appWidgetId`, Apple configuration id, window label, Board id).
  `ActiveWidget` gains `placement` where it differs from `instance`; receipt-only entries
  (`lastSeenMs` without a live placement) are excluded from the diff.
- `lifecycle::diff(acked, current) -> Vec<LifecycleEvent>` is one pure Rust function:
  `added` (key new), `removed` (key gone), `resized` (size changed), `reconfigured`
  (`widgetId` or `instance` changed for the same placement). Two transitions between
  snapshots collapse (added then removed = nothing); documented.
- The acked snapshot lives in the app data dir (`widget-lifecycle-ack.json`, atomic replace,
  per group), outside the widget store, so it never bumps the store nonce or reloads widgets.
- Delivery (the 0011 rules): the `lifecycle` stream has its own listener gate.
  `onWidgetLifecycle(handler)` subscribes to `widget-lifecycle`, then calls
  `sync_widget_lifecycle(group?)`: the host reads the current list, diffs, emits, and only
  then writes the new ack. Without a listener nothing is acked, so a cold start reports what
  changed while the app was closed, exactly once.
- Triggers for a sync while a listener exists: app start / resume (all platforms); Android
  `onUpdate` (first sight of an id), `onDeleted`, `onAppWidgetOptionsChanged`, the configure
  activity — each only wakes the plugin (`widget-lifecycle-pending`, like
  `widget-action-pending`); Apple: app start / foreground and the widget push handler
  (WidgetKit has no callbacks, "added" may arrive late — documented); desktop: window create
  / close / resize; Windows Board: provider create / delete / context change (the provider
  already writes `board_widgets`).
- `onWidgetLifecycle` is the only API; there is no `pollWidgetLifecycle`.

### 3. Image store

- `preloadImages([{ key, url | data | svg, maxBytes? }])` downloads / decodes once and writes
  files into the shared container (App Group `widget-images/`, Android
  `files/widget-images/`, desktop app data `widget-images/`), each as temp file + rename
  (0011 atomic replace), under a total size cap (default 8 MiB, oldest evicted).
  `clearImages(keys?)`. Keys are `[A-Za-z0-9._-]{1,64}`.
- The image element's `asset` ([0007](0007-activity-push-env-jsx.md) D) resolves: bundled
  asset first, then the image store. `image_prefetch` stays for `url` in configs; docs point
  to the store.
- Activities reference images by key, so the 4 KB carries only the name.
- Desktop windows read store images through the host (`convertFileSrc` of the file), never
  as base64 in the config.

### 4. Source secrets and request variables

- `setWidgetSecret(group, name, value)` / `deleteWidgetSecret(group, name)`. Names
  `[A-Za-z0-9_]{1,64}`; values ≤ 4 KiB. No getter for JavaScript.
- Storage:
  - Apple (iOS and the macOS extension): Keychain generic password, service
    `tauri-widgets.<group>`, account `<name>`, **explicit** `kSecAttrAccessGroup`
    `<TeamID>.<group>` (the init commands add `keychain-access-groups` to the app and
    extension entitlements), `kSecAttrAccessibleAfterFirstUnlock` so a timeline fetch on a
    locked device still reads it. The macOS host writes through the Swift bridge it already
    links (`macos/WidgetReload.swift`, `macos_widget_*` C functions), so app and extension use one implementation.
  - Android: an AES-GCM key in **Android Keystore** (alias `tauri-widgets-secrets`, no user
    auth), ciphertext + IV in the `__tauri_widget_secrets__` prefs file. No
    EncryptedSharedPreferences (deprecated, extra dependency).
  - Windows host: DPAPI (`CryptProtectData`, current user) protected file in app data.
  - Linux host: a 0600 file in app data (documented as not encrypted at rest).
- `{{secret.<name>}}` is **not** a resolve root: the render-time contract does not know it.
  It is substituted only in `source.headers` values, at fetch time, by the fetcher of each
  port. Anywhere else (url, body, layout, data) it is a validation error. A missing secret
  fails the fetch (cache kept, receipt says `secret-missing`).
- Desktop source fetch moves to Rust: the host fetches for open windows and the Board
  (generalising today's Windows `board_fetch_source`), writes `fetched:{id}` with a delta
  write and pushes `widget-data-push`; `widget-src` loses its `fetch`. Secrets therefore
  never reach the webview.
- Secrets never enter the config store, receipts, traces, diagnostics or error texts.
- `source.url` may use `{{env.family}}`, `{{env.platform}}` (the `env` root of
  [0007](0007-activity-push-env-jsx.md) B) besides `{{locale}}` / `{{instance}}`. Still never
  `{{data.…}}`. The locale is `{{locale}}` only: `env` has no `locale` key (an earlier draft
  filled `env.locale` in source requests alone, which no layout could rely on), so there is
  one way to read it everywhere.

### 5. Refresh action

- Button / link action `refresh: "source"` marks the fetched cache of that placement
  **stale** (its timestamp set to 0 by a delta write) and asks for a redraw; the normal
  due-check then fetches. A refresh within 60 s of the last fetch attempt of that placement
  is a no-op (throttle), so repeated taps cannot hammer the server or the OS budget.
- Apple: an AppIntent in the extension (no app launch) marks stale and returns; WidgetKit's
  timeline reload fetches. Android: mark stale, then expedited unique work for that
  placement. Desktop / Board: mark stale, the host fetcher runs at once.

### 6. Picker preview fingerprint

- Android publishes `setWidgetPreviews` only when a fingerprint changes:
  `sha256(config JSON as stored ‖ preview layer ‖ bundled default bytes ‖ sizes ‖ renderer
  version)` — computed on the **inputs**, not on a resolved tree (resolving would depend on
  the clock and data and change every call). Stored in the meta prefs.
- `ApplyOutcome` gains `previewPublished: bool`.

### 7. Compact activity payload

- Compression is the **last** step before the wire: after server-side template expansion
  (`use`) and `filled()` default layout. A request whose JSON exceeds 1536 bytes is sent as
  `{ "z": "<base64 raw-deflate>", "n": <uncompressed byte length> }` inside
  `ContentState.json`. Readers inflate, reject when the result is not `n` bytes or
  `n > 65536`, and accept both forms: Swift `TauriActivityContent` (`COMPRESSION_ZLIB`,
  which is raw deflate), Android `TauriWidgetsPush` / `ActivityNotifications` (`Inflater`
  with `nowrap = true`), desktop notify / island.
- The 4096-byte check runs on the final bytes the consumer parses (0011, finding A1).
- The plugin (`startActivity` / `updateActivity` on iOS) and the `push/` crate use the same
  rule; `trace` shows the inflated JSON.

### 8. Device preview through the app's dev server

- No new WebSocket protocol, no Cargo feature. A debug build already runs the app's own dev
  server with HMR. New subpath `tauri-plugin-widgets-api/dev`:
  `liveWidgets(import.meta.hot, () => ({ configs, activities }))` applies the module's
  configs with `setWidgetConfig` and activities with `updateActivity` on load and on every
  HMR update, so WidgetKit / Glance / Board render the real thing while the layout (JSON or
  JSX) is edited. A no-op when `import.meta.hot` is absent (production builds).
- `preview` (CLI) stays the browser renderer for JSON files. JSX layouts preview through
  the app's dev server; the CLI gets no JSX compiler.

### 9. JSX on servers

- JSX is supported on servers only for the two things a server sends: **push bodies**
  (activity content for the `push/` crate or FCM) and **`source` responses** (the JSON a
  widget fetches). Widget configs are set by the app, not by a server.
- `tauri-plugin-widgets-api/jsx` and `/jsx-runtime` import nothing from `@tauri-apps/*`
  (a test enforces it). Docs: a Node handler returning a `source` response, and a push body
  built with JSX and sent with the push crate's JSON shape.

## Ownership

One chunk = one agent, files disjoint, commits on its own branch. All start after the 0011
chunks that touch the same files have merged (0011 "Order").

| Chunk | Parts | Files |
| --- | --- | --- |
| P1 | 1, 6 | `src/models/mod.rs` (`preview`), `src/codegen.rs` + regenerated decoders (`guest-js/generated/**`, `swift/Sources/TauriWidgets/Generated/**`, Android generated), `src/resolve.rs` (`isPreview` layer), `src/apply.rs`, `swift/Sources/TauriWidgets/{TauriWidgetProvider,InstanceIntent}.swift`, `android/src/main/java/TauriGlanceWidget.kt`, `WidgetBridgePlugin.kt` (preview publishing only), `src-cli/commands/{init,init-ios,init-macos,init-windows,doctor}.ts`, `src-cli/lib/{templates,preview}.ts`, `tests/fixtures/resolve/preview*.json`, `templates/windows-widget/WidgetProvider/Provider.cs` |
| P2 | 2 | `src/lifecycle.rs` (new), `src/commands.rs`, `src/desktop.rs` (window hooks), `src/mobile.rs`, `src/store.rs` (`ActiveWidget.placement`), `build.rs`, `permissions/**`, `guest-js/api/lifecycle.ts` (new), `guest-js/index.ts`, `android/src/main/java/{TauriGlanceWidget,WidgetConfigActivity}.kt`, `ios/Sources/WidgetPlugin.swift` |
| P3 | 3 | `src/images.rs` (new), `src/commands.rs`, `src/desktop.rs`, `src/mobile.rs`, `build.rs`, `permissions/**`, `guest-js/api/images.ts` (new), `guest-js/index.ts`, `swift/Sources/TauriWidgets/ImageStore.swift` (new), `android/src/main/java/ImageStore.kt` (new), `GlanceDraw.kt`, `widget-src/**` (asset lookup) |
| P4 | 4, 5 | `src/secrets.rs` (new), `macos/WidgetReload.swift` (secret C functions), `src/desktop/fetch.rs` (new, from `board_fetch_source`), `src/desktop.rs`, `src/commands.rs`, `src/mobile.rs`, `src/resolve.rs` (env in url), `src/normalize.rs` (validation), `build.rs`, `permissions/**`, `guest-js/api/secrets.ts` (new), `widget-src/main.ts` (fetch removed), `swift/Sources/TauriWidgets/{SecretStore.swift (new), TauriWidgetProvider.swift, WidgetActionIntent.swift}`, `android/src/main/java/{Secrets.kt (new), WidgetSource.kt, WidgetActionCallback.kt}`, `src-cli/lib/entitlements.ts` |
| P5 | 7 | `src/models/activity.rs`, `src/desktop/{notify,island}.rs` (readers), `src/trace.rs`, `push/src/**`, `swift/Sources/TauriWidgets/LiveActivity.swift`, `android/src/main/java/{TauriWidgetsPush,ActivityNotifications}.kt`, `tests/activity-push/**` |
| P6 | 8 | `guest-js/dev.ts` (new), `package.json` (exports), `docs/content/**` (dev preview page) |
| P7 | 9 | `tests/unit/story_jsx_server.test.ts` (new), `docs/content/**` (server page) |

Order: P1 → P2 → P3 → P4 (they share `commands.rs`, `build.rs`, `permissions/**`,
`guest-js/index.ts`, `TauriGlanceWidget.kt`, `src-cli`); P5, P6, P7 run in parallel with them
(P5 after 0011 chunk K4, which owns `src/models/activity.rs` first). P6 and P7 edit different
pages under `docs/content`.

## Testing

Kinds and rules as in `TESTING.md`: model (proptest / fast-check / hand-rolled step+check),
story (one journey, Given/When/Then), corpus (shared vectors read by every port). No sleeps;
test clocks and in-process servers. Every check runs without an emulator or a device:
Rust `tests/it`, Swift package tests on the macOS host, Robolectric, vitest, Playwright.

- P1
  - `corpus_resolve` (all four ports): `preview*.json` — the preview layer applies only with
    `isPreview`, is the top data layer, never leaks into a normal render.
  - `model_ipc`: `Cfg` generates `preview`; after every `SetConfig`, `GetConfig` round-trips
    it and a normal render equals the model's render without it.
  - Read order story per port: Swift `StoryDecoding` (store → bundle → placeholder with a
    test bundle), Kotlin `StoryWidgetPersistence` (Robolectric assets), CLI
    `tests/cli/init-ios.test.mjs` (`--initial` copies, `--dry-run` lists).
  - Kotlin `StoryGlanceBehaviour`: two applies with equal inputs publish once; a changed
    `preview` publishes again; `ApplyOutcome.previewPublished` matches.
- P2
  - New `model_lifecycle` (Rust, pure): actions `Add`, `Remove`, `Resize`, `Reconfigure`,
    `Subscribe`, `Unsubscribe`, `Sync`, `Restart` (memory lost, ack file kept); model =
    acked set + live set; check: events emitted = diff exactly once per listener session,
    nothing acked without a listener, collapse rule.
  - `model_ipc`: existing `OpenWindow` / `CloseWindow` actions also predict `widget-lifecycle`
    events once `Subscribe` ran.
  - Kotlin story: receiver callbacks send `widget-lifecycle-pending` only while the plugin is
    alive (Robolectric `ShadowAppWidgetManager`).
- P3
  - New `model_images` (Rust): `Preload(key, bytes)`, `Clear(keys)`, `Restart`; check after
    every step: files on disk = model set, total ≤ cap, no temp files left, invalid keys
    rejected by kind.
  - Corpus per port: `asset` resolution order (bundled → store → `url`).
- P4
  - Corpus `tests/fixtures/validate/secret-*.json`: `{{secret.x}}` outside `source.headers` is
    an error kind in every port's validator.
  - `model_ipc` gains `SetSecret(name, value)` / `DeleteSecret`; invariant after every step:
    no secret value appears in any IPC response, event payload, trace, diagnostics or store
    map.
  - Rust story `story_source_fetch`: in-process HTTP server; the host fetch sends the
    substituted header, writes only `fetched:{id}`, pushes `widget-data-push`; a missing
    secret keeps the cache.
  - Refresh: `model_ipc` `Refresh(id)` with the test clock — within 60 s no fetch, after it
    exactly one. Swift `StoryState` (intent marks stale), Kotlin `StoryWidgetState`.
  - Swift Keychain and Android Keystore storage: stories on the host / Robolectric
    (Robolectric has no real Keystore: the Kotlin store takes a `Cipher` provider, the story
    uses a software AES-GCM key).
- P5
  - `corpus_activity_push` gains compressed vectors read by Rust, `push/`, Swift and Kotlin
    (`tests/activity-push/compressed-*.json`, including an `n` mismatch and an `n` over the
    cap).
  - `model_activity`: generated content → compress → inflate round-trips; accepted iff final
    bytes ≤ 4096; below the threshold the plain form is sent.
  - Push crate `model_sender`: `Send` with `size: OverThresholdUnder4K` sends `z` + `n`.
- P6: vitest story with a fake `import.meta.hot` — load applies, an accepted update re-applies,
  dispose stops.
- P7: vitest test walks the built `dist-js/jsx*` import graph; any `@tauri-apps/` import fails.

## Consequences

- `preview` data, bundled defaults and the image store add read paths; each renderer keeps
  one read order, covered in every port.
- Lifecycle events are a diff, not a log: intermediate transitions between two syncs are not
  reported. On Apple "added" is seen at the next app start or push.
- Secrets add platform storage code on four platforms; the substitution rule is narrow on
  purpose. Apple secrets need a Team ID (keychain access group): ad-hoc macOS builds
  (`widgetContainer` transport) cannot share secrets with the extension.
- Desktop windows stop fetching in the webview: changes the desktop part of
  [0003](0003-widget-fetched-source.md) (fetch is now the host's on every desktop OS).
- Compression makes activity payloads opaque on the wire; `trace` decodes them. Rust and the
  push crate need a deflate implementation (`miniz_oxide`).
- Not taken: a device-preview WebSocket protocol, a CLI JSX compiler, a second lifecycle
  queue, EncryptedSharedPreferences.

## Owner decisions (2026-12-04)

- **Linux secrets:** file with mode 0600 in app data, no `keyring` / Secret Service dependency; documented as not encrypted at rest.
- **macOS ad-hoc builds (no Team ID):** no keychain access group, so the extension cannot read secrets. Accepted: `setWidgetSecret` returns a clear `Unsupported` error naming the missing Team ID, and `doctor` warns; no fallback storage.

## Implementation notes P1

Sections 1 and 6. One owner per piece of state; no new shared mutable state.

**Preview layer (contract).** `ResolveContext.is_preview: bool` (TS `isPreview?`, Swift
`isPreview: Bool = false`, Kotlin `isPreview: Boolean = false`); fixture `ctx.isPreview`.
`resolve(config, ctx)` first replaces `ctx.data` with `merge_data([ctx.data, config.preview])`
when the flag is set and `preview` is non-null, then runs unchanged (so `fallback` under
`requires` reads it too). `source_request`, `interpolate`, `resolve_fields` ignore it. The
renderer owns the flag: WidgetKit `TauriTimeline.preview` (gallery / `context.isPreview`),
Glance `WidgetPreview` (`providePreview`, `PinPreviewWidget`), the CLI `preview` server.
`WidgetConfig.preview: Option<Value>` is stored like any field; nothing writes into it.
Fixtures: `tests/fixtures/resolve/preview{,-ignored,-fallback}.json`.

**Bundled default file.** One format everywhere:
`{"widgets": {"<widgetId>": WidgetConfig}, "activities": {"<name>": template}}` (either map
optional; a file with neither is a bare `WidgetConfig`). The CLI owns
creating it: `--initial <file>` takes that map or a bare `WidgetConfig` (stored under
`"default"`, the template's widget id), validates every config with `validateWidgetConfig`
(the `validate` command's code) and fails on an error. Destinations: iOS
`src-tauri/ios-widget/tauri-widgets-initial.json` (the extension's sources folder, so
XcodeGen bundles it), macOS `macos-widget/Sources/tauri-widgets-initial.json`, Android
`gen/android/app/src/main/assets/tauri-widgets/initial.json` (placed by the app; `doctor`
reports missing / invalid).

**Read order, one function per port.** Swift `TauriTimeline.load(appGroup:widgetId:instance:bundled:)`
→ store snapshot, else `TauriBundledDefaults.rawConfig(widgetId:file:)` (snapshot `source`
`"bundle"`), else nil = placeholder; `timeline` and `preview` take `bundled: URL?`
(default `Bundle.main`'s file) so a story injects a file. Kotlin `Placement.read(context,
appWidgetId, bundled: ByteArray? = null)` → stored config, else `BundledDefaults.rawConfig`
(`fromBundle = true`), else null; a bundled config never binds a placement (bind keeps
needing a stored config).

**Preview fingerprint (Android).** `PreviewFingerprint` (in `TauriGlanceWidget.kt`, beside
the preview sizes it hashes) owns the last published value in the meta prefs
(`preview_fingerprint`). `of(config, bundled, sizes)` = sha256 over length-prefixed parts:
the raw config the preview draws (its `preview` layer included), the bundled file bytes,
`PREVIEW_SIZES`, `RENDERER_VERSION/CONTRACT_VERSION`. `publishIfChanged(context, publish)`
calls `publish` only on a new fingerprint and stores it only after
`SET_WIDGET_PREVIEWS_RESULT_SUCCESS`, so a rate-limited publish is retried on the next
apply. `WidgetBridgePlugin.setWidgetConfig` answers `previewPublished`;
`mobile.rs` copies it into `ApplyOutcome.preview_published` (`false` on desktop, iOS and an
unchanged write).

**State defaults on taps.** A `set` tap on a widget drawn from the bundled default takes
its `state` defaults from the config the widget draws: Swift
`TauriWidgetDataStore.applyStatePatch(…, bundled:)` (store config, else
`TauriBundledDefaults.rawConfig`), Kotlin `WidgetActionCallback(bundled)` →
`Placement.read(…, bundled)`. Desktop has no bundle: its widgets run inside the app, which
writes the config before any tap.

**Windows Board.** The C# provider draws only Adaptive Cards and the transpiler is Rust, so
`init-windows --initial` builds the cards at init time: the CLI pipes each config to the
plugin's `resolve-stdin` (`"board": true, "normalize": true`, the host's own
`normalize` + `board_card`; `TAURI_WIDGETS_RESOLVE_STDIN` or `cargo run --release` of the
crate `src-tauri` depends on) and writes `WidgetProvider/initial-cards.json` =
`{"cards": {"<widgetId>": card}}`, copied next to the exe by the csproj. `WidgetStore`
loads it once (`bundledCardsPath` injectable) and `GetInstanceCard` falls back to it after
the store (logical id, then `"default"`), data `{}`. Ceiling: resolved at `nowMs` 0 with the
default locale, so base layouts only (no `entries`, no localization) until the app writes.

**Bundled activity templates.** `activity-template:{name}` read order: store, then
`activities[name]` of the bundled file, then none (request as sent). Swift
`TauriActivityContent.init(…, bundled: URL? = TauriBundledDefaults.bundleURL)` via
`TauriBundledDefaults.activityTemplate(name:file:)` (also with no App Group); Kotlin
`ActivityNotifications.expandTemplate(c, content, group, bundled = BundledDefaults.bytes(c))`.
Windows has no Live Activities and drops `activities`.

## Implementation notes P6/P7

### P6 — `tauri-plugin-widgets-api/dev`

- `guest-js/dev.ts`, one function:
  `liveWidgets(hot, build, options?) -> Promise<void>`.
  - `hot`: the structural part of `import.meta.hot` it uses, `{ accept(): void;
    dispose(cb: (data: unknown) => void): void }` (Vite; webpack's `import.meta.webpackHot`
    has the same two methods). `undefined` (production build) → resolved promise, nothing
    called, so the dev module can stay imported in release builds.
  - `build: () => LiveSet | Promise<LiveSet>`, `LiveSet = { configs?: Record<widgetId,
    WidgetConfig>; activities?: ActivityContent[] }`. A function, not values, so the JSX is
    evaluated by the module version that calls it.
  - `options: { group?: string; onError?: (e: unknown) => void }` (default
    `console.error`); the returned promise never rejects, so an HMR run cannot leave an
    unhandled rejection.
- Flow: on every module run, `hot.accept()` (self-accepting: the bundler re-runs the edited
  module instead of a full reload, and that run calls `liveWidgets` again — this *is* the
  re-apply), `hot.dispose(() => live = false)`, then apply: each config through
  `setWidgetConfig(config, group, widgetId)`, each activity through `startActivity`
  (start, or update when the id already runs — so an edited activity shows without first
  starting it by hand; `updateActivity` would fail for an activity that is not running),
  sequentially, checking `live` before every call: once the old module version is disposed
  it sends nothing more, so a slow old run never overwrites the new layout.
- Built as its own rollup entry (`dist-js/dev.{js,cjs,d.ts,d.cts}`) next to `index`, with the
  API calls bundled in like the `jsx` entry; `package.json` gets the `./dev` export.
- Test: `tests/unit/story_dev_preview.test.ts`, one story with a fake hot context (records
  accept / dispose callbacks; `update(run)` runs the dispose callbacks, then the new module
  run, and fails like a full reload when nothing accepted) and `@tauri-apps/api/core` mocked
  as in `typed.test.tsx`: no hot → no IPC; load → one `set_widget_config` per config and one
  `start_activity` per activity; accepted update → the new layout is sent; a disposed run
  that was still in flight sends nothing more; a failed call reaches `onError`.
- Docs: `docs/content/1.guide/13.recipes/6.dev-preview.md`.

### P7 — JSX on servers

- Today `/jsx` imports `@tauri-apps/api/core` through `jsx/define.ts` (the kit's app-side
  wrappers `setData` / `setState` / `getState` / `register` / `start` / `update` / `end`).
  Fix inside `guest-js/jsx`: those wrappers load `../api/instances` / `../api/activity` with
  a dynamic `import()` on first call. The signatures are unchanged (they were already
  async); rollup emits the API as a lazy chunk, so loading `/jsx`, `/jsx-runtime` or
  `/jsx-dev-runtime` evaluates no `@tauri-apps/*` module.
- Test `tests/unit/story_jsx_server.test.ts` (vitest, reads the built `dist-js`, so it runs
  after `pnpm build` like `test:cli`): from each of `jsx`, `jsx-runtime`, `jsx-dev-runtime`
  in ESM and CJS, walk the **load** graph (static `import` / `export … from` / `require`,
  following relative files) and fail on any `@tauri-apps/` specifier; a lazy `import()` edge
  is listed separately and must lead only to the kit's API chunks. Then, as a server would,
  import the built `dist-js/jsx.js`, build a push body whose JSX layout equals the layout of
  `tests/activity-push/fcm-start.json`, and evaluate a shared `defineWidget` declaration.
- Docs: `docs/content/1.guide/13.recipes/7.jsx-on-servers.md`. A `source` response is data
  (the top data layer), so the server shares the app's `defineWidget` module and types the
  response as `Parameters<typeof kit.setData>[1]` (a top-level partial, the same merge rule);
  a push body is `ActivityContent` with a JSX `layout` (or `template` + `data`), sent as the
  push crate's `content` / the FCM `message.data` shape of `tests/activity-push/fcm-start.json`.
  The story rebuilds that fixture's layout with JSX and compares it.

## Implementation notes P2

Section 2. One owner of lifecycle state, everything else asks it.

**State owner.** `lifecycle::Tracker` (in `Widget`, desktop and mobile alike) owns:
the listener counts per group and webview label
(`Mutex<BTreeMap<group, BTreeMap<label, usize>>>`), the sync lock (one sync
at a time: read current → diff → emit → ack) and the ack file path
(`<app data>/widget-lifecycle-ack.json`, `{ "<group>": [Placement] }`, temp file + rename,
read once per process and then kept in memory — the Tracker is its only writer — so the
Windows poller's 100 ms sync does no file I/O when nothing changed; a restart loses only
listener counts). Nothing
else reads or writes the ack file; the widget store is never touched (no nonce bump).

**Types** (`src/lifecycle.rs`, serde camelCase):
- `Placement { widgetId, instance?, placement, size? }` — a snapshot entry.
- `LifecycleKind = added | removed | resized | reconfigured`.
- `LifecycleEvent { kind, ...Placement (flattened, the current entry; the old one for
  removed), previous?: Placement }` — `previous` on `resized` / `reconfigured`.
- Event `widget-lifecycle` payload: `{ group, ...LifecycleEvent }`, one event per change.

**Functions.**
- `diff(acked: &[Placement], current: &[Placement]) -> Vec<LifecycleEvent>` — pure, keyed
  by `placement` (last entry wins on a duplicate key), events in key order; for one key:
  `removed` / `added`, else `reconfigured` (widgetId or instance changed) then `resized`
  (size changed) — both when both changed. Two transitions between syncs collapse.
- `snapshot(live: &[ActiveWidget]) -> Vec<Placement>` — entries with a `placement`.
- `Tracker::sync(group, current: impl FnOnce() -> Result<Vec<ActiveWidget>>, emit) ->
  Result<usize>` — under the sync lock: nothing (0) unless the group has a listener; else
  read current, diff against the ack, `emit` each, and only then write the new ack (when
  something changed). A crash between emit and ack re-reports: at-least-once.
- `Tracker::listen(group, webview, ListenerChange::{Add, Remove})`, `Tracker::forget_webview(label)`, `Tracker::listened_groups()`,
  `Tracker::stop()` (desktop `on_exit`: listeners gone, so windows closing at exit are
  reported at the next start instead of acked to a page that is going away).

**`ActiveWidget.placement`.** Set on every *live* entry (the native id); receipt-only
entries have none, which is what excludes them from the snapshot. Each `Widget` gains
`live_widgets(group)` (the list before receipts are merged); `get_active_widgets` = that +
receipts as before; the snapshot is built from `live_widgets`, so iOS's receipt-expanded
instances never enter it. Placement ids: desktop window = label; Widgets Board = Board id;
Android = `appWidgetId`; Apple = `"<kind>|<family>#<n>"` (WidgetKit has no placement id: the
ordinal among identical configurations; a placed Apple widget cannot change family, so Apple
reports added / removed only, and no `instance`).

**Command.** `sync_widget_lifecycle(group?, listener?: "add" | "remove") -> u32` (events
emitted). `"add"` counts a listener for the group, then syncs; `"remove"` uncounts (no sync);
none = a wake: syncs only if the group has a listener. Unknown `listener` → error.

**Gate (ADR 0011 I5).** Lifecycle is not a queue: its gate is the Tracker's listener count.
Unlike `action` / `state`, the 10 s fallback does **not** open it (acking without a listener
would lose the changes the ADR promises to report), and removing the last listener closes it
again. `poll_pending_actions` does not know a `lifecycle` stream.

**Triggers** (each = `sync` of every listened group, a no-op without listeners):
- Desktop: `create_widget_window` / `close_widget_window` (built-in windows), a widget
  window's `Destroyed` (queued to the main thread, after Tauri dropped the window), and the
  macOS / Windows poller tick (`poll_once`; picks up `board_widgets` the provider wrote).
- Mobile: `RunEvent::Ready` / `Resumed` (app start / foreground), next to the action drain.
- Android receiver: `onUpdate`, `onDeleted`, `onAppWidgetOptionsChanged` and
  `WidgetConfigActivity` finishing call `LifecycleWake.wake(context, ids)`, which sends
  `widget-lifecycle-pending {group}` through the live plugin only (`isAlive()`); JS answers
  with a wake sync. `onUpdate` wakes on every call (the diff makes repeats free).
- iOS: app start / foreground only (no widget callbacks reach the app).

**JS.** `onWidgetLifecycle(handler, group?) -> UnlistenFn` (`guest-js/api/lifecycle.ts`):
`listen("widget-lifecycle")` (filtered by group when given) → Android
`addPluginListener("widget-lifecycle-pending")` → `sync_widget_lifecycle({group, listener:
"add"})`; the unlisten function stops both and sends `listener: "remove"`.

**Tests.** `tests/it/model_lifecycle.rs`: a pure model of `diff` (random acked / current
sets, the reference model of the rules) and an IPC model on MockRuntime (OpenWindow with
size / widget, CloseWindow, Subscribe, Unsubscribe, Wake, Restart, invalid group and
listener) predicting every `widget-lifecycle` event and the ack file after each step.
Kotlin `StoryWidgetLifecycle` (wakes only while the plugin is alive, groups of the ids,
placements with `appWidgetId`), iOS `PluginTests` (Apple placement ids), vitest (subscribe
before sync, remove on unlisten, group filter).

**Not done.** The Apple widget push handler as a trigger (the push reaches the extension,
not the app). Desktop `WindowEvent::Resized`: widget windows are not user-resizable; a
size change is a `create_widget_window` with another `size`, which is a trigger.

**Listeners per page.** `sync_widget_lifecycle` counts a listener under the calling
webview's label (`tauri::Webview` injected into the command). A page that reloads or
navigates away loses its JS listeners without unlistening, so the plugin drops that label's
counts on `on_page_load` (`PageLoadEvent::Started`) and on `RunEvent::WindowEvent
{ Destroyed }` (`Tracker::forget_webview`, through `Widget::forget_lifecycle_listeners`);
other pages keep theirs. MockRuntime fires neither hook, so `model_lifecycle` drives
`forget_lifecycle_listeners` directly (`Reload(webview)`, two webviews `main` / `aux`).

## Implementation notes P5

**Wire form.** The content state is the string ActivityKit stores in `ContentState.json` and
FCM carries in `data.content`. Plain form: the request JSON. Compact form: exactly
`{"z":"<base64 (standard, padded) of raw deflate>","n":<byte length of the request JSON>}`
— an object with the two keys `z` (string) and `n` (non-negative integer) and nothing else.
A request always has `id`, so the two never collide. Rule (one per port that writes):
request JSON over `COMPACT_THRESHOLD` = 1536 bytes → compact (miniz_oxide level 9), else
plain; over `MAX_INFLATED_BYTES` = 65536 → refused before encoding. Readers inflate with an
output limit of `n` (one extra byte in Swift / Kotlin to see an overrun) and reject when
`n` > 65536, the stream is broken, the output is not `n` bytes or not UTF-8 JSON. A rejected
state is a malformed push: dropped as one is today (Swift: empty content, Kotlin: logged,
`handle` returns true, Rust: error).

**Rust plugin (`src/models/activity.rs`).**
- `pub const COMPACT_THRESHOLD: usize = 1536; pub const MAX_INFLATED_BYTES: usize = 65536;`
- `pub fn encode_content_state(json: &str) -> crate::Result<String>` (the rule above);
  `pub fn decode_content_state(state: &str) -> crate::Result<String>` (plain → itself,
  compact → inflated, invalid compact → error).
- `ActivityContent::content_state_json(&self) -> crate::Result<String>` =
  `encode_content_state(serde_json::to_string(self))`; `content_state_bytes()` becomes the
  length of `{"json": content_state_json}` (0011 I10 on the final bytes), so `validate`
  measures after compression and refuses a request over 64 KiB.
- `src/mobile.rs` sends the encoded state next to the typed content
  (`startActivity` / `updateActivity` `{content, group, state}`, `endActivity` `state` when
  `content` is set); `ios/Sources/WidgetPlugin.swift` stores `state` as `ContentState.json`
  (falls back to the re-encoded content when an older Rust side sends none) and inflates a
  compact state before emitting `activity-content`. This is the one rule for the plugin:
  Swift never compresses, so the bytes `validate` measured are the bytes ActivityKit gets.
  Android's local path is unchanged (no size limit, the typed content is posted).
- Desktop has no transport that carries a content state: `notify` / `island` receive the
  typed `ActivityContent` from the command and stay unchanged.
- `trace.rs`: `TraceEvent::Activity { id, event, bytes, compact, json }` built by
  `TraceEvent::activity(event, state)` — `bytes` is the content-state size, `json` the
  inflated request; mobile records it on start / update / end.

**Push crate.** Same rule, own copy (the crate cannot depend on the plugin):
`prepared_content` → `(id, wire)` where `wire = encode(content + timestamp)`; `TooLarge`
when the request is over 65536 bytes or `wire` over 4096; the APNs body check stays (the
final bytes of the `aps` payload). APNs `content-state.json` and FCM `data.content` carry
`wire`. New deps: `miniz_oxide`, `base64`.

**Readers.** Swift `TauriActivityContent.init(json:)` runs `TauriActivityContent.plain(_:)`
first (`Compression`, `COMPRESSION_ZLIB` = raw deflate). Kotlin
`ActivityNotifications.decodeState(String): JSONObject?` (`Inflater(nowrap = true)`,
`android.util.Base64`), used by `TauriWidgetsPush.handle`.

**Backward compatibility.** Every reader accepts the plain form, so pushes from an older
push crate and states written by an older plugin keep working; a request ≤ 1536 bytes goes
out byte-identical to before (`apns-start.json` / `fcm-start.json` unchanged). An older
extension or app cannot read a compact state: update the app before the server sends
requests over 1536 bytes. Requests that were refused only for escaping (0011 A1, e.g.
`escaped-near-limit.json`) are now accepted in compact form.

**Tests.** Fixtures `tests/activity-push/compressed-content.json` (a request over the
threshold), `compressed-apns-start.json` / `compressed-fcm-start.json` (what the push crate
sends for it with `message.json`, exact; rewritten with `UPDATE_SNAPSHOTS=1`),
`compressed-n-mismatch.json` and `compressed-over-cap.json` (`{"json": state}` every reader
rejects; deflated by zlib, so the readers also prove they inflate another encoder's output).
Read by Rust `corpus_activity_push`, push `corpus_fixtures`, Swift `CorpusActivityPush`,
Kotlin `CorpusActivityPush`. `model_activity`: generated requests (compressible and not,
small and large) → state → decode round-trips; plain iff ≤ threshold; `validate` accepts
iff the reference model's final escaped bytes ≤ 4096 and the request ≤ 64 KiB. Push
`model_sender`: sizes `Small`, `Quoted`, `OverThresholdUnder4K`, `Noise(len)`
(incompressible, around the limit), `OverCap`; the model encodes with the same rule and
predicts the exact bodies or `TooLarge`.

## Implementation notes P3

Section 3. The host process is the only writer of the image store; widgets only read it.

**State owner.** `images::ImageStore { dir, cap }` (`src/images.rs`) owns every file in
one store directory: key check, source decode / fetch, write, eviction, clear. It holds no
memory state, so a restart loses nothing. One writer at a time: each `Widget` serializes
its image calls behind one `Mutex<()>` (`images_lock`), the same process on every
platform. Readers (WidgetKit, Glance, the desktop page, the Board card builder) open
`<dir>/<key>` and never see a half file: every write is temp file + rename (0011 I4).

**Directory per platform** (`ImageStore::dir`, one function each; `widget-images/` is the
folder name everywhere):

| Platform | Directory | Who computes it |
| --- | --- | --- |
| macOS (host + extension) | next to the shared data file: the App Group `widget_data.json`, else the extension container file (`widgetContainer`) — the 0011 I1 lock rule | Rust `macos_transport::images_dir(paths, group)`, Swift `TauriImageStore.directory(appGroup:)` |
| iOS | App Group container | iOS plugin `imageStoreDir` (`containerURL`), Swift `TauriImageStore.directory` |
| Android | `filesDir/widget-images` | Kotlin `ImageStore.dir`, handed to Rust by the plugin's `imageStoreDir` |
| Windows, Linux | `<app data>/widget-images` | Rust `desktop.rs` |

Keys are therefore per App Group on Apple and per app elsewhere; `group` picks the App
Group and is validated like every command's group. MSIX: the folder is in the same
AppData tree as `widget_data.json`, so 0011 I11 applies unchanged (only the host process
reads it on Windows: the Board gets images inlined, below).

**Keys.** `[A-Za-z0-9_-][A-Za-z0-9._-]{0,63}`: the ADR's set, but not starting with `.`
(`.`, `..` and dot files are the store's own temp / index names). File name = the key
lowercased, in every port, so `Logo` and `logo` are one image on case-sensitive and
case-insensitive file systems alike (Android drawable names fold case too). An invalid key
fails the whole call (nothing written / removed); readers treat it as "not in the store".

**Limits.** `MAX_TOTAL_BYTES` = 8 MiB per store directory (the cap), `DEFAULT_MAX_BYTES` =
3 MiB per image (as `image_prefetch` and Android's url cache), `maxBytes` per item, clamped
to the cap. Sizes are file bytes. Accepted formats by magic bytes: PNG, JPEG, GIF, WebP
(what ImageIO, BitmapFactory and the webviews all decode); anything else is
`not-an-image`. Pixel size is not limited: every reader downsamples to the drawn size.

**Eviction.** `.index.json` in the directory lists keys oldest → newest write (the
writer's own file, atomic replace; readers ignore dot files). After each write, while the
total is over the cap, the oldest other key is deleted. A file missing from the index
(crash between rename and index write) counts as oldest, by name; an index entry without a
file is dropped. Stale `.tmp-*` files are deleted at the start of each call. Order comes
from the index, not mtimes, so it does not depend on the file system's clock resolution.

**Sources.** Exactly one of `url` | `data` | `svg`, else `invalid-source`:
- `data`: base64 or a `data:` URI;
- `svg`: rasterized to PNG at 3× its intrinsic size (`rasterize::svg_to_png`), needs the
  `rasterize` feature, else `unsupported`;
- `url`: http(s) GET, body ≤ `maxBytes`: Rust `images::http_fetch` (ureq, feature
  `image-prefetch`, desktop and iOS); Android has no ureq, so the plugin's `fetchImage`
  downloads (Kotlin `ImageStore.download`, the url cache's loop) and returns base64. No
  network feature → `unsupported`.

**API.**
- `preload_images(group?, images: [{key, url|data|svg, maxBytes?}], skipReload?) -> [{key, bytes} |
  {key, error}]`, in order; `error` ∈ `invalid-source`, `not-an-image`, `too-large`,
  `fetch-failed`, `unsupported`, `io`. A later item of the same call may evict an earlier
  one when the batch is over the cap. When an item was stored the widgets reload
  (`Widget::images_changed`: Windows rebuilds the group's Board cards, then
  `reload_all_timelines` unless `skipReload`, like `setWidgetData`); the desktop renderer
  counts `widget-reload`s into a `v=` query of store URLs so the page's image cache cannot
  keep a replaced picture. (Revised after P3: first shipped without a reload.)
- `clear_images(group?, keys?, skipReload?) -> number` (files removed; no `keys` = all);
  reloads the same way when a file went.
- JS `preloadImages(images, group?, { skipReload? })`, `clearImages(keys?, group?, { skipReload? })`
  (`guest-js/api/images.ts`).

**Read order** (bundled → store → data → url), one function per port:
Swift `DynamicElementView.imageSource(…)` (asset catalog, then `TauriImageStore.data`),
Kotlin `imageSource(context, el)` in `GlanceDraw.kt` (drawable, then `ImageStore.file`,
then the plugin's `localPath` url cache, `data`, `url`), desktop `imageSources(d, group)`
in `widget-src/render/image-source.ts` — the candidate chain tried by `<img onerror>`, the
store as `widgetview://localhost/images/<key>?group=` (Windows
`https://widgetview.localhost/…`), served by the plugin's existing `widgetview` protocol
(`Widget::image_response`), not `convertFileSrc`: that needs the app to enable the asset
protocol and scope the App Group folder; the page's own protocol needs neither, nor a CSP
entry. Widgets Board: `images::inline_store_images(config, store)` puts a store image into
`data` (data URI) before `board_card`, because the provider reads only the card. Activities
render through the same functions (key in the layout, bytes in the store).

**Decode size (bug).** Kotlin decoded inline / file images with `inSampleSize` for 1024 px
whatever the element's `size`, so a 24 dp icon from a 4000 px photo kept a 2000 px bitmap
(16 MB of RemoteViews budget). Now the target is the element's `size` in px (cap 1024);
the base64 cache key includes it. Swift already decodes at `size × 3` (cap 1024): a story
pins it.

**Tests.** `tests/it/model_images.rs` (`ImageStore` with a small cap and a fake fetcher:
`Preload(items)`, `Clear(keys?)`, `Restart`, `Crash` (a temp file left behind), invalid
keys / sources; after each step files on disk = model, total ≤ cap, no temp file, index =
model order), `story_images` (over IPC: preload data / url (loopback server) / svg, read
through `image_response`, clear, Board inlining). Corpus
`tests/fixtures/images/asset-order.json` read by Rust (Board inline), vitest, Swift and
Kotlin. Kotlin `StoryImageAsset` gains the decode-size step; Swift `StoryDecoding` the
3×-size step.

## Implementation notes P4

Sections 4 and 5. Secrets have one owner per process, are written by the app only and read
only by the code that sends a `source` request.

**Names, values, errors.** Names `[A-Za-z0-9_]{1,64}`, values 1..=4096 UTF-8 bytes.
Command errors start with a stable kind and never echo a value (nor the name of a rejected
name): `invalid-secret-name`, `invalid-secret-value`, `unsupported` (no secret storage, e.g.
an ad-hoc macOS build). `secrets::validate_name` / `validate_value` are shared by desktop
and mobile (checked in Rust before any native call).

**Fill rule, one function per port** (`secrets::fill_source_request` Rust,
`TauriSecrets.request` Swift, `Secrets.request` Kotlin):
1. The config's raw `source.url` or `source.body` contains `{{secret.` → no request (the
   validator already refuses such a config; a stored one never fetches).
2. Otherwise build the request as today (`source_request`: url allowed-host check, method,
   `refreshMinutes`), except header values: each raw header template is split at its
   literal `{{secret.NAME}}` tokens; the pieces between them are interpolated as before and
   the tokens are replaced by the stored values. So an interpolated value (`{{instance}}`,
   `{{locale}}`, `{{env.…}}`) that happens to contain `{{secret.x}}` stays text — only the
   config author's own header template can name a secret — and a secret value is never
   interpolated.
3. A token whose secret is not stored → `secret-missing`: no request, the cache is kept.
4. A request carrying a secret follows no redirects (ureq `redirects(0)` — on desktop for every source, see below —, URLSession task
   delegate, `instanceFollowRedirects = false`): a 3xx is a failed fetch, so a header is
   never replayed to another host. The host check is the existing one (https, or http to
   exactly `localhost` / `127.0.0.1`).
Corpus `tests/fixtures/validate/secret-*.json` `{config, ctx?, secrets, validate, fetch}`:
`validate` is the validator's error kind (`secret-outside-headers`) or null; `fetch` is the
filled `{url, headers}`, `null` (no request) or `"secret-missing"`. Read by Rust
(`corpus_normalize`), the CLI validator (`tests/cli/validate.test.mjs`), Swift
(`CorpusSecrets`) and Kotlin (`CorpusSecrets`).

**Validation.** `normalize::secret_ref_outside_headers(&Value) -> Option<String>` (the JSON
path) walks the whole config except the string values of `source.headers`.
`set_widget_config` (desktop and mobile, Rust API and IPC) fails with
`secret-outside-headers: <path>`; the CLI `validate` reports the same kind. Runtime
`setWidgetData` is not checked: data is never interpolated again and never reaches a
request.

**Storage.**

| Where | Backend | Owner |
| --- | --- | --- |
| macOS host | Keychain via the bridge (`macos_widget_secret_{set,get,delete}` in `macos/WidgetReload.swift`) | `secrets::SecretStore::Keychain` |
| macOS / iOS extension | Keychain, read only | `TauriSecrets.read` (`SecretStore.swift`) |
| iOS app | Keychain, `setWidgetSecret` / `deleteWidgetSecret` of the plugin | `WidgetPlugin.swift` |
| Android | Keystore AES-256-GCM key `tauri-widgets-secrets`; prefs `__tauri_widget_secrets__`, key `<group>/<name>`, value `base64(iv):base64(ciphertext)`, AAD = the key | `Secrets.kt` |
| Windows | DPAPI (`CryptProtectData`, current user) blob of `{"<group>": {"<name>": value}}` in `<app data>/widget-secrets.bin` | `secrets::SecretStore::File` + DPAPI codec |
| Linux | the same JSON, mode 0600 (temp file created 0600, then rename), `<app data>/widget-secrets.json`; not encrypted at rest (owner decision) | `secrets::SecretStore::File` |

Keychain query (all three Swift copies — the iOS plugin and the macOS bridge cannot link
the extension package — build the same dictionary): generic password, service
`tauri-widgets.<group>`, account `<name>`, `kSecAttrAccessGroup` = **the App Group id**,
`kSecAttrAccessibleAfterFirstUnlock`, and `kSecUseDataProtectionKeychain` on macOS (access
groups apply to the data-protection keychain only). Change from the decision above: Apple
lists the `com.apple.security.application-groups` entries among an app's keychain access
groups ("You can use app group names as keychain access group names, without adding them to
the Keychain access groups entitlement"), and app and extension already carry the App
Group, so no `keychain-access-groups` entitlement and no Team ID string to compute;
`entitlements.ts` is unchanged. An unsigned / ad-hoc build gets `errSecMissingEntitlement`
→ `unsupported` naming the missing Team ID–signed App Group (owner decision); `doctor`
warns when no Team ID identity is found. Tests: `StorePaths.secrets_file` stands in for
the Keychain on the macOS host (like `defaults_file` for the `UserDefaults` suite), a JSON
0600 file.

**Secret hygiene.** Values live only in the backends above and on the stack of the fetch
that sends them. Not in the widget store, receipts, trace, diagnostics, events, logs or
error texts; `SecretStore` has no `Debug` that prints values; there is no getter command.

**Desktop fetch (`src/desktop/fetch.rs`).** `SourceFetcher` (in `Widget`) owns per
placement `(group, widgetId, instance)`: the labels showing it (windows; `"board"` for a
Widgets Board card), the request key (the unfilled request: a changed `source` is due at
once), the last attempt (ms) and a generation. Triggers: a built-in window opens
(`create_widget_window`), `set_widget_config` of a shown widget, a Widgets Board card
rebuild (replaces `board_fetch_source` / `board_fetches`), the slot's own wake-up (one
sleeper per attempt on the test-host clock, exits when the generation moved or no label is
left), and the refresh action. Due = never attempted, request changed, or
`now ≥ attempt + refreshMinutes`. A fetch (thread) writes `fetched:{scoped}` with
`set_items` (a delta write under the store lock) and emits `widget-data-push {group,
widgetId, instance, fetched}`; a failure emits `{…, sourceError}`
(`secret-missing` | `fetch-failed`) and keeps the cache. Clock: `TestHost::now_ms`
(default real time). Context of the request: `locale` (`LC_ALL` / `LC_MESSAGES` / `LANG`,
Windows user locale), `instance`, `env = {platform: "desktop", locale, family}` (family =
the window size). `widget-src` loses `scheduleSource` / `fetch`: it reads `fetched:` from
the store on load, takes `fetched` / `sourceError` from the push, and lists a source error in
its receipt (`skipped: [{type: "source", reason}]`) — the receipt that "says
`secret-missing`" on every port (Swift `writeReceipt`, Kotlin not: its receipts are written
by the Glance session, which does not see the worker; the error is in the fetched prefs
entry instead).

**Env in `source.url`.** No resolver change: `env` is already a root. The fetchers now
pass `env`: desktop above; Swift `{platform, family, locale}`; Kotlin `{platform, locale}`
(the worker has no size). Amended: `{{env.colorScheme}}` is dropped from the list above.
It is not an `env` key of the contract (ADR 0007 B, `resolve::ENV_KEYS`), and no fetcher
knows the surface's scheme (an iOS timeline, the Android worker and the desktop host fetch
once per placement for both schemes); a placeholder for it prints nothing like any unknown
key.

**Refresh (`refresh: "source"` on `button` / `link`).** Model field
`refresh: Option<RefreshTarget>` (one variant, `"source"`), generated into every decoder.
One rule per port: if `now − lastAttempt < 60 s` → no-op; else mark the placement's cache
stale (fetched timestamp 0, response kept) and fetch / redraw.
- Desktop: `refresh_widget_source(widgetId, instance?, group?)` →
  `"started" | "throttled" | "no-source" | "secret-missing"`; `widget-src` calls it on a
  tap (after `set`, before `action`). Mobile: `unsupported` (their taps run natively).
- Apple: the existing in-extension `WidgetStateIntent` gains a `refresh` parameter (one
  intent per tap keeps `set` → refresh → `action` in order; a refresh-only tap sends an
  empty patch, which writes no state): `TauriFetchedCache.markStale` (keeps `attempt`,
  stamped when a fetch starts), then `reloadAllTimelines`. The fetch's error
  (`secret-missing` | `fetch-failed`) lives in the cache entry and the receipt lists it.
- Android: `WidgetActionCallback` `REFRESH_KEY` → `WidgetSource.refresh` = mark stale +
  `enqueueUniqueWork(REPLACE)`. Not expedited: expedited work below API 31 needs a
  foreground notification (`getForegroundInfo`); plain one-time work with a network
  constraint runs as soon as the network allows.

**Secret changes.** `setWidgetSecret` / `deleteWidgetSecret` of NAME: every placement whose
`source.headers` names NAME (`secrets::names_secret`, Swift `WidgetPlugin.namesSecret`,
Kotlin `WidgetSource.namesSecret`) fetches again at once, not throttled (an app action, not
a tap); after a delete that reports `secret-missing` and keeps the cache. Desktop: shown
placements (`source_secret_changed`); iOS: their cached responses get time 0, then
`reloadAllTimelines`; Android: `WidgetSource.secretChanged` (stale + REPLACE work).

**Security fixes (after the 0.8 audit).**
- **Secret host allow-list.** Revised: a JavaScript config could point a secret header at any
  https host. `plugins.widgets.secretHosts` (tauri.conf only; exact host or `*.domain`, any
  subdomain but not the domain itself; case and port ignored) lists where secrets may go;
  empty (default) = never. Fill rule step 3 (all ports): at the first `{{secret.…}}` token the
  url's host (`secrets::source_host`, Swift `TauriSecrets.sourceHost`, Kotlin
  `Secrets.sourceHost`: authority after `://` up to `/ ? # \`, port dropped, lowercased; none
  with `@` or a character outside `[A-Za-z0-9.-]`) must be listed, else
  `secret-host-not-allowed`: no request, no secret read, cache kept (desktop push
  `sourceError` and `refreshWidgetSource` answer, Swift / Kotlin cache error). Where the list
  lives for the fetcher: desktop `Widget.cfg`; macOS host → Keychain item `.secretHosts` of the
  App Group (`SecretStore::publish_hosts` at init, removed when empty), read by the extension
  (`TauriSecrets.hosts`); iOS plugin `load` (`parseConfig`) → the same Keychain item; Android
  plugin load → `.secretHosts` in the secrets prefs (`Secrets.setHosts`). `.secretHosts` is no
  valid secret name, so `setWidgetSecret` cannot overwrite it. Fixtures
  `tests/fixtures/validate/secret-host-*.json` gained `secretHosts`.
- **Control characters.** Secret values refuse every character below 0x20 and 0x7F
  (`invalid-secret-value`); a filled header name or value with one is no request (fill rule
  step 5; fixtures `secret-control-*.json`).
- **Desktop redirects.** The desktop host follows no redirect for any source (was 5 without a
  secret): a hop was never checked against the url rule.
- **Keychain accessibility.** `kSecAttrAccessibleAfterFirstUnlockThisDeviceOnly` (extension,
  iOS plugin, macOS bridge), set on update as well: an item stored by 0.8.0 moves to it at its
  next `setWidgetSecret`; until then it keeps `AfterFirstUnlock`.

**Not done.** One fetched cache per placement even when `env.family` makes two windows of one
placement differ.
