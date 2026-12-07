# 0014 — Wear OS: the phone store mirrored over the Wearable Data Layer

Status: Proposed (structure in `target/research/wear-design.md`; research in
`target/research/wear-os.md`, cited below as R§n)

Marks: **[V]** verified from the source the research cites; **[A]** assumption, to be proven
by the test named next to it.

## Context

[0013](0013-apple-watch-mirror.md) mirrors the iPhone store to an Apple Watch app and sends
watch taps back, exactly once, over a latest-wins channel (application context) plus a fast
optional one (messages). Wear OS needs the same product: the phone's widgets on the watch, taps
back to `onWidgetAction`.

What differs from Apple:

- **No shared renderer.** SwiftUI ran unchanged on watchOS. Glance emits RemoteViews and cannot
  target Wear surfaces; `glance-wear-tiles` is deprecated, and Glance Wear widgets are Remote
  Compose, alpha, `compileSdk 37` [V R§1.3, R§1.5]. Tiles (ProtoLayout) and complications are
  stable [V R§1.1, R§1.2].
- **Transport.** The Wearable Data Layer: `DataClient` items are persistent, per-node, latest-wins
  per URI, writable offline and synced on reconnect, under 100 KB, `setUrgent()` sends at once;
  `MessageClient.sendRequest` is request/response, best effort [V R§2,
  developer.android.com/training/wearables/data/messages]. Only the same package with the same
  signature can read the data [V R§2]. `WearableListenerService` wakes a process that is not
  running, on both sides [V R§2, developer.android.com/training/wearables/data/events].
- **Packaging.** A separate watch APK with the same package name and signing,
  `uses-feature android.hardware.type.watch`, a `standalone` flag, and a version code unique
  across form factors [V R§6, developer.android.com/training/wearables/packaging]. `tauri android
  build` builds only `:app` [A R§6].
- **Code layout.** The Android code that is free of Glance (`Resolve.kt`, `WidgetStoreKeys.kt`,
  `El`, `WireFields`, `WireLimits`) can run on the watch as is [V: read in the code]. The plugin
  AAR cannot: it pulls in `:tauri-android` and the WebView [A R§6].

## Decision

### Wire: ADR 0013 v1, byte for byte

The JSON of 0013 crosses unchanged, as UTF-8 bytes:

- the phone context `{v, groups:{g:{epoch, nonce, map}}, ack, taken?, resent?}`;
- the watch context `{v, outbox:{g:{id, peer?, seqStart, envelopes}}}`;
- the store keys `__watch_epoch__`, `__watch_applied__`, `__watch_inflight__`,
  `__mirror_nonce__`, `__mirror_epoch__`, `__watch_outbox__`, `__watch_local__`;
- the mirrored prefixes, the 64-envelope / 32 KiB outbox bound, the `resent` stamp;
- the rules: exactly once per outbox id, at most once across a store reset, `taken`, and the
  local tap overlay.

`tests/fixtures/watch/{mirror,outbox,reset}.json` pin the Kotlin port without edits. Since the
Android plugin and the watch module compile the same source folder, one Kotlin file
(`WearWire`) holds both directions. The fixture runner checks its prefix list against the
fixture, as Swift does.

| ADR 0013 (WatchConnectivity) | Wear OS (Data Layer) |
| --- | --- |
| iPhone `updateApplicationContext(context)` | phone `put("/tauri-widgets/v1/mirror", context)`, urgent. One item for all groups; GMS syncs it to every node [V R§2] |
| watch `updateApplicationContext(outbox)` | watch `put("/tauri-widgets/v1/outbox", outbox)`. The item URI carries the watch node, so two watches never overwrite each other [V R§2.1] |
| watch `sendMessage` + reply | watch `sendRequest(phone, "/tauri-widgets/v1/outbox", outbox)`. The phone answers with its context after the write; the watch applies the answer like an item [V R§2] |
| iPhone `sendMessage` while reachable | not used: an urgent item is the fast path [A, measured by e2e S1] |
| `receivedApplicationContext` at activation | `DataClient.getDataItems(path)` at process start, on both sides |
| `wcd` drops an equal context → `resent` | an identical `putDataItem` likely fires no event [A R§2] → `resent` kept |
| background task on the watch | `WearableListenerService` on both sides [V R§2] |

### The phone is the authority

As in 0013. A watch `set` is drawn at once from the watch replica and forwarded as a raw
`$tap`. The phone puts it in `pending_actions`, and JS applies it through `apply_widget_tap`.
The phone's value wins once it wrote the key or its app took the tap.

### Owners of state

