# 0011 — Store and delivery: one set of invariants

Status: Accepted

## Context

The app ↔ widget communication audit (December 2026) confirmed 20 findings, each with a
reproducer (logs `target/logs/audit-*`). They are not 20 bugs: they are a few rules that
some paths keep and others do not. The store is one string map per group (`config:`,
`data:`, `state:`, `fetched:`, `pending_actions`, `__meta_nonce__`) shared by up to three
writers — the app host, the widget extension / provider / receiver, and on macOS several
transports (App Group file, UserDefaults suites, the extension container file) — and
delivered to JavaScript as events ([0005](0005-action-listener-gate.md)).

Confirmed findings (IDs from the audit):

| ID | Where | What breaks |
| --- | --- | --- |
| S1 | `src/desktop.rs` `write_job`, `adopt_newer_disk_map` | Host and extension both bump nonce N → N+1; `>` sees no newer disk map, the host writes its cached map over the extension's `state:` |
| S2 | `src/desktop.rs` `drain_pending_actions`, `src/macos_transport.rs` | Extension fans a tap out to every transport; the drain clears only the polled one; the 30 s sibling sweep delivers it again |
| S3 | `src/desktop.rs` `ensure_action_poller` | macOS-only: a Board tap on Windows reaches the running app only when JS polls; the poller thread never stops |
| S5 | `src/commands.rs` `set_widget_state` | `$inc` computed from a read outside `with_store_lock`, written later through `PersistQueue`: 400 concurrent increments end at 390 |
| S8 | `widget-src/main.ts` `loadConfig`; `src/desktop.rs` `set_widget_config` | Push emitted before the store write; a `loadConfig` started earlier resolves later with the old config and wins |
| S9 | `src/desktop.rs` `load_map_locked`, `persist_windows_shared_map` | Windows: the map is cached once and written whole, rolling back the provider's `board_widgets` |
| S10 | `templates/windows-widget/WidgetProvider/Store.cs` `WriteUnlocked`; `load_map_locked` | `File.Copy` over the live file is not atomic; a torn first read is cached by the host as an empty map forever |
| S11 | `templates/windows-widget/Package.appxmanifest.fragment.xml`, docs | MSIX AppData write virtualization: a file the provider creates first is invisible to the host |
| S12 | `src/commands.rs` `poll_pending_actions` | `onWidgetAction`'s first poll emits `$state` envelopes as `widget-state-changed` before the app listens to that event |
| A1 | `src/models/activity.rs` `validate` | 4096-byte check on unescaped JSON; the content state carries it as an escaped string (4062 → 5092) |
| A2 | `swift/.../WidgetDataStore.swift` `withStoreLock`, `src/macos_transport.rs` `with_store_lock` | Lock file exists only with an App Group container: with the `widgetContainer` driver neither side locks |
| A3 | `swift/.../WidgetDataStore.swift` `loadFreshestMapWithSource` | A file transport holding `config:{id}` wins without a nonce comparison |
| AC | `src/adaptive_card/**` | Resolved text containing `${…}` is evaluated again by adaptivecards-templating on the Board |
| M4 | `src/mobile.rs` `init` | Android cold start with only `listen("widget-action")`: `known_groups` is empty, the fallback drain finds no group |
| M5 | `android/.../WidgetActionCallback.kt` `applySet`, `WidgetBridgePlugin.kt` `setWidgetState` | `readState` + `applySet` outside `STATE_LOCK`: 600 increments end at 574 |
| M6 | `swift/.../WidgetActionIntent.swift` `awaitHostAnswer` | Watches only `state:` / `config:{id}`: a `data:` / instance answer costs the full 1 s; real-time polling in the test |
| M7 | `ios/Sources/WidgetPlugin.swift` `observe` | An activity push token emitted before the JS listener is lost; no getter |
| D6 | `android/.../WidgetScheduler.kt` `WidgetTickReceiver` | Tick during a live Glance session: `provideGlance` does not run, nothing reschedules, the alarm chain stops |
| D7 | `android/.../ActivityNotifications.kt` `post` | No `deleteIntent`: a swiped-away Live Update stays `active:` and `updateActivity` re-posts it |
| D8 | `android/.../TauriGlanceWidget.kt` receiver | No `onRestored`: after backup restore the `widgetId` / group / instance / state keys point at old ids |

Suspected, unproven: A5 (an extra `reloadAllTimelines()` in `WidgetStateIntent.perform`).
Refuted: A4, the Windows part of S5, the stale-data part of M6.

