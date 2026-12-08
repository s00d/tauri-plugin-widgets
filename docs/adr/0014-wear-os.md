# 0014 — Wear OS: the phone store mirrored over the Wearable Data Layer, full scope

Status: Accepted (structure in `target/research/wear-design.md`, revision 2; research in
`target/research/wear-os.md`, cited below as R§n; emulator findings in "Found on the
emulators"). Amends 0013 (additive wire fields, the `resent` rule, Apple Watch parity).

Marks: **[V]** verified from the source the research cites; **[A]** assumption, to be proven
by the test named next to it. A failed [A] changes the design at that step; it does not cut
the feature.

## Context

[0013](0013-apple-watch-mirror.md) mirrors the iPhone store to an Apple Watch app and sends
watch taps back, exactly once, over a latest-wins channel plus a fast optional one. Wear OS
needs the same product. Both watches must carry the whole feature: every group, every
placement, `source` with secrets, images, icons, charts, canvases, live activities. The first
revision of this record cut several of these "for v1"; this revision designs all of them and
names the one surface that is not built, with its blocker.

What differs from Apple:

- **No shared renderer.** SwiftUI runs unchanged on watchOS. Glance emits RemoteViews and cannot
  target Wear surfaces; `glance-wear-tiles` is deprecated [V R§1.5]. Tiles (ProtoLayout) and
  complications are stable [V R§1.1, R§1.2].
- **Glance Wear widgets are alpha**: `1.0.0-alpha24` (2026-12-02), no beta, an announced removal
  of `WearWidgetBrush`, `compileSdk 37.1` [V R§9.6].
- **Transport.** The Wearable Data Layer: `DataClient` items (persistent, per node, latest-wins
  per URI, writable offline, under 100 KB, `setUrgent()`), Assets for larger payloads (cached,
  deduplicated) [V R§2, R§9.3], `MessageClient.sendRequest` (request / response, best effort),
  `WearableListenerService` waking the app on both sides [V R§2]. Only the same package and
  signature can read the data [V R§2].
- **Network on the watch.** A Wear app can make its own requests, proxied through the phone over
  Bluetooth or on Wi-Fi / LTE, scheduled with WorkManager [V R§9.1].
- **Packaging.** A separate watch APK, same package and signing, `uses-feature
  android.hardware.type.watch`, a `standalone` flag, a version code unique across form factors
  [V R§6]. `tauri android build` builds only `:app` [A R§6].
- **Code layout.** The Glance-free Android code, including the bitmap drawing code of charts,
  canvases, shapes and Material Symbols glyphs, can run on the watch once its Glance colour
  providers go behind an `Ink` seam (the phone keeps its resource colours, the watch uses the
  fixed palette); the Compose `PathParser` stays (`androidx.core`'s is library-restricted), so
  the watch module adds `compose-ui-graphics` [V: read in the code, lint; design §0.3].

What the Apple Watch mirror lacks today (design §12.1, read in the code): it applies one App
Group; the iPhone mirrors other groups only after an in-process write; no per-placement
instances; no store / url images; no secrets, so a secret-headed `source` fails on the watch;
the iPhone's fetched responses do not travel; the app screen does not tick; the corner label.

## Decision

### Wire: ADR 0013 v1 plus additive fields

- Every field 0013 defines crosses byte for byte; `tests/fixtures/watch/{mirror,outbox,reset}.json`
  pin the Kotlin port unchanged.
- Additive per-group fields, ignored by a 0013 watch, so `v` stays 1: `blobs` (content
  addresses of images and of the phone's fetched responses), `fetchedTs`, `secretsRev`; and a
  top-level `activities`. The digest covers them. `tests/fixtures/watch/extras.json` pins them
  for all four ports (Kotlin phone / watch, Swift iPhone / watch).
- Payloads never ride in the context. Wear: one DataItem per blob with an Asset, pushed by the
  phone. Apple: the watch pulls blobs with `sendMessage` + reply in 32 KiB chunks (the channel
  0013 proved on the simulators; `transferFile` does not run in the Simulator).
- Secrets move only by request (`sendRequest` on Wear, a message on Apple), never in a persisted
  item or context.
- One Kotlin file (`WearWire`) holds both directions; the plugin and the watch module compile
  the same source folder.

| ADR 0013 (WatchConnectivity) | Wear OS (Data Layer) |
| --- | --- |
| iPhone `updateApplicationContext(context)` | phone `put("/tauri-widgets/v1/mirror")`, urgent: the context inline up to 90 KiB, as an Asset above; `payloadTooLarge` above 1 MiB |
| watch `updateApplicationContext(outbox)` | watch `put("/tauri-widgets/v1/outbox")`; the URI carries the node, so watches never overwrite each other [V R§2.1] |
| watch `sendMessage` + reply | watch `sendRequest(phone, "/tauri-widgets/v1/outbox")`, reply = the context after the write |
| iPhone `sendMessage` while reachable | not used: the urgent item is the fast path; e2e S1 measures it and adds a `sendMessage` if it is above 2 s |
| `receivedApplicationContext` at activation | `getDataItems(path)` at process start, both sides |
| `wcd` drops an equal context → `resent` | identical puts likely fire no event [A R§2] → `resent` kept; e2e S4 decides |
| (new) blob pull messages | `/tauri-widgets/v1/blob/<sha>` items with Assets |
| (new) secrets message | `/tauri-widgets/v1/secrets` request |

### The phone is the authority

As in 0013. A watch `set` is drawn at once from the replica and forwarded as a raw `$tap`
(`pending_actions` → `apply_widget_tap`). A watch activity action is the existing
`activity.<id>` envelope.

Both watches send their outbox again when a phone context carries `resent` (amends 0013, where
the watch ignored it). Found in `watch-e2e.sh` (step 7, run 3): the watch sent two outbox
contexts 41 ms apart, the phone's `wcd` received both and handed the app only the older one;
the phone saw an older outbox than the watch's last and forced a resend, which the watch
ignored. The Kotlin `WearWire` follows the same rule (`CorpusWearWire`).
The watch's own resend is stamped `resent` too: `wcd` sends no context equal to the last one
it sent (watch-e2e step 7, a later run: after a store reset the watch's equal resends left no
`sent identifier` in the watch `wcd` log and the phone waited), and an equal Data Layer put
fires no event (`StoryWearMirror.forcedResendPutsADifferentOutbox`,
`StoryWatchMirror.testForcedResendIsNeverEqualToTheLastOutbox`).
Each stamp is answered once (`__watch_resent__` in the watch store): the forced context stays
the phone's latest, and activation redelivers it (watch-e2e step 9, a later run: the relaunched
watch sent its outbox again on the redelivered forced context).

### Owners of state

| State | Owner |
| --- | --- |
| Phone group prefs | `WidgetStoreKeys.STORE_LOCK` (unchanged); new `updateLocked` for map read-modify-writes |
| Phone group registry (every group ever written) | `WidgetStoreKeys`, through `prefs(ctx, group)`, which every writer uses |
| Phone source cache, secrets, image store, activities | their existing owners; the mirror only reads |
| Last digest, last error, blob items, link status | `PhoneMirror` (core), on its executor |
| Phone Data Layer session | `GmsWearLink` in `PhoneRuntime` (`:tauri-widgets-wear-phone`) |
| Watch group prefs (replica, outbox, local overlay) | the watch's `STORE_LOCK`, through `updateLocked` + `WearWire` |
| Watch selections (tile / complication → placement), extras index | `WatchMirror` (core), watch meta prefs |
| Watch blob cache, watch secrets, watch source cache | `BlobStore`, `Secrets`, `SourceFetch` (core), written only from `WatchMirror` / `WearSourceWorker` |
| Watch Data Layer session | `GmsWearLink` in `WatchRuntime` (`:tauri-widgets-wear`) |
| Authoritative widget state | **The phone store** |

No new locks. Services, receivers, the tile and complication services and the activities hold
no state.

### Modules

- `android/core` (no build file; compiled by the plugin and by `:tauri-widgets-wear`): the
  Android code with no Glance, Tauri or Play services — `Resolve`, `WidgetStoreKeys`,
  `WidgetSanitizer`, `Secrets`, `El` and the generated wire files, colour / format / layout
  helpers, `SourceFetch`, the bitmap drawing code (`draw/`), the Material Symbols assets, and
  `wear/` (`WearWire`, `Extras`, `Blobs`, `BlobStore`, `SecretsWire`, `Placements`, `WearLink`,
  `PhoneMirror`, `WatchMirror`, `WearTap`, `ActivityMirror`, `WearHooks`).
- `android/wear-gms`: `GmsWearLink`, compiled into both opt-in modules.
- `:tauri-widgets-wear-phone`: startup initializer, `TauriWearPhoneService`, `PhoneBlobs`, the
  capability `tauri_widgets_phone`; `compileOnly` on the plugin.
- `:tauri-widgets-wear`: `ProtoLayoutRender`, `Raster`, tile and complication services, the
  watch app and placement picker, `WearSourceWorker`, `WatchActivities`, `WatchLinks`,
  `TauriWearWatchService`, the capability `tauri_widgets_wear`.
- The app: `src-tauri/gen/android/wear`, Gradle + manifest + resources only, written by
  `init-android --wear`.

### Every group, every placement

- The phone mirrors every registered `group.*` group; the watch applies every group of the
  context and outboxes every group.
- A placement is (group, widget, instance): `config:<id>`, each `instances:<id>` entry, each
  `config:<id>#<instance>`.
- Tile: a selection per `tileId` (stable while the tile is in the carousel [V R§9.4]); a new
  tile draws a picker (rows + "More…" to the picker activity), a drawn tile has a switch
  control; a CLI default placement skips the picker.
- Complication: a selection per `complicationInstanceId` [V R§9.5], chosen in the
  `PROVIDER_CONFIG_ACTION` activity [V R§1.2].
- Watch app: every placement, scrolling.

### Surfaces

- **Tile** (Tiles 1.6 / ProtoLayout 1.4): the `small` layout through `ProtoLayoutRender`, env
  `{platform: "wearos", family: "small"}`; taps are `LoadAction`s applied in `onTileRequest`
  [V R§1.1]; images registered through `ProtoLayoutScope`, resource id = the bytes' sha
  [V R§9.2]; at most 256 KiB of inline images per render [A, StoryTile]; layouts deeper than
  the renderer's 30 levels [V R§9.2] are flattened or the subtree drawn as a bitmap.
- **Complication**: the typed `complication` slot (`text`, `title`, `value`, `min`, `max`,
  `icon`, `tap`), resolved by `Resolve.resolveFields`, env `family: "complication"`; types
  `SHORT_TEXT`, `LONG_TEXT`, `RANGED_VALUE`, `MONOCHROMATIC_IMAGE`, `SMALL_IMAGE` [V R§1.2];
  push only.
- **Watch app screen**: every placement drawn by the same mapper through `TileRenderer`
  (step 10: it inflates in an Activity and under Robolectric, so tile and app pixel goldens are
  JVM tests); `list` shows all rows, `timer` ticks.
- **Round screens**: the tile and the app lay a widget out in the square inscribed in the
  circle (step 10: on the full square the circle cut the content off). A layout whose natural
  size (fixed frames, text, buttons, paddings) is larger than that square is drawn compact
  (buttons at their content's height instead of Wear's 48 dp) and scaled down to fit, aspect
  kept, text with it. Below a 9 sp font floor it stays at the floor: the tile draws what fits in
  the square plus an "Open ›" row to the app at that placement, and the app scrolls the row
  sideways (inset to the square at both ends). Nothing is cut by the circle (tile goldens check
  every pixel between the square and the circle).
- **Links** open on the phone with `RemoteActivityHelper` [A R§6, e2e S12].
- **Live activities**: the phone mirrors active activities; the watch posts a promoted Live
  Update on API 36.1+ or an `OngoingActivity` below [V R§1.4]; the phone's own notifications are
  tagged and excluded from bridging so they do not show twice [A, e2e S11].
- **Not built: Glance Wear widgets.** Blocker [V R§9.6]: alpha24, API removals announced,
  `compileSdk 37.1`. The extension point (a `RemoteRender` over the same `El` tree, one more
  action in the surface fan-out, `WearTap` strings in the data URI) is kept and built at the
  first beta.

### Images, icons, charts, canvases

- Drawn on the watch as inline images: `systemName` (the phone's Material Symbols fonts and SF
  map, moved to core), `chart`, `canvas`, path shapes, gradients (the phone's bitmap code,
  moved to core), `data:` images.
- Images that need bytes travel as content-addressed blobs: image-store keys, url images the
  phone downloaded, the app's bundled drawables. The phone downscales to 256 px, 64 KiB; the
  watch keeps every blob a group references, whatever the size, on both watches (Wear
  `BlobStore`, Apple `TauriWatchBlobs`): evicting one would fetch it again with every context;
  the bytes over the 4 MiB `WATCH_BLOB_BUDGET` are reported (`blobsOverBudget` in the watch
  status). The budget bounds only the unreferenced blobs kept beside them, least recently used
  first out (on the Apple Watch per App Group). A new phone epoch clears the group's blobs.
- Limits live in `src/limits.rs` and are generated for Kotlin and Swift.

### `source` on the watch

- The watch fetches a placement's `source` itself (WorkManager, never in a render), as the
  Apple Watch extension already does; standalone and LTE watches work [V R§9.1].
- The phone's own last response travels as a blob; the watch draws the freshest of the two and
  fetches only when that one is due.
- Secrets: only the names mirrored configs reference in `source.headers` for a host the app's
  `secretHosts` lists, plus that list, pulled on a new `secretsRev`, stored in the watch's
  Keystore (Wear) or Keychain (Apple). A new epoch or revision replaces them.
  Opt-in: secrets travel only with `plugins.widgets.watchSecrets: true`; by default (false) they
  stay on the phone and the watch draws the phone's mirrored responses for secret-headed sources
  (least exposure: a token is copied to a second device only when the app asks).

### Contract

- `PLATFORMS` += `"wearos"`; `ENV_FAMILIES` += `"complication"`.
- `WidgetConfig.complication?: ComplicationConfig` (in `SURFACE_SPECS`; TypeScript and Kotlin
  constants generated).
- Plugin config: `watchSecrets?: boolean` (default false, opt-in), `watchGroups?: string[]` (Apple: App
  Groups added to the watch targets).
- Fixtures: `tests/fixtures/resolve/env-wearos.json`, `tests/fixtures/complication/*.json`,
  `tests/fixtures/watch/extras.json`.
- `getWatchStatus` reports the Wear watch on Android, same struct.

### CLI

`init-android --wear` (modelled on `init-ios --watch`): includes the three modules, adds the
phone dependency, writes `gen/android/wear` once (`--force` overwrites); `--widget-id`,
`--widget-group`, `--widget-instance` set a default tile placement. Idempotent by marker.
Nothing is written to `tauri.conf.json`.

### Apple Watch parity

The same feature set on the Apple Watch (design §12.2, steps A1–A8):

- Every App Group on the watch (`TauriWidgetsAppGroups`, entitlements from the iOS app plus
  `watchGroups`); the iPhone mirrors every registered group at launch (`watch-e2e.sh` mirrors a
  second group).
- Placements in the watch list and an `AppIntentConfiguration` watch widget with
  recommendations [V R§9.7]; the template passes the iPhone widget's id as `preferred`.
- Images, fetched responses and secrets through the extras and the pull messages. A url
  image's bytes are the `data:` the Rust prefetch put on the stored config; the config goes to
  the watch without it and the watch draws the url's blob. The freshest-response rule and the
  listed-host rule are tested in `StoryWatchSecrets.swift` on the fake session; `watch-e2e.sh`
  step 13 checks secrets and the mirrored response on the simulators (no HTTP fixture server on
  the Apple side).
- The app screen ticks at every scheduled change; the corner draws the `complication` slot as
  its curved label with a gauge. `ImageRenderer` does not draw `widgetLabel`, so the corner has
  no pixel golden (the resolved label is checked).
- Widget-extension writes [V, step A6]: `WCSession.isSupported()` is true in the extension,
  but the session never finishes activating before the extension is suspended (the
  `watch-e2e.sh` step 14 probe logs no activation). So a store write in the extension posts the
  Darwin notification `git.s00d.tauri-widgets.store-written`, and the running app mirrors on
  it. With the app not running, the write reaches the watch at the next launch or activation.
- watchOS 26 controls [V, built against the watchOS 27.2 SDK; `ControlWidget` and friends are
  `watchOS 26.0`]: the CLI writes the same `TauriControls.generated.swift` into the watch
  extension, drawn from the mirrored `controls` key (the runtime control configs of ADR 0010;
  design §12.2 named a `control` slot, which does not exist). A watch tap goes to the iPhone as
  `$tap`s (`TauriControlTap.forward`). Controls that bring the app forward are left out on the
  watch: the watch cannot bring the iPhone app forward. Wear has no control surface.
- Not cuts, with reasons: direct-to-watch widget push needs a per-watch token in the app's
  server (its own ADR when that contract exists; the phone's push reaches the watch through the
  mirror); `RelevanceConfiguration` has no contract field to mirror; and
  `transferCurrentComplicationUserInfo` is ClockKit (the watch complications are WidgetKit).

### Testing

- JVM, with fakes and no sleeps (`FakeWearNetwork` with assets and requests, `FakeHttp`, a fake
  clock, manually drained executors): the wire corpora (0013 fixtures unchanged, `extras.json`),
  stories for every flow (mirror, all groups, tap, ack / taken, reset, two watches, app killed,
  offline, blobs, secrets, watch source fetch, activities, placements), Kotest models of the
  outbox and the blob cache.
- Goldens: ProtoLayout layout dumps for every case and mapping row, tile pixel goldens,
  complication data dumps and icon goldens, watch app screenshots.
- Emulators: `scripts/sh/wear-e2e.sh`, the real Data Layer, two watches, a host HTTP fixture
  server: mirror, app not running, tap with the phone killed, duplicate, offline, reset,
  request path, complications, two watches, all groups and instances, images and activities,
  `source` with secrets. Every scenario must pass; none is skipped.
- Apple: the same fixtures and stories in Swift (`StoryWatchBlobs`, `StoryWatchSecrets`,
  `StoryWatchAppScreen`, `StoryWatchControls`), and new `watch-e2e.sh` steps: second group,
  instance, image, secrets and mirrored response with the opt-out, and an extension write.

### Found on the emulators

`wear-e2e.sh` changed the design in these places (design §10.6):

- **Exact paths.** The Data Layer's `FILTER_PREFIX` lists the items below a path, not the item
  at it, so the watch never read the context. `WearLink.items(path)` lists the item at the
  path (`FILTER_LITERAL`) unless the path ends in `/`; the fake follows the same rule.
- **The secrets revision covers the names.** The context's `secretsRev` was the app's secrets
  revision only, so a secret stored before the config naming it never reached the watch. The
  wire revision is now the first 16 hex of SHA-256 of the app's revision and the names a reply
  holds, sorted (`SecretsWire.rev`, `WatchExtras.secretsRev`, pinned in `extras.json`).
- **A new secret refetches.** A fetch that found its secret missing backs off by the source's
  minutes, so the watch waited that long after the secret arrived. When the watch stores a new
  value, every placement whose header names it is due at once (`WatchSource.secretsChanged`,
  as the phone's `WidgetSource.secretChanged`).
- **The face is its own package.** A Watch Face Format face is a resource-only APK with its own
  package (`git.s00d.widgets.e2e.face`); one package for app and face (design §10.6) is not
  possible.
- **Slot types.** A WFF default provider of type `MONOCHROMATIC_IMAGE` is not applied to a
  third-party source on Wear OS 7.1 (the slot stays empty); `SHORT_TEXT` and `SMALL_IMAGE`
  are. The test face uses those.
- **Both channels deliver.** With the phone app running, a tap's outbox item often arrives
  before the request reply. Each tap is applied once whichever channel wins; the other copy is
  a no-op (`applied=false`).
- **Stopped apps wake.** On the emulators a force-stopped phone app is started by Google Play
  services for a watch item, and a force-stopped watch app by its listener; not verified on a
  device (see below).
- **Delays.** Phone write to both watches' replicas: about 40–160 ms on the emulators (device clocks
  offset over adb, ±50 ms); a watch tap reaches `pending_actions` in 80–230 ms.
- **One tile per service.** The carousel offers a tile service once: the tile editor no
  longer lists `TauriTileService` once it is added, and the debug `add-tile` replaces it. The
  design's fallback holds: `init-android --wear --tiles N` (1 to 5) declares the library's
  `TauriTileService2`..`5` as more slots, each with its own selection per tile id (S10 runs two).
- **Offline.** Removing the phone's `adb forward` keeps the open connection; airplane mode on
  the watch drops the link at once and it is back in seconds.
- **HTTP on the watch.** A `source` takes plain `http` only for `localhost` / `127.0.0.1`; the
  e2e watch reaches the host fixture server through `adb reverse`.

## Alternatives rejected

- **Glance Wear widgets now.** Alpha with announced API removals and `compileSdk 37.1`
  [V R§9.6]: a library on it breaks its users each alpha. Built at beta.
- **`glance-wear-tiles`.** Deprecated [V R§1.5].
- **Messages only.** No persistence, no retry [V R§2].
- **`ChannelClient`.** A stream with nothing persisted.
- **Payloads inside the context.** Would hit the 100 KB item limit on Wear and an unpublished
  size limit on Apple; content-addressed blobs move each payload once and dedupe.
- **The phone fetching `source` for the watch only.** A watch away from the phone would show
  stale data; Apple's watch already fetches. Both travel and the freshest wins.
- **Secrets in a DataItem or the application context.** Persisted in the transport's store;
  a request is not.
- **`transferFile` for Apple blobs.** Does not run in the Simulator (0013), so it could not be
  tested.
- **Phone-side rasterising of charts and icons.** One bitmap per size, family and state crossing
  the link on every data change; the watch has the drawing code and the data already.
- **One APK for phone and watch.** Unsupported [V R§6].
- **Core as a Gradle module every app includes.** Every app would edit `settings.gradle` on
  upgrade.
- **`play-services-wearable` in the plugin.** Every Android app would pay for a watch it does
  not have.
- **A Compose-for-Wear list screen.** A third renderer to keep in parity.
- **Complication values guessed from the `accessory` layout.** Fragile [A R§7].
- **The phone applying the watch `set` natively.** Two authority paths, breaks `outbox.json`.
- **Horologist data-layer helpers.** An extra dependency for UX the design does not use.
- **A `plugins.widgets.watch` check on Android.** The listener must run before the plugin loads.

## Consequences

- The Android sources split into `core/` and the plugin; codegen paths move; every group write
  goes through one opener (the registry).
- A second build product: `./gradlew :wear:assembleRelease`, signed like `:app`; version code =
  phone + 1 000 000 000.
- With the phone app closed, a watch tap still lands in `pending_actions`; the watch draws it
  until the app applies it.
- Group ids must be `group.*`; others are dropped and logged.
- Data may pass through Google servers, end-to-end encrypted [V R§2]. Secrets referenced by
  mirrored sources are stored on the watch only when `watchSecrets: true` (default false).
- A Wear watch paired with an iPhone has no Data Layer [V R§2]; the watch app says so and still
  fetches `source` itself.
- Platform limits that stay (not cuts): tiles do not scroll (a tile `list` shows the rows that
  fit, the app screen all) [V R§1.1]; complication pushes ≤ 1 per 5 min on average [V R§1.2];
  tile updates throttled [A R§1.1]; custom fonts draw in the system font on the tile [A, traced];
  a layout that needs text below 9 sp to fit the inscribed square shows part of itself on the
  tile and all of it in the app (scrolling).
- Wear OS 3 watches that never updated to Wear OS 4 are not supported (`minSdk 33`).
- `:tauri-widgets-wear` needs Kotlin 2.1+: tiles 1.6 / protolayout 1.4 carry Kotlin 2.1
  metadata. In this repository it is a standalone Gradle build (`./gradlew -p wear`), since
  the plugin's own build stays on Kotlin 1.9; an app that adds `--wear` must build with
  Kotlin 2.1+, which `init-android --wear` checks.

## Not verified on device

- Data Layer delivery timing over Bluetooth or the cloud (e2e measures emulator timing only).
- Tile update throttling and complication push limits on real watches; ambient and off-wrist
  throttling.
- OEM tile renderers; `DashedArcLine` and the M3 circular progress misrender on the API 36
  emulator [V R§1.1], so pixel goldens are recorded on the JVM.
- A link started on the phone: `RemoteActivityHelper` needs the companion app's
  `handle_remote_intent` capability, absent on the e2e phone (route B has no companion app);
  the e2e checks the watch side and the "Open on your phone" fallback.
- Phone Live Update bridging (OEM-dependent [V R§1.4]) and the bridging tag exclusion on OEM
  watches.
- A force-stopped phone or watch app getting Data Layer binds on a device [A R§2] (both do on
  the Wear OS 7.1 emulators, `wear-e2e.sh` S2).
- Two physical watches on one phone (e2e runs two emulator watches).
- Watch network fetches over LTE.
- Release signing of two modules and the Play Multi-APK upload.
- Apple Watch: secrets in the watch Keychain on hardware; the curved corner label on a real
  face; the widget-extension write path (Darwin notification) on a device; watchOS 26 controls
  in a real watch's Control Center, and their taps.