| State | Owner |
| --- | --- |
| Phone store: group `SharedPreferences` (config, data, state, instances, `pending_actions`, `__watch_epoch__`, `__watch_applied__`, `__watch_inflight__`) | Unchanged: every writer goes through `WidgetStoreKeys.STORE_LOCK`. New: `WidgetStoreKeys.updateLocked` for map-shaped read-modify-writes |
| Last mirror digest, last send error, link status | `PhoneMirror` (core), only on its executor |
| Data Layer session on the phone (`DataClient`, `MessageClient`, `CapabilityClient`) | `GmsWearLink`, created by `PhoneRuntime` (`:tauri-widgets-wear-phone`), one per process |
| Watch store: the watch app's group prefs (mirrored keys, `__mirror_*`, `__watch_outbox__`, `__watch_local__`) | The watch's `STORE_LOCK`, through `updateLocked` + `WearWire` |
| Watch last send error, outbox flush | `WatchMirror` (core), only on its executor |
| Data Layer session on the watch | `GmsWearLink`, created by `WatchRuntime` (`:tauri-widgets-wear`) |
| Authoritative widget state | **The phone store** |

No new locks. `WearableListenerService`s, the tile service, the complication service and the
activity hold no state: they call the owners.

### Modules

- `android/core/src/main/java`: the Android Kotlin with no Glance, no Tauri and no Google Play
  services. Moved with `git mv`: `Resolve`, `WidgetStoreKeys`, `WidgetSanitizer`, `El` (with
  `widgetString`), the generated `WireFields` / `WireLimits` / `Surfaces`, and the pure parts of
  `GlanceParse` (colour spec, date / timer formats) and of `TauriGlanceWidget` (`layoutFor`,
  `currentLocaleTag`). New: `wear/` (`WearWire`, `WearLink`, `PhoneMirror`, `WatchMirror`,
  `WearTap`, `WearHooks`). No build file. The plugin (`java.srcDir`) and `:tauri-widgets-wear`
  each compile it into their own APK, so nothing is duplicated in either APK.
- `android/wear-gms/src/main/java`: `GmsWearLink`, the one Google Play services
  implementation of `WearLink`, compiled into both opt-in modules.
- `android/wear-phone` (`:tauri-widgets-wear-phone`): an `androidx.startup` initializer
  (registers the prefs listener, starts `PhoneMirror`, sets the status hook),
  `TauriWearPhoneService`, the capability `tauri_widgets_phone`. It compiles against the plugin
  `compileOnly`.
- `android/wear` (`:tauri-widgets-wear`): `ProtoLayoutRender`, `TauriTileService`,
  `TauriComplicationService` + tap receiver, `TauriWatchActivity`, `TauriWearWatchService`,
  `WatchRuntime`, `WearSurfaces`; the capability `tauri_widgets_wear`.
- The app: `src-tauri/gen/android/wear`, an application module that holds only Gradle, the
  manifest and resources, written by `init-android --wear`.

### Surfaces

- **Tile** (Tiles 1.6 / ProtoLayout 1.4 [V R§1.1]): draws the `small` layout through
  `ProtoLayoutRender`, a mapper over the same `El` tree. Env:
  `{platform: "wearos", family: "small"}`. Taps are `LoadAction`s whose clickable id is the
  encoded tap; `onTileRequest` applies them to the replica and draws the result [V R§1.1].
- **Complication** (`SuspendingComplicationDataSourceService` [V R§1.2]): built from a new typed
  `complication` config slot, resolved by `Resolve.resolveFields` like a control (ADR 0010),
  with env `{platform: "wearos", family: "complication"}`. Types: `SHORT_TEXT`, `LONG_TEXT`,
  `RANGED_VALUE`. Push only (`UPDATE_PERIOD_SECONDS=0`).
- **Watch app screen**: `TauriWatchActivity` lists the mirrored widgets. Each one is drawn by
  the same mapper inside `TileRenderer` (`tiles-renderer`) [A: works in an Activity, step 9].
  There is no second renderer.
- **Left out**: Glance Wear widgets (alpha; extension point in the design), a watch-side
  Ongoing Activity, the watch fetching `source`, icons / charts / canvases drawn as bitmaps.
  Live Updates may bridge from the phone with no code [V R§1.4]; that is a docs line.

### Contract

- `PLATFORMS` += `"wearos"`.
- `ENV_FAMILIES` += `"complication"`.
- `WidgetConfig.complication?: ComplicationConfig` with `{text, title?, value?, min?, max?,
  tap?}`, in `SURFACE_SPECS`, so TypeScript and the Kotlin field constants are generated.