## Decision

Eleven invariants. Every store and delivery path on every platform keeps all of them; each
finding is a path that broke one. Each invariant has one shared test that fails on today's
code and is the regression test afterwards.

### I1. One read-modify-write under the store lock

Every change that depends on stored values — `$inc` / `$toggle`, queue append, queue drain,
state replace, host config / data writes — is one critical section: **lock → read freshest
→ compute → write → unlock**, synchronous, on every host and extension path.

- Lock identity is the shared data file's `.lock`, the same on both sides: the App Group
  file when there is one, else the extension container file (`widgetContainer`, using the
  `WIDGET_SANDBOX_DATA_FILE` / container path both sides already compute), Windows
  `widget_data.json.lock`. Android (one process, SharedPreferences): one `STORE_LOCK` in
  `WidgetStoreKeys` used by the tap receiver, the plugin and the queue.
- Rust API: `Widget::update_items(group, |map: &DataMap| -> Vec<(String, Option<String>)>)`
  runs the closure under `with_store_lock` and writes the returned delta. `set_items` is
  `update_items` with a constant delta; on macOS the constant-delta case may still go
  through `PersistQueue` (it reads nothing), but nothing that reads a value does.

### I2. Freshest by nonce, everywhere

- Readers choose among candidate maps by `(__meta_nonce__, __meta_updated_at__)` only, across
  all candidates. No preference by content (A3's "file transport holding `config:{id}`
  wins" goes).
- Writers set `nonce = max(nonce of every map read under the lock) + 1`. The extension writes
  every transport, so the host's working transport carries the maximum; sibling sweeps
  write empty maps with nonce 0.
- Anyone waiting for "the app answered" watches `__meta_nonce__`, not a key list (M6), with an
  injectable tick.

### I3. Delta writes only

A writer writes only the keys it changed (plus meta) onto the map it just read under the
lock. No in-memory map is ever the base of a write. The host's in-memory map is a read cache:
invalidated when the file's `(mtime, len)` or the nonce changes, overlaid with
`PersistQueue`'s unwritten keys; a failed or unparsable read is never cached (S10 host side).

### I4. Atomic file replace

Every store file write is temp file in the same directory + rename / replace: Rust
`atomic_write`, Swift `.atomic`, C# rename over the target (see
[Refinements](#refinements-found-while-implementing-k3-k4-k6): not `File.Replace`). A reader that fails to parse treats the result as
"unknown, try again next tick", never as an empty map.

### I5. No event consumed before its listener; each item delivered once

- `store::ListenerGate` becomes per stream: `action`, `state`, `lifecycle` (the last for
  [0008](0008-defaults-lifecycle-assets-secrets.md) part 2). A drain takes only envelopes of
  open streams; `$state` envelopes stay queued until the `state` gate opens.
- JS helpers subscribe first, then open their stream with one poll:
  `onWidgetAction` (as now), new `onWidgetStateChange(cb)` (`listen("widget-state-changed")` +
  `poll_pending_actions({ streams: ["state"] })`), `onWidgetLifecycle`. The 10 s fallback of
  0005 opens every stream, so raw `listen(...)` keeps working as before.
- A drained envelope is removed from **every** transport that holds a copy, in the same
  critical section (S2), so a sweep cannot deliver it again.

### I6. Retained values for late subscribers

A value that is "the latest X" — activity push token per id, push-to-start token — is stored
when it arrives and has a getter; the event only says it changed. New command
`get_activity_push_token(id)` / `getActivityPushToken(id)` (iOS; `null` elsewhere), same
pattern as `getActivityPushToStartToken`. `onActivityTokens` calls the getters after
subscribing.

### I7. Generation guard for renderer loads

In `widget-src`, every config / data / state apply bumps a generation; an async load
(`loadConfig`, `firstItem`, `loadState`) records the generation at start and is dropped if it
changed. The host emits `widget-config-push` after the store write, not before.

### I8. One host poller on macOS and Windows

`ensure_action_poller` runs on macOS and Windows (Board taps land in `widget_data.json`).
The poller is owned by `Widget`: a stop flag set on `RunEvent::Exit` and on drop; its body is
`Widget::poll_once()` (public, `#[doc(hidden)]`) so tests call one tick instead of waiting.
Known groups are seeded from `cfg.app_group` by one function, `store::initial_groups(cfg)`,
used by desktop and mobile `init` (M4).

### I9. Android lifecycle receivers

- `WidgetTickReceiver.onReceive` computes and schedules the next wake itself
  (`WidgetScheduler.rescheduleAll`, over every bound placement) before `updateAll`, so a live
  Glance session that skips `provideGlance` cannot break the chain.
- Activity notifications carry a `deleteIntent` to `ActivityActionReceiver` (intent action
  `…ACTIVITY_DISMISSED`), which clears `active:` / `ts:`; `post(start = false)` for an id that
  is no longer active or not in `activeNotifications` returns "dismissed" instead of
  re-posting.
- `TauriGlanceWidgetReceiver.onRestored(old, new)` moves every `appWidgetId`-keyed entry
  (`widgetId:`, `group:`, `instanceChoice:`, `state:{id}#{appWidgetId}`) from old to new ids
  under `STORE_LOCK` (`WidgetStoreKeys.migrateIds`).

### I10. Limits and escaping on the final bytes

Size limits and template escaping apply to the exact bytes the consumer parses:

- Activity: `ActivityContent::content_state_bytes()` = length of the encoded
  `ContentState { json: <request as string> }` (escaped); `validate` uses it (A1). The push
  crate already checks the full APNs body.
- Adaptive Cards: every resolved string the host puts into a card goes through one
  `adaptive_card::literal()` that escapes `${` for the templating engine (AC). The escape form
  is proven by the I-chunk test with the real adaptivecards-templating 2.3.1, not assumed.

### I11. Windows package sees one file

The MSIX fragment disables AppData write virtualization for the package
(`desktop6:FileSystemWriteVirtualization` disabled, restricted capability
`unvirtualizedResources`), so host and provider see the same `widget_data.json` whoever
creates it first. Docs stop recommending `TAURI_WIDGETS_DATA` set only in the host process
(the provider would not see it).

## Finding → invariant → change → test

| ID | Inv. | Change (file: function) | Test |
| --- | --- | --- | --- |
| S1 | I1 I2 I3 | `src/desktop.rs`: `write_job` reads freshest under the lock and applies only `PersistQueue` keys; `adopt_newer_disk_map` and the in-memory nonce bump go | `model_store` (new): `ExtensionSet` then `HostSet` at equal nonce — extension key survives |
| S2 | I5 | `src/desktop.rs` `drain_pending_actions`: `clear_pending_actions_in(all_transports)` inside the lock; sweep clock injectable | `story_transports::action_queue_enqueue_poll_clear_merge` gains: tap on 3 transports → poll → advance sweep clock 30 s → poll → one delivery |
| S3 | I8 | `src/desktop.rs` `ensure_action_poller` for `windows`, stop flag, `poll_once` | `story_taps` (Windows): provider-style queue in the file → `poll_once` → one `widget-action`; after exit `poller_running() == false` |
| S5 | I1 | `src/commands.rs` `set_widget_state` → `widget.update_items` with the patch closure | `model_store` threaded story: 4 host threads × 100 `$inc` vs 100 extension `$inc` behind a barrier → exactly 500 |
| S8 | I7 | `widget-src/main.ts` generation counter in `loadConfig` / layer loads; `src/desktop.rs` `set_widget_config` emits after `set_items` | `tests/desktop/events.spec.ts`: IPC mock holds the first `get_widget_config` reply until after a push → DOM shows the pushed config |
| S9 | I3 | `src/desktop.rs` `load_map_locked` (cache by `(mtime,len)`), `persist_windows_shared_map` writes the delta only | `story_transports` (Windows): provider writes `board_widgets` after the host cached → host `set_items` → `board_widgets` kept |
| S10 | I4 I3 | `Store.cs` `WriteUnlocked` → `File.Replace` / `File.Move`; Rust read failure not cached | xUnit `StoreTests` (reader thread vs writer: never a partial map); Rust `model_store` `TornRead` action |
| S11 | I11 | `Package.appxmanifest.fragment.xml`; `docs/content/1.guide/12.setup/5.windows.md`, `3.api/7.env.md`, `1.guide/10.troubleshooting.md`, `templates/windows-widget/README.md` | `tests/cli/windows-scripts.test.mjs`: fragment declares the opt-out and the capability |
| S12 | I5 | `src/store.rs` per-stream gate; `src/commands.rs` `poll_pending_actions(streams)`; `guest-js/api/actions.ts`, `instances.ts` `onWidgetStateChange` | `model_ipc`: `QueueStateTap`, `Subscribe(stream)`, `Poll(streams)` — state events only after the state stream opened, each once |
| A1 | I10 | `src/models/activity.rs` `validate` via `content_state_bytes` | `model_activity` predicts rejection by escaped size; `corpus_activity_push` `escaped-near-limit.json` (4062 raw / 5092 escaped) |
| A2 | I1 | `src/macos_transport.rs` `with_store_lock` and Swift `withStoreLock`: lock next to the container file when there is no App Group | `story_macos_store` + Swift `StoryTransport`: same env overrides → same lock path on both sides |
| A3 | I2 | `WidgetDataStore.swift` `loadFreshestMapWithSource`: one pick over all candidates | Swift `StoryTransport.testFreshestByNonceAcrossTransports` (stale file with config vs newer defaults) |
| AC | I10 | `src/adaptive_card/{text,data,interactive,media}.rs` through `adaptive_card::literal` | `corpus_adaptive_card` case with `${` in data; I-chunk vitest expands it with the real engine |
| M4 | I8 | `src/mobile.rs` `init` seeds via `store::initial_groups` | `story_plugin_config`: `initial_groups` for each config shape |
| M5 | I1 | `WidgetStoreKeys.applySetLocked` used by `WidgetActionCallback.applySet` and `WidgetBridgePlugin.setWidgetState` | Kotlin `ModelWidgetState` gains `TapSet` / `PluginSet`; story: 2 threads × 300 `$inc` → 600 |
| M6 | I2 | `WidgetActionIntent.awaitHostAnswer` watches `__meta_nonce__`, takes a tick function | Swift `StoryState.testActionWaitsForTheAppsAnswer` with a manual tick; a `data:` answer returns at the next tick |
| M7 | I6 | `ios/Sources/WidgetPlugin.swift` token map under `tokenLock`; command `get_activity_push_token` (`src/commands.rs`, `src/mobile.rs`, `src/desktop.rs`, `build.rs`, `permissions/**`); `guest-js/api/activity.ts` | `ios/Tests/PluginTests`: token stored before any listener is returned by the getter; `model_ipc` `PushToken(id)` → `null` on desktop |
| D6 | I9 | `WidgetScheduler.kt` `WidgetTickReceiver.onReceive` → `rescheduleAll` | Kotlin `StoryWidgetPlatform`: Robolectric `ShadowAlarmManager` — tick with no `provideGlance` still leaves the next alarm |
| D7 | I9 | `ActivityNotifications.kt` `post` (`setDeleteIntent`, active check), `ActivityActionReceiver` | Kotlin `StoryActivityNotifications`: post → send the delete intent → update returns dismissed, nothing re-posted |
| D8 | I9 | `TauriGlanceWidget.kt` `onRestored`, `WidgetStoreKeys.migrateIds` | Kotlin `StoryWidgetPersistence`: bind ids 1, 2 with state → `onRestored([1,2],[7,8])` → reads under 7, 8 equal the old ones |
| A5 | — | K3 proves it with a test (count reloads in `WidgetStateIntent.perform`) and fixes, or drops it | — |

### Shared tests per invariant

- I1 / I2 / I3 / I4 → new Rust `tests/it/model_store.rs` (one `mod model_store;` line in
  `tests/it/main.rs`). Actions: `HostSet(k, v)`, `HostState(patch with $inc)`,
  `ExtensionSet(k, v)` / `ExtensionInc` / `ExtensionTap` (a test-side writer that follows the
  Swift algorithm on the same files and lock), `Drain`, `Sweep` (test clock), `TornRead`
  (truncate the file mid-write as an old provider would), `Restart` (drop the host cache).
  Model = one `BTreeMap` + queue; check after every step that no key and no tap is lost or
  duplicated and the nonce only grows. Plus one threaded story (barrier, no sleeps, exact
  count). Swift `ModelState` and Kotlin `ModelWidgetState` gain the same two writer kinds.
- I5 → `model_ipc` actions above; `story_transports` sweep step.
- I6 → `ios/Tests/PluginTests` + `model_ipc` `PushToken`.
- I7 → `tests/desktop/events.spec.ts` story.
- I8 → `story_taps` (`poll_once`, stop) and `story_plugin_config` (`initial_groups`).
- I9 → three Robolectric stories.
- I10 → `model_activity`, `corpus_activity_push`, `corpus_adaptive_card`.
- I11 → `tests/cli/windows-scripts.test.mjs`.

## Chunks and order

Files are disjoint between chunks; a chunk touches only its list.

| Chunk | Findings | Files |
| --- | --- | --- |
| K1a Rust store core | S1 S2 S3 S8 (host order) S9 S10 (host) A2 (host), I8 poller | `src/store.rs`, `src/desktop.rs`, `src/macos_transport.rs`, `src/transport.rs`, `tests/it/{model_store.rs (new), story_transports.rs, story_macos_store.rs, story_taps.rs}`, one line in `tests/it/main.rs` |
| K1b Command layer + iOS bridge | S5 S12 M4 M7 | `src/commands.rs`, `src/mobile.rs`, `src/lib.rs`, `build.rs`, `permissions/**`, `guest-js/api/{actions,instances,activity}.ts`, `guest-js/index.ts`, `ios/Sources/WidgetPlugin.swift`, `ios/Tests/PluginTests/**`, `tests/it/{model_ipc.rs, story_plugin_config.rs}`, `docs/content/2.features/03.interactive.md`, `docs/content/3.api/{1.js,2.reference,4.commands}.md` |
| K3 Swift extension store | A2 (ext) A3 M6 A5 | `swift/Sources/TauriWidgets/{WidgetDataStore,WidgetActionIntent}.swift`, `swift/Tests/TauriWidgetsTests/{ModelState,StoryTransport,StoryState}.swift` |
| K4 Renderer, cards, activity size | S8 (renderer) AC A1 | `widget-src/main.ts`, `tests/desktop/events.spec.ts`, `src/adaptive_card/**`, `src/models/activity.rs`, `tests/it/{corpus_adaptive_card,model_activity,corpus_activity_push}.rs`, `tests/activity-push/**` |
| K5 Android | M5 D6 D7 D8 | `android/src/main/java/{WidgetStoreKeys,WidgetActionCallback,WidgetBridgePlugin,WidgetScheduler,ActivityNotifications,TauriGlanceWidget}.kt`, `android/src/main/AndroidManifest.xml`, `android/src/test/java/git/s00d/widgets/{ModelWidgetState,StoryWidgetState,StoryWidgetPlatform,StoryActivityNotifications,StoryWidgetPersistence}.kt` |
| K6 Windows provider | S10 (provider) S11 | `templates/windows-widget/**` (incl. a new `WidgetProvider.Tests` xUnit project if chunk I has not made it), `docs/content/1.guide/12.setup/5.windows.md`, `docs/content/3.api/7.env.md`, `docs/content/1.guide/10.troubleshooting.md`, `tests/cli/windows-scripts.test.mjs` |

Order:

1. Wait for the test-rework chunks **C2** (store tests out of `src/`, macOS transport paths
   as arguments — `model_store` uses them to point both writers at temp files) and **C3**
   (desktop island test clock; `src/desktop.rs`) to merge. Nothing here starts before.
2. **K1a**, **K3**, **K4**, **K5**, **K6** in parallel (disjoint files). K1a and K3 agree on
   the lock path rule above; neither waits for the other — each side's story pins the path.
3. **K1b** after K1a (uses `update_items` and the per-stream gate).
4. ADR 0008 chunks after the chunks that own their files (P1–P4 after K1b and K5; P5 after
   K4).

## Interaction with ADR 0008

- Lifecycle events (0008 part 2) are the third gated stream of I5; their ack is written only
  after the emit to a listener, and the snapshot is a retained value (I6).
- Fetched-cache writes, "mark stale" for refresh, image-store files and the ack file follow
  I1, I3 and I4.
- The compact activity payload (0008 part 7) is measured by I10's `content_state_bytes` after
  compression.

## Consequences

- One store algorithm in three languages (Rust, Swift, Kotlin; C# keeps its own lock and gets
  atomic replace). Every write is synchronous under a cross-process lock except constant
  host writes on macOS, which may still be queued.
- Siblings are touched on every drain that finds taps (not on every poll); polls stay one
  `stat` of the working file.
- Apps using raw `listen("widget-state-changed")` without `onWidgetStateChange` get queued
  extension state changes after the 10 s fallback instead of at the first `onWidgetAction`
  poll — the same rule as actions in 0005.
- The Windows package declares a restricted capability (`unvirtualizedResources`); Store
  submission needs a justification.

## Refinements found while implementing (K3, K4, K6)

- **I2 — the nonce as the answer (K3).** `WidgetActionIntent.awaitHostAnswer` watches
  `__meta_nonce__`. A new nonce counts as the app's answer only when some key other than
  `pending_actions` and the meta keys changed (`state:`, `data:`, `config:`, `instances:`):
  the host's drain of this very tap also bumps the nonce, but only empties the queue. The
  wait is `ticks` × an injectable `tick` (production: 20 × 50 ms), so tests drive it without
  real time. Readers still pick maps by `(nonce, updated_at)` alone.
- **I10 — escaped bytes (K4).** `ActivityContent::content_state_bytes()` is the length of
  `{"json": "<request as a JSON string>"}`: every `"` and `\` of the request costs one more
  byte, so a quote-heavy request of 4062 raw bytes measured 5092 (finding A1) and is rejected. Android
  has no such limit and posts the same request (`CorpusActivityPush.escapedNearLimitPostsOnAndroid`);
  the shared fixture is `tests/activity-push/escaped-near-limit.json`. Adaptive Cards:
  `adaptive_card::literal` touches only strings holding `${`, turning `${` into `\${` and a
  backtick into `` \` `` (the engine parses such a string as a backtick template, where a bare
  backtick fails the whole card); every string of a transpiled card goes through it before
  `$when` is added. `tests/unit/corpus_adaptive_templating.test.ts` round-trips it through
  the real adaptivecards-templating 2.3.1.
- **I4 on Windows (K6)** replaces the `File.Replace` wording above. `ReplaceFile` lets a
  concurrent reader see the map missing or locked, so the provider renames like Rust
  `std::fs::rename`: `File.Move(tmp, path, overwrite: true)` (`MoveFileEx`
  `REPLACE_EXISTING`), and when a reader holds the target open (access denied) a
  POSIX-semantics rename through `SetFileInformationByHandle(FileRenameInfoEx)`, which
  replaces the file under the open handle. Readers open the map with `ReadShared`
  (`FileShare.ReadWrite | Delete`, as `std::fs` does), so the host's rename never fails
  because the provider is reading. xUnit `StoreTests` (`HostReaderNeverSeesAPartialMap`,
  `ProviderReadsNeverBlockHostRename`) run it on NTFS in CI.

## Test isolation

Two test processes (nextest, parallel worktrees) must not share any store; a shared one
showed up as a model failure (counter 515–548 instead of 500, steps reading another
process's taps).

- `StorePaths::defaults_file`: a `widget_data.json` that stands in for the App Group
  `UserDefaults` suite. The suite is one per machine (cfprefsd) whatever the sandbox; the
  harness puts the file in its per-process sandbox. Production leaves it `None`.
- `StorePaths::skip_fsync`, tests only: skips `F_FULLFSYNC` before each rename. The rename
  alone keeps every reader on a whole map; the flush only adds power-loss durability and
  serializes the whole volume. The plugin always flushes.
- `init_with_store_paths(paths)`: the harness hands its `StorePaths` to the plugin instead of
  setting env vars; `StorePaths::from_vars` tests the env lookup without `set_var`.
- The default group is per app: `Widget::default_group` reads the app's own `appGroup`
  (`with_defaults` fills `group.<identifier>`), no process-global `OnceLock`, so a config
  defaulted earlier in the process cannot capture commands that omit `group`
  (`story_plugin_config::default_group_belongs_to_the_app`).
- Swift (2026-12-05): the store reaches its suites through `TauriDefaults.suite(name)`
  (`TauriDefaultsSuite`: `UserDefaults` in production, `TauriDefaultsFile` — a plist in
  `WIDGET_DEFAULTS_DIR` — when the env var is set, as `StoreSandbox` does). Before, `swift test`
  left ~149 plists per run in `~/Library/Preferences` (`group.test.<name>.<uuid>` and
  `test.<name>.<uuid>`); `removePersistentDomain` does not help: cfprefsd rewrites the emptied
  plist after it is deleted. The one Swift test on the real suite
  (`testRealUserDefaultsSuiteLeavesNoFile`) names it by an absolute path in its sandbox.
- Left uncovered: named App Group suites (`group.*` and the bare id) are checked on a Mac
  with the extension installed.

## Owner decisions (2026-12-04)

- **I11 / MSIX virtualization:** no restricted capability by default. A host that runs inside the same MSIX package is virtualized the same way as the provider, so both see one file; K6 proves this case. Only the sparse-package setup (unpackaged host + package for the provider) gets `unvirtualizedResources` in its template, documented with the reason (sparse packages do not go through the Store anyway).
- **Bare `listen("widget-state-changed")`:** accepted. State is persisted, so nothing is lost: queued changes arrive after the 10 s fallback of [0005](0005-action-listener-gate.md); docs recommend `onWidgetStateChange`.