- Tiles reuse `family: "small"`; complications do not use `accessoryKind` (it stays Apple's).
- Fixtures: `tests/fixtures/resolve/env-wearos.json` (all four ports, generic), and
  `tests/fixtures/complication/*.json` (Rust `resolve_fields` and Kotlin).
- `getWatchStatus` reports the Wear watch on Android, with the same struct.

### CLI

`init-android --wear` (a new command, modelled on `init-ios --watch`):

- includes the three modules in `settings.gradle(.kts)`, with folders taken from
  `project(":tauri-plugin-widgets").projectDir`;
- adds `implementation(project(":tauri-widgets-wear-phone"))` to the app;
- writes `gen/android/wear` once (`--force` overwrites).

Idempotent by marker. It writes nothing to `tauri.conf.json`: on Android the module is the
switch.

### Testing

- JVM (Robolectric): `WearWire` on the three shared fixtures.
- Stories over `FakeWearNetwork`, which delivers when the test drains it, with no sleeps:
  mirror, tap, ack/taken, reset, two watches, app killed, offline.
- A Kotest model of the outbox.
- ProtoLayout layout-dump goldens; tiles-renderer pixel goldens [A].
- Emulators: `scripts/sh/wear-e2e.sh`, the real Data Layer and no fakes, as
  `watch-e2e.sh` does.

## Alternatives rejected

- **Glance Wear widgets now.** Alpha, with API changes nearly every release; `compileSdk` /
  `targetSdk 37`; host taps without extras [V R§1.3]. Waits for beta, as a second mapper over
  the same `El` tree.
- **`glance-wear-tiles`.** Deprecated [V R§1.5].
- **Messages only.** Best effort, no persistence, no retry [V R§2]: a tap made while the link
  is down would be lost.
- **`ChannelClient`.** A stream with nothing persisted; adds nothing over items.
- **One APK for phone and watch.** Unsupported [V R§6].
- **Core as a Gradle module that every app includes.** Every existing app would have to edit
  `settings.gradle` on upgrade. Compiling the same source folder needs no change, as the
  `TauriWidgetsWatch` framework already does on Apple.
- **`play-services-wearable` in the plugin.** Every Android app would pay for a watch it does
  not have. Opt-in modules carry it.
- **A Compose-for-Wear list screen.** It would be a third renderer to keep in parity. The tile
  mapper draws the screen.
- **Complication values guessed from the `accessory` layout.** Fragile heuristics [A R§7]. A
  typed slot, resolved like a control, is explicit.
- **The phone applying the watch `set` natively** (as an Android widget tap does). It would
  break the shared `outbox.json` (`pending_actions` holds the raw `$tap`) and give two
  authority paths. It stays `$tap` → `apply_widget_tap`, as on iOS.
- **Horologist data-layer helpers.** An extra dependency for pairing / install UX that v1 does
  not use [V R§2].
- **A `plugins.widgets.watch` check on Android.** The plugin config is readable only after the
  plugin loads, and the listener must run while the app is closed. The module being present is
  the only switch.

## Consequences

- The Android sources split into `core/` and the plugin. Codegen output paths move, and
  `check:codegen` follows them.
- A second build product: `./gradlew :wear:assembleRelease`, signed like `:app`. Its version
  code is the phone's plus 1 000 000 000 [A: unique across form factors].
- With the phone app closed, a watch tap still lands in `pending_actions` (the listener service
  runs without Rust or a WebView). The watch keeps drawing it until the app applies it at the
  next start.
- Mirrors only the default group in v1 (`WidgetStoreKeys.resolveGroup`). Group ids must be
  `group.*` (the same trust check as iOS); others are dropped and logged.
- Data may pass through Google servers, end-to-end encrypted [V R§2]. Secrets and images are
  never mirrored, as on Apple.
- A Wear watch paired with an iPhone has no Data Layer [V R§2]. The watch app says so.
- Degraded on the watch: `chart`, `canvas`, path shapes, `systemName` icons, URL / asset images
  (the mapping table in the design); `list` shows only its first rows (tiles do not scroll
  [V R§1.1]); `link` opens the watch app.
- The watch does not fetch `source` in v1: such widgets draw their `data` defaults plus what
  `setWidgetData` mirrors.

## Not verified on device

- Data Layer delivery timing over Bluetooth or the cloud (e2e measures emulator timing only).
- Tile update throttling (~20 s [A R§1.1]) and complication push limits (≤ 1 per 5 min on
  average [V R§1.2]) on real watches; ambient and off-wrist throttling.
- OEM tile renderers; `DashedArcLine` and the M3 circular progress misrender on the API 36
  emulator [V R§1.1], so goldens are recorded on the JVM.
- Live Update bridging (OEM-dependent [V R§1.4]).
- A watch app that was force-stopped (not merely killed) getting Data Layer binds [A R§2].
- Two physical watches on one phone (covered by JVM stories; e2e only with a second AVD).
- Release signing of two modules and the Play Multi-APK upload.
