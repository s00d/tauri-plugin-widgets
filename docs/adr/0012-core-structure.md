# 0012 — Core structure: one owner per piece of state

Status: Accepted (implemented in chunks K0–K7; notes at the end)

## Context

The final audit (December 2026, `audit-final.md`, reproducers in `target/logs/audit-core-repro.log`
and `audit-structure-repro.log` of the auditor worktrees) queued a set of findings that are not
separate bugs. They share one cause: state with no single owner. `desktop::Widget` holds 25
fields, 4 of them for one running activity. Timers run as one thread per wait, and each reads its own clock.
Events are emitted from wherever a lock happens to be held. Desktop and mobile each hold their own copy of
the write path. This ADR fixes the owners first and the bugs as a result. It keeps the store
invariants of [0011](0011-store-and-delivery-fixes.md) unchanged and only changes who keeps them.

Rules this design follows (owner's rules, `TESTING.md`):

- One owner per piece of state (a struct with a `Mutex` inside, a scheduler, a native store).
  Others call the owner's methods. No lock is taken from outside its owner's file.
- No event emitted and no foreign callback run while a plugin lock is held.
- Testable from the boundaries: fake clock, fake HTTP server, fake shell, the IPC of `MockRuntime`.
  Tests wait for events, never sleep.
- Delete before adding. A trait only where there are two implementations or it is a test seam.
- Public API stays: guest-js functions and `Widget` methods keep their signatures (old ones
  `@deprecated` / `#[deprecated]`). Internals that are `pub` only for tests (`store::ListenerGate`,
  `desktop::TestHost`, `macos_transport` helpers) are not public API and move or narrow.

## Verification of the findings (HEAD `add1163`)

Verified by reading the code; the `core` reproducers (R1–R5) ran at `58254d8`, and none of the
code they touch changed since. "Present" = still in the code at the lines given.

### core

| # | Finding | Status | Where |
| --- | --- | --- | --- |
| 1 | Lifecycle sync emits while holding `acked` → a Rust `app.listen` handler that syncs deadlocks | **Present** | `src/lifecycle.rs:231` lock held through `emit` `:245-247` and `write_acks` `:250`; callers `src/desktop.rs:1466`, `src/mobile.rs:556` |
| 2 | `live_widgets` ignores the window's group | **Present** | `src/desktop.rs:259` map has no group, `:1446` `let _ = group;` |
| 3 | `store_fetched` has no generation check | **Present** | `src/desktop/fetch.rs:283-289` stores before the `gen` check at `:301` |
| 4 | macOS unreadable file → empty base → whole store overwritten (I4) | **Present (macOS)**; fixed on Windows/Linux | `src/macos_transport.rs:93` `read_map_file` → `None`; `src/desktop.rs:436-462`; Windows/Linux `read_store_file` `:2320` errors correctly |
| 5 | Window registered and fetching before `build()`; failed build fetches forever | **Present** | `src/desktop.rs:666` insert, `:687` `source_shown`, `:825` `build()?` |
| 6 | Native poll empties the whole queue; Rust holds the rest in memory only | **Present** | `ios/Sources/WidgetPlugin.swift:704`, `android/.../WidgetBridgePlugin.kt:940`, `src/mobile.rs:148,921-935` |
| 7 | Sync commands run on the main thread | **Present**: 18 commands | `src/commands.rs` `set_register_widget, reload_all_timelines, reload_timelines, request_widget, widget_action, report_receipt, get_widget_diagnostics, get_widget_trace, flush_widget_trace, set_controls, get_controls, reload_controls, get_active_controls, request_add_control, get_control_push_tokens, set_quick_actions, get_quick_actions, pin_quick_action` |
| 8 | Listener gate never closes on page reload | **Present** | `src/store.rs:520-549` (opens for good), `src/lib.rs:327-331` reload forgets lifecycle listeners only |
| 9 | ADR 0011 I8/I3 drift | **Present** | I8 "poller thread with stop flag" is now replaced by the scheduler (below); I3/I4 broken on macOS (#4) |
| 10 | `unsafe impl Send/Sync for Error`; two error-kind schemes | **Present** | `src/error.rs:118-119`; kinds `:46-57` vs kebab statuses `src/desktop/fetch.rs:57-65`; `src/surfaces.rs:643` `contains("Unsupported: ")` |
| 11 | `set_controls` read-modify-write outside the store lock | **Present** | `src/surfaces.rs:174-180`; unparsable key becomes `{}` `:140-148` |

### structure

| # | Finding | Status | Where |
| --- | --- | --- | --- |
| 1 | `transport=auto` probe never acks, leaves `__probe__` everywhere | **Present** | `src/transport.rs:125,216-284`, `src/config.rs:38` |
| 2 | `TransportKind::default()` = AppGroup, effective default = WidgetContainer | **Present** | `src/config.rs:16-18` vs `:134-138` |
| 3 | Two macOS reload paths | **Present** | direct `src/desktop.rs:966-1000` vs queued `:612,650` |
| 4 | Activity state in 4 maps / zombie island | **Mixed**: the zombie window is **fixed** (`:1787-1792`, `:1891`); the 4 maps and the leftover store keys after `end` are **present** | `src/desktop.rs:261,263,265`, `src/desktop/notify.rs:10`, `src/desktop.rs:1835-1857` |
| 5 | Two `set_widget_data` | **Present** | `src/commands.rs:203-244` vs `src/desktop/sources.rs:14-53` |
| 6 | Desktop/mobile `set_widget_config` duplicated, drifted | **Present** | `src/desktop.rs:1033-1158` vs `src/mobile.rs:358-465` |
| 7 | Three envelope classification loops | **Present** | `src/commands.rs:772`, `src/mobile.rs:203`, `src/desktop.rs:2080` |
| 8 | Test helpers in production code | **Present** | `src/macos_transport.rs:729-823`, `:165,568,637`; `src/transport.rs:287,294-374` |
| 9 | Dead code | **Present** | list in [Deleted](#what-gets-deleted) |
| 10 | Dead generated output | **Present** (1 file + 2 enums + check gap) | `android/.../render/WireTypes.kt`; `TauriQuickActionField`, `TauriControlsManifestField` in `Surfaces.swift`; `package.json:121` misses `Surfaces.kt` |
| 11 | Split clock seams, real sleeps | **Present** | seams: `island::TestHost`, `gate_now`, `clock_ms`, adaptive `NOW_MS`; real: `mobile.rs:67,183,194,284`, `desktop.rs:1236,2352`, `desktop/window.rs:238`, `desktop/sources.rs:74` |
| 12 | Mobile reload throttle env-only, docs say otherwise | **Present** | `src/mobile.rs:23-33,436`; docs `3.api/7.env.md:10`, `2.features/07.widget-updater.md:46-57`, `guest-js/api/updater.ts:70,88` |
| 13 | API shape inconsistent; error kinds | **Present** | positional: `setWidgetConfig`, `getWidgetConfig`, `setWidgetConfigFromPath`, `setItems`, `getItems`, `startWidgetUpdater`, `startActivity`, `updateActivity`, `registerActivityTemplate`, `setWidgetInstances`, `setWidgetSecret`, `deleteWidgetSecret`, `setControls`, `getControls`, `onWidgetLifecycle`, `onWidgetStateChange`, `pollPendingWidgetActions`, `endActivity`, `preloadImages`, `clearImages`, `getWidgetTrace` |
| 14 | ADR drift; stale chunk tables | **Present** | 0003, 0005 still `Accepted`; chunk tables `0008:184-202`, `0011` "Chunks and order" |
| 15 | Mobile native `setWidgetConfig` failure hidden | **Present** | `src/mobile.rs:404-427` falls back, traces `ok: true` |
| 16 | `widget_action` invalid group swallowed; limits hand-copied | **Present** | `src/commands.rs:723`; limits: source 256 KiB ×4 ports, refresh 15/1440/30 ×4, repeat 50/depth 8 ×4, activity 64 KiB ×4, image 3 MiB ×3, quick actions 15 ×2, secrets, instances |

### Other inputs

| Input | Status | Where |
| --- | --- | --- |
| contract #2 / gap: desktop activity template resolved once at command time; Rust `resolve_activity` has no env/locale | **Present** | `src/models/activity.rs:501-519` (`ResolveContext { data, ..Default }`), `src/commands.rs:480` |
| contract gap: known elements drop fields the typed model does not know | **Present** (by design today) | `src/commands.rs:99` typed `WidgetConfig`; re-serialized `src/desktop.rs:1051`, `src/mobile.rs:381` |
| contract #3 typed gate rejects parsing fixtures / `at: 500.0` / unknown elements | **Fixed** by fix-contract (`2d4e14a`), except the known-element fields above | `src/models/mod.rs:584` `Unknown(Value)` |
| desktop #5: a thread per Board rebuild | **Present** | `src/desktop.rs:1216-1248` |
| android/mobile #6: native poll takes only open streams | **Present** (= core #6) | |
| backlog: mock-runtime "not implemented" panic noise | **Half fixed**: no crash (`catch_unwind`), the noise is still printed | `src/desktop/window.rs:51-56` |
| backlog: `env.locale` not in `ENV_KEYS` | **Already consistent**: `locale` is a root (`src/resolve.rs:437`, 4 ports, `docs/content/3.api/1.jsx.md:85`), `env.locale` is referenced nowhere. Decision: stays a root only; nothing to do | |
| backlog: `DEFAULT_GROUP` global / `StorePaths` from env in tests | **Fixed** (K1b): `initial_groups(cfg)` per app, `init_with_store_paths` | `src/store.rs:411`, `tests/it/common/mod.rs` |

Out of scope (separate backlog, not structure): Swift/Kotlin decoder codegen and the
renderer-decoder corpus (contract #13 / gap 2), the Swift `awaitHostAnswer` real-time tick,
all device/VM checks.

## Decision

### 1. State owners

| State | Owner (file) | Replaces | Who else touches it |
| --- | --- | --- | --- |
| Store map per group, its lock, write queue, reload | `desktop::store::Store` (`src/desktop/store.rs`); mobile: the native store, behind `mobile::store` | `Widget.{store, rmw, persist, sibling_sweeps, macos_driver, paths, known_groups}` | only through `Store` methods (below) |
| Timers and the clock | `schedule::Scheduler` (`src/schedule.rs`) + `clock::Clock` | 7 sleeper threads, `TestHost`, `gate_now`, `clock_ms`, `board_timers`, `sources` map, `Poller` | jobs are closures given to `at(key, …)` |
| Ordered event delivery | `outbox::Outbox` (`src/outbox.rs`) | emits under locks in `lifecycle`, 3 classify loops | `send(items)` only |
| Listener gate | `store::ListenerGate` (per page) | gate per app start | `page_started`, `open_stream`, `open_streams` |
| Lifecycle acks | `lifecycle::Tracker` | same, minus emitting | returns events; caller sends to `Outbox` |
| Open widget windows | `desktop::window::Windows` | `Widget.windows` (no group) | `live(group)` |
| Source fetches | `desktop::fetch::SourceFetcher` | same + generation on store | `shown`, `hidden`, `fetch` |
| Running activities | `desktop::activity::Activities` | `activities`, `activity_ts`, `Island.entries`, `Notifier.shown` membership | `start`, `update`, `end`, `island()` |
| Island presentation | `desktop::island::Island` | keeps `expanded`, `polling` only | reads `Activities::island()` |
| OS notification handles | `desktop::notify::Notifier` | keeps handles only, no "has" queries | |

`desktop::Widget` becomes a set of owners plus the app handle and config:

```rust
pub struct Widget<R: Runtime> {
    app: AppHandle<R>,
    cfg: WidgetsPluginConfig,
    clock: Arc<dyn Clock>,
    sched: Scheduler<R>,
    outbox: Outbox,
    gate: ListenerGate,
    store: store::Store,              // desktop/store.rs
    windows: window::Windows,         // desktop/window.rs
    fetcher: fetch::SourceFetcher,    // desktop/fetch.rs
    activities: activity::Activities, // desktop/activity.rs (+ island, notifier inside)
    lifecycle: lifecycle::Tracker,
    receipts: ReceiptStore,
    trace: TraceStore,
    window_store: placement::WindowStore,
    secrets: SecretStore,
    images_lock: Mutex<()>,
}
```

`mobile::Widget` the same where it applies: `app, handle, default_group, clock, sched, outbox,
gate, store (known groups + throttle), receipts, trace, lifecycle, images_lock`. `held` is deleted.

Lock order (the only nestings allowed): `fetcher.slots → store lock`. Every other lock is
taken alone, never across a call to another owner. (Superseded by the core re-audit: see
"Core re-audit fixes" in the Implementation notes for the current list.)

### 2. Module map

```
src/
  lib.rs            plugin builder, hooks: on_page_load → gate.page_started; Exit → sched.stop
  clock.rs          Clock trait, SystemClock                              (new)
  schedule.rs       Scheduler, JobKey                                     (new)
  outbox.rs         Outbox, Outgoing                                      (new)
  write.rs          shared config / data / instances write core           (new; desktop + mobile)
  limits.rs         every contract limit, the one source of codegen       (new)
  test_support/     #[cfg(feature = "test-support")] #[doc(hidden)]       (new)
    mod.rs          init_for_test(paths, shell, VirtualClock), advance, run_due
    store.rs        FakeTransport (moved from transport.rs)
  store.rs          keys, Delta, freshest, Stream, StreamSet, ListenerGate, take_open, outgoing
  lifecycle.rs      Tracker::sync returns events
  commands/{mod,store,activity,delivery,surfaces,windows}.rs   (split of commands.rs, all async)
  desktop.rs        Widget struct, init, small commands
  desktop/{store,write,activity,delivery,board,window,fetch,sources,island,notify,placement,…}.rs
  mobile/{mod,store,write,delivery}.rs                         (split of mobile.rs)
```

`write.rs` is shared without a trait: desktop and mobile are never compiled together. It calls
the *port surface*, a fixed set of inherent methods both `Widget`s define with the same
signatures (the CI `mobile-targets` job compiles the mobile side):

```rust
// both desktop::Widget and mobile::Widget
pub(crate) fn write_delta(&self, group: &str, delta: Delta) -> Result<Vec<String>>; // transports written
pub(crate) fn read_view(&self, group: &str) -> Result<DataMap>;
pub(crate) fn store_config(&self, group: &str, scoped_id: &str, json: &str) -> Result<Vec<String>>;
pub(crate) fn reload(&self, scope: Reload) -> Result<ReloadOutcome>;
pub(crate) fn config_written(&self, group: &str, scoped_id: &str, cfg: &Value, changed: bool);
pub(crate) fn data_written(&self, group: &str, widget_id: &str, instance: Option<&str>, data: &Value);
pub(crate) fn trace(&self) -> &TraceStore;
pub(crate) fn now_ms(&self) -> u64; // the Clock
```

Mobile `store_config` is the native `setWidgetConfig` (Android image preprocessing + Glance
sync) and **returns its error** (structure #15): no fallback to `set_items`, no `ok: true` trace.
Desktop `store_config` = `write_delta`. `config_written` holds the legitimate platform effects:
desktop `widget-config-push`, `source_config_changed`, Board card; mobile preview publishing.

### 3. Core types and signatures

```rust
// clock.rs
pub trait Clock: Send + Sync + 'static {
    fn now_ms(&self) -> u64;
    /// Interim only (K1→K7): blocks a not-yet-converted thread; virtual: until advanced.
    fn sleep(&self, d: Duration);
}
pub struct SystemClock;
// test_support: VirtualClock (moved from tests/it/common/island.rs) + the fake cursor.

// schedule.rs
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub(crate) enum JobKey {
    Fetch(String, String, Option<String>), // group, widget, instance
    BoardCard(String), PollSource(String), SavePositions,
    DismissActivity(String), Hover, TapPoll, GateFallback,
}
pub(crate) type Job<R> = Box<dyn FnOnce(&AppHandle<R>) + Send>;
impl<R: Runtime> Scheduler<R> {
    pub fn new(clock: Arc<dyn Clock>, mode: Mode) -> Self; // Mode::Thread (one thread) | Mode::Manual (tests)
    pub fn at(&self, key: JobKey, due_ms: u64, job: Job<R>); // replaces a pending job of the same key
    pub fn after(&self, key: JobKey, d: Duration, job: Job<R>);
    pub fn cancel(&self, key: &JobKey);
    pub fn pending(&self) -> Vec<(JobKey, u64)>;            // tests: "one Board timer, not three"
    pub fn run_due(&self, app: &AppHandle<R>) -> usize;     // runs every due job, no lock held while running
    pub fn stop(&self);
}
```

Jobs never block on IO: a fetch job starts the request with `tauri::async_runtime::spawn_blocking`
and the completion calls back into the owner. Repeating work (tap poll every `ACTION_TICK`, hover
every `HOVER_TICK` while the island polls) reschedules itself. Store meta timestamps
(`__meta_updated_at__`) stay on wall time (`store::now_ms`): they are compared across processes.
Everything else in the plugin reads `Widget::now_ms()`.

```rust
// outbox.rs
pub(crate) struct Outgoing { pub event: &'static str, pub payload: Value }
impl Outbox {
    /// Queue `items`; if no one is draining, drain: pop one, emit with no lock held, repeat;
    /// after clearing `draining`, check the queue again. A send from inside an emit (a Rust
    /// listener) only queues: same order, no re-entry, no deadlock.
    pub fn send<R: Runtime>(&self, app: &AppHandle<R>, items: impl IntoIterator<Item = Outgoing>);
}

// store.rs
#[derive(Clone, Copy, PartialEq, Eq, Default)] pub struct StreamSet(u8);
pub fn take_open(queue: Vec<WidgetActionEnvelope>, open: StreamSet) -> (Vec<WidgetActionEnvelope>, Vec<WidgetActionEnvelope>);
pub fn outgoing(env: &WidgetActionEnvelope) -> Outgoing; // the one classifier: $state → widget-state-changed, else widget-action
pub(crate) struct ListenerGate { pages: Mutex<Pages>, fallback_ms: u64 }
impl ListenerGate {
    pub fn new(now_ms: u64, fallback_ms: u64) -> Self;
    pub fn page_started(&self, webview: &str, now_ms: u64); // load or reload: that page's streams close
    pub fn page_gone(&self, webview: &str);
    pub fn open_stream(&self, webview: &str, s: Stream);
    pub fn open_streams(&self, now_ms: u64) -> StreamSet;   // union over pages; per page: opened bits, or all after fallback_ms since its start
    pub fn next_fallback_ms(&self, now_ms: u64) -> Option<u64>; // → JobKey::GateFallback
}

// lifecycle.rs
impl Tracker {
    /// Diff `current` against the ack of `group`, ack it, return the events. Emits nothing.
    pub fn sync(&self, group: &str, current: Vec<ActiveWidget>) -> Result<Vec<LifecycleEvent>>;
}

// desktop/window.rs
pub(crate) struct Windows { open: Mutex<HashMap<String, OpenWindow>> }
pub(crate) struct OpenWindow { pub group: String, pub placement: ActiveWidget }
impl Windows { fn insert(&self, label: &str, w: OpenWindow); fn remove(&self, label: &str); fn live(&self, group: &str) -> Vec<ActiveWidget>; }
pub(crate) fn monitor_query<R: Runtime, T>(f: impl FnOnce() -> tauri::Result<T>) -> Option<T>; // MockRuntime → None without calling

// desktop/fetch.rs
fn store_fetched(&self, key: &Key, gen: u64, text: Option<String>); // writes only if slots[key].gen == gen, check + write under `slots`

// desktop/activity.rs
pub(crate) enum Surface { Island, Window, Notification }
pub(crate) struct Running { pub group: String, pub seq: u64, pub last_ts: Option<u64>, pub surface: Surface, pub request: ActivityContent /* unresolved */ }
impl Activities {
    fn start(&self, content: ActivityContent, group: &str, surface: Surface) -> u64;          // seq; a restart gets a new seq
    fn update(&self, content: ActivityContent) -> Result<Option<Running>>;                    // Err: not running; None: older timestamp, dropped
    fn end(&self, id: &str) -> Option<Running>;
    fn is_current(&self, id: &str, seq: u64) -> bool;                                         // delayed dismiss checks this
    fn island(&self) -> Vec<Running>;                                                         // newest first
}

// models/activity.rs
pub fn resolve_activity_with(content: ActivityContent, lookup: impl Fn(&str) -> Option<String>, ctx: &ResolveContext) -> Result<ActivityContent>;
#[deprecated(note = "use resolve_activity_with: without a context, time / locale / env resolve empty")]
pub fn resolve_activity(content: ActivityContent, lookup: impl Fn(&str) -> Option<String>) -> Result<ActivityContent>;

// write.rs
pub(crate) fn set_widget_config<R: Runtime>(w: &Widget<R>, req: ConfigWrite<'_>) -> Result<ApplyOutcome>;
pub(crate) fn set_widget_data<R: Runtime>(w: &Widget<R>, group: &str, widget_id: &str, instance: Option<&str>, data: &Value, skip_reload: bool) -> Result<bool /* changed */>;
pub(crate) fn set_widget_instances<R: Runtime>(w: &Widget<R>, group: &str, widget_id: &str, list: &[WidgetInstanceOption]) -> Result<bool>;
pub(crate) struct ConfigWrite<'a> { pub group: &'a str, pub scoped_id: &'a str, pub config: &'a WidgetConfig, pub sent: Option<&'a Value>, pub skip_reload: bool }

// desktop/store.rs, mobile/store.rs
pub(crate) enum Reload { All, Kind(String) }
// macOS: every reload is a job on the write queue after the pending writes; `reload_all_timelines`
// (command / Rust API) enqueues and waits for the queue to drain. One mechanism, not two.
// Mobile: the throttle (TAURI_WIDGET_MIN_RELOAD_SECS, default 0) applies here, to every reload.

// macos_transport.rs
pub(crate) enum Read { Missing, Map(DataMap), Unreadable(std::io::Error) }
// store_rmw: any hot transport Unreadable → Err(Io), nothing written; read_view: last good cache or Err.

// error.rs — unsafe impls deleted; kind() stays the one scheme ("<Kind>: msg" on the wire).
impl Error { pub(crate) fn from_native(msg: String) -> Self; } // parses the "<Kind>: " prefix of a native reject
```

TypeScript (guest-js), additive:

```ts
export interface WidgetTarget { group?: string; widgetId?: string; instance?: string }
export function setWidgetConfig(config: WidgetConfig, opts?: WidgetTarget & { skipReload?: boolean }): Promise<ApplyOutcome>;
/** @deprecated pass an options object */
export function setWidgetConfig(config: WidgetConfig, group?: string, widgetId?: string, skipReload?: boolean, instance?: string): Promise<ApplyOutcome>;
// same pattern (second argument: object → options, string/undefined → old positional) for every
// positional function in the structure #13 row; handlers keep the first argument: onX(handler, opts?).
export type WidgetErrorKind = "Unsupported" | "Invalid" | "UnknownControl" | "ControlShapeChanged" | "Error"; // generated
export function widgetErrorKind(e: unknown): WidgetErrorKind | null;
export type SourceStatus = "started" | "not-due" | "throttled" | "no-source" | "secret-missing" | "secret-host-not-allowed" | "fetch-failed"; // generated: an event status, not an error
```

`widget-src/activity.ts` (new): `resolveActivity(request, template, ctx)`, the TS port of
`resolve_activity_with`, so the island page resolves at render time with `env`, time and locale.

### 4. Flows

**write → store → reload → render**

1. `commands/store.rs::set_widget_config` (async) receives the config as `Value`, parses it into
   `WidgetConfig`, and calls `write::set_widget_config(w, ConfigWrite { sent: Some(&value), .. })`.
2. `write.rs`: check secret refs → normalize for the platform → fill remote images from the
   cache → serialize. A remote image not cached is not fetched here: the config is stored
   without it and a scheduler job (`JobKey::ImageFetch(url)`, one per URL) fetches it on a
   blocking task, then applies the widget's config again through the same core, only while
   the widget's applied hash is still the one stored without the image.
   `ignored` = JSON pointers that are in `sent` but not in the typed value, logged once
   ([decision 6](#6-decisions-on-the-open-questions)). If the bytes are unchanged:
   `config_written(changed=false)` and the outcome is `Skipped`. Otherwise
   `store_config` → `config_written(changed=true)` → `reload(All)` unless `skip_reload` → trace.
3. Desktop `store_config` = `write_delta` = 0011 I1 (lock → freshest → delta → atomic write;
   macOS through the write queue). `config_written` emits `widget-config-push` after the write
   (I7), and the window renderer resolves at render time (0001).

**tap → gate → listener**

1. A tap lands in `pending_actions` (extension / provider / receiver), under the store lock.
2. The poll: `JobKey::TapPoll` (desktop), `RunEvent::Ready/Resumed` + `GateFallback` (mobile), or
   the `poll_pending_actions` command. It computes `open = gate.open_streams(now)` and takes **only
   envelopes of open streams** under the store lock: desktop `take_open`; native
   `pollPendingActions({group, streams})` with the same rule in Swift/Kotlin. The rest stays
   persisted in the queue; Rust holds nothing.
3. `outbox.send(taken.map(outgoing))`. The command returns taps instead when the caller asked for
   `action`.
4. A page reload (`on_page_load Started` of a webview the plugin did not open) closes that page's
   streams. They reopen at the new page's first poll, or `fallback_ms` after the reload for
   `listen`-only apps.

**fetch → generation → store**

`shown(label)` after a successful window build only. `fetch(key)`: `due` → `gen += 1` → IO on a
blocking task → `store_fetched(key, gen, text)`. Under `slots`: stale `gen` → dropped. Otherwise
`write_delta(fetched:…)` and the `fetched` push. Then `sched.at(Fetch(key), now + refresh)`.
`hidden(last label)` → `cancel(Fetch(key))`. A failed build never calls `shown`.

**activity start / update / end (desktop)**

- start: `Activities::start` (seq) → store `config:activity.<id>` = the template layout
  *unresolved* when `template` is set (else the effective layout), `data:activity.<id>` =
  `content.data`, `stale:` → surface. Island: `island_refresh` sends `Activities::island()`
  (request plus raw template) and the page calls `resolveActivity` with `env`. Window: the normal
  widget renderer resolves the stored template with `env`. Notification: Rust
  `resolve_activity_with(ctx = now/locale/env of the host)` at send time. This is documented:
  a notification cannot re-render.
- update: `Activities::update` (out-of-order → `false`) → the same store writes → surface refresh.
- end: `Activities::end`. With no delay: the surface closes and the store keys `config:`, `data:`,
  `stale:` of `activity.<id>` are deleted (one delta). With a delay:
  `sched.after(DismissActivity(id), ms)`, and the job acts only when `is_current(id, seq)` is false.

**lifecycle events**

A window opens or closes, a Board changes, a receipt arrives, or a page adds a listener →
`sync_lifecycle(group)`. If no listener: 0. Otherwise `current = windows.live(group)` (or native
`getActiveWidgets`), computed with **no lock held** → `tracker.sync(group, current)` (lock: diff,
ack, release) → `outbox.send(events)`. A listener that syncs again from inside the emit only
queues.

### 5. What gets deleted

- `transport=auto`: `probe_once`, `probe_among`, the `Auto` handling in `resolve_driver` /
  `build_driver`, the `auto` schema value, its docs and its tests. Config `"auto"` still parses:
  it is read as no value, with a deprecation warning.
- `TransportKind` `#[default]` moves to `WidgetContainer`, which `effective_transport_with` uses
  when nothing is set. One source, no lie.
- `mobile::Widget.held`; `fallback_drain_scheduled`; both `std::thread::spawn` sleepers in
  mobile.
- Threads: Board sleeper (`desktop.rs:1216-1248`), fetch wake thread, sources poll thread,
  position-save debounce thread, tap `Poller` enum and thread, hover poller thread, delayed-dismiss
  thread → all become scheduler jobs. `board_timers`, `sources` maps go.
- `island::TestHost`, `pause`, `bg_pause`, `gate_now`, `clock_ms`, `Widget::set_test_host`
  → `Clock` (+ cursor in `test_support`). `Clock::sleep` itself is removed in K7 once nothing
  calls it.
- The direct `reload_all_timelines_now` path outside the write queue.
- `set_widget_data` in `desktop/sources.rs` (Rust API delegates to `write.rs`).
- Desktop and mobile `set_widget_config` bodies (both delegate to `write.rs`).
- Envelope loops in `commands.rs`, `mobile.rs`, `desktop.rs` → `store::outgoing`.
- `catch_unwind` in `monitor_query` (MockRuntime → `None` by type).
- Test-only helpers in `src/` (structure #8): the extension-imitating file helpers move to
  `tests/it/common/macos.rs` (plain `fs` + `serde_json`). `FakeTransport`, `poll_once`,
  `expire_sweeps`, clock install and `run_due` move to `test_support` (feature `test-support`,
  turned on for tests by a self dev-dependency
  `tauri-plugin-widgets = { path = ".", features = ["test-support"] }`).
  `poller_running` is replaced by `sched.pending()`.
- Dead code: `macos_transport::{harvest_pending_actions, harvest_pending_in, max_nonce_across}`,
  `config::env_transport_override`, `windows::workerw::{find_workerw, attach_to_workerw}`,
  `surfaces::control_widget_id`, `store::{pending_minus_drained, map_has_config}`,
  `trace::ensure_flush_thread`, `transport::pick_freshest_maps`,
  `models::{with_medium, with_large}` (when only tests call them: inline in the tests).
- Generated: `WireTypes.kt` and its generator, the unused Swift enums `TauriQuickActionField` and
  `TauriControlsManifestField`. `check:codegen` gains `Surfaces.kt` and the new limits files.
- `unsafe impl Send/Sync for Error`.
- `store::ListenerGate::{open, is_open, stream_open, any_open, remaining_ms}` (replaced by
  `open_streams` / `next_fallback_ms`).
- ADR clutter: the chunk tables in 0008 (`## Ownership`) and 0011 (`## Chunks and order`)
  become one line: "Implemented; see git history".

### 6. Decisions on the open questions

- **Known elements and unknown fields:** they are dropped at the store gate, and the drop is
  reported. Renderers ship with the plugin version that stored the config, so a field the typed
  model does not know is a typo or a newer-version field that no renderer of this build can draw.
  Storing it would only hide that. `ApplyOutcome` gains
  `ignored: Vec<String>` (JSON pointers, `#[serde(default, skip_serializing_if = "Vec::is_empty")]`),
  plus one `log::warn!`. Unknown *elements* stay stored as sent (fix-contract). Additive change.
- **Mobile throttle:** the code is right and the docs are fixed to match: env-only knob, default 0,
  applied in the one reload path, so it now covers explicit `reloadAllTimelines` too. No new
  config field.
- **Error kinds:** one scheme, `Error::kind()`, carried as the `"<Kind>: "` wire prefix (unchanged
  on the wire). Native rejects are parsed into the same variants (`from_native`). The source
  fetch statuses are not errors. They stay kebab-case event values, as the generated `SourceStatus`.
- **Limits:** `src/limits.rs` is the one source. `gen_ts` writes `guest-js/generated/limits.ts`,
  `gen_native` writes `swift/.../Generated/Limits.swift` and `android/.../render/WireLimits.kt`.
  The ports use these values, and `check:codegen` diffs them. The C# templates hold no copies.
- **`widget_action` with an invalid group:** it returns `Invalid` instead of emitting `group: ""`.
  This changes behaviour, and that is the fix.
- **Sync → async:** all 18 commands become `async`. Calls that must run on the main thread
  (Dock menu, jump list, AppKit) go through the existing `on_main`.
- **Lifecycle ordering:** `Outbox` keeps events in send order across threads and re-entry. There is
  no dedicated thread: whoever sends drains.
- **`store` module items** used only inside the crate (`ListenerGate`) become `pub(crate)`. They
  were never documented API.

## Test strategy

Per `TESTING.md`: model / story / corpus under `tests/it`, no sleeps, fake clock and servers.
**Red before green:** each bug's step is committed first. The chunk log shows it failing on the
chunk's base (`target/logs/k<N>-red.log`), then the fix commit turns it green. A deadlock fails
by the nextest hang bound. The table names the test that is red first.

| Change | Test (kind) | Red-before step |
| --- | --- | --- |
| core 1 lifecycle re-entry | `story_widget_lifecycle` (story) | Given a Rust `app.listen("widget-lifecycle")` handler that calls `sync_widget_lifecycle`; When a window opens; Then the call returns and `added` arrives once |
| core 2 group | `story_window_lifecycle` | windows in groups A and B; `getActiveWidgets(A)` lists only A's; A's listener gets no B event |
| core 3 generation | `story_source_fetch` | the fake server holds response 1 until request 2 is answered; the stored `fetched:` and the last push are response 2 |
| core 4 macOS unreadable | `story_store_unreadable` (macOS) | corrupt the App Group file; `set_widget_state` → `Io`, file bytes unchanged; repair → the next write succeeds with every old key |
| core 5 failed build | `story_window_lifecycle` | bad label → error; `advance(refresh)` → fake server request log empty, `sched.pending()` has no `Fetch` |
| core 6 native take-by-stream | `corpus_pending` (Rust) + `CorpusPending` (Swift, Kotlin) over `tests/fixtures/pending/*.json` | queue `[tap, $state]`, open `{action}` → taken `[tap]`, kept `[$state]` in all three ports |
| core 7 async | `corpus_commands` | scans `src/commands/*.rs`: every `#[tauri::command]` is `async` |
| core 8 reload gate | `story_page_reload` | gate open → page reload → tap queued → no `widget-action` until the new page polls; listen-only page: after `advance(fallback)` |
| core 10 errors | `model_ipc` (kinds compared), `tests/unit/story_api_options.test.ts` (`widgetErrorKind`) | — (no behaviour bug; removal is compile-checked) |
| core 11 controls RMW | `story_quick_actions` (controls part) | unparsable controls key → `set_controls` errors, key untouched; two threads (`set_controls` ×200, extension-style locked writer ×200) → all keys present |
| contract 2 activity env | `story_activity_template_env` + `tests/fixtures/activity-template/*` run by Rust and `tests/unit/corpus_activity_template.test.ts` | template with `{{env.isStale}}` / time: the island resolves differently after `advance` with no `updateActivity` |
| structure 4 store keys after end | `story_island_lifecycle` | after `end`, `config:/data:/stale:activity.<id>` are gone |
| desktop 5 / structure 11 scheduler | `story_scheduler` (+ Windows `story_board` step) | 3 Board rebuilds → one `BoardCard` job pending; 3 refetches → one `Fetch` job |
| structure 1/2 auto, default | `story_transports`, `story_plugin_config` | `"auto"` → warning, effective transport, no `__probe__` key in any map; `TransportKind::default()` == effective with nothing set |
| structure 3 one reload | `story_macos_store` | `setWidgetConfig` then `reloadAllTimelines`: the reload happens after the file has the config (reload log order) |
| structure 5/6 one write core | `story_config_pipeline` | the Rust API and the command give the same store, events and `ApplyOutcome` for the same input (unchanged data → no write) |
| structure 15 mobile error | compile (`mobile-targets`) + device check | — (Rust mobile paths cannot run under MockRuntime; the shared logic is covered on desktop) |
| structure 16 group | `story_taps` | `widget_action` with group `"bad group!"` → `Invalid`, no event |
| limits | `corpus_limits` + `check:codegen` | Rust consts == generated TS / Swift / Kotlin values |
| unknown fields | `story_config_pipeline` | `{type:"text", content, fontSizee: 3}` → stored without it, `ignored == ["/small/fontSizee"]` |
| mock noise | `story_window_lifecycle` | the test panic hook counts 0 panics across window create |
| TS options | `tests/unit/story_api_options.test.ts` | each converted function: options form and deprecated positional form send identical IPC args |

After K7, `model_ipc` generates the new actions: `ReloadPage(webview)`,
`FetchCompletes(out_of_order)`, `CreateWindow(bad_label)`, `EndActivity(delay)` + `Advance`,
and `ListenerReenters`. The model predicts the gate per page, the stored `fetched:` and the
pending jobs. Mutators run locally afterwards, one at a time (0006).

## Migration and deprecation

- TS: every positional function keeps working. Its old overload is `@deprecated` and the docs
  show the options form. No removal before the next major.
- Rust: `resolve_activity` is `#[deprecated]` in favour of `resolve_activity_with`. `Widget`
  methods keep their signatures. `set_widget_data` (Rust API) still returns `changed`; the
  command still returns `true`.
- Config: `transport: "auto"` is accepted with a warning and means "no value".
  `TransportKind::default()` now names the real default.
- `ApplyOutcome.ignored` is new and optional. Error wire text is unchanged.
- Behaviour changes (bug fixes): `widget_action` with a bad group errors. The mobile native config
  write error now reaches JS. A stale fetch no longer overwrites. A desktop activity's store keys
  go at `end`. Desktop template activities re-resolve on `env` changes (window, island; not
  notifications). After a page reload, taps wait for the new page.
- `Error` no longer claims `Send/Sync` unsafely. It is still `Send + Sync`, by its fields.
- 0003 → `Superseded by 0008` (host fetch, secrets). 0005 → `Superseded by 0011 and 0012`
  (per-stream gate, per-page gate). 0011 gains one line under I8: "the poller thread is a
  scheduler job, see 0012". README index updated.

## Chunk plan

One chunk = one agent, one branch off the previous serial chunk's tip, merged by MERGE.
**No two parallel chunks touch the same file.** Logs go to `target/logs/k<N>-*.log`, in full.
Every chunk is done only when its verify commands pass; the regression steps listed above for
it are red-before (logged) and green after.

Common verify (every chunk; mobile-target checks only where the chunk touches `mobile/` or shared code):

```sh
cargo clippy --all-targets --all-features -- -D warnings > target/logs/k<N>-clippy.log 2>&1
cargo check --target aarch64-apple-ios > target/logs/k<N>-ios.log 2>&1
cargo check --target aarch64-linux-android > target/logs/k<N>-android.log 2>&1
bash scripts/sh/require-tests.sh cargo test --all-features --test it -- <chunk's filters> > target/logs/k<N>-it.log 2>&1
```

### K0: owners skeleton (serial, first). No behaviour change.

- Split `src/desktop.rs` → `desktop.rs` (struct, `init`, small commands) + `desktop/{store,write,activity,delivery,board}.rs`;
  `src/mobile.rs` → `mobile/{mod,store,write,delivery}.rs`; `src/commands.rs` → `commands/{mod,store,activity,delivery,surfaces,windows}.rs`
  (grouping as in the module map; `lib.rs` handler paths follow).
- Regroup `Widget` fields into the owner structs of §1, contents unchanged, each with a
  constructor so `init` never changes again for them (the transport driver choice moves into
  `store::Store::open`).
- Move `TestHost`, `pause`, `ACTION_TICK`, `HOVER_TICK` from `island.rs` to `src/clock.rs`.
- Stubs: `src/{schedule,outbox,write,limits}.rs`, `src/test_support/{mod,store}.rs`, the
  `test-support` feature + self dev-dependency in `Cargo.toml`, and empty test modules in
  `tests/it/main.rs`: `story_scheduler`, `story_page_reload`, `corpus_pending`,
  `story_activity_template_env`, `story_store_unreadable`, `corpus_limits`, `corpus_commands`.
- Port-surface methods (§2) added with today's behaviour (`reload` wraps the current two
  paths), so K4 and K5 can work in parallel.
- Files: `src/{desktop.rs, desktop/*.rs (new ones), mobile.rs→mobile/, commands.rs→commands/, lib.rs, clock.rs, schedule.rs, outbox.rs, write.rs, limits.rs, test_support/**, desktop/island.rs (moves only)}`, `Cargo.toml`, `tests/it/main.rs`, `tests/it/common/island.rs` (import paths).
- Done: same test count passes as on `add1163` (`cargo test --all-features > target/logs/k0-all.log`, compare counts with the base log). Mobile checks pass.

### K1: clock, scheduler, windows, fetch (serial, after K0)

- `Clock`, `SystemClock`, `Scheduler` (Thread and Manual modes); `test_support::{init_for_test, advance, run_due, pending}`; `VirtualClock` + cursor moved from `tests/it/common/island.rs` to `test_support` (`common/island.rs` keeps the helper names that stories call).
- Scheduler jobs for the Board timer, fetch wake, sources poll and position debounce; `Clock` read by fetch `due` and receipts age.
- core 2, core 3, core 5, MockRuntime noise. Commands in `commands/windows.rs` → async.
- Files: `src/{clock.rs, schedule.rs, test_support/mod.rs, lib.rs, desktop.rs (init wiring, on_exit), desktop/{window,fetch,board,placement,sources}.rs, linux/mod.rs, commands/windows.rs}`, `tests/it/common/{island.rs, mod.rs}`, `tests/it/{story_window_lifecycle, story_source_fetch, story_scheduler}.rs`, plus mechanical import edits in `tests/it/story_island*.rs`.
- Done: the K1 steps red→green; `-- story_window_lifecycle:: story_source_fetch:: story_scheduler:: story_island`.

### Parallel group, after K1: K2, K3, K4, K5, K6

**K2: delivery and lifecycle**

- `Outbox`; `Tracker::sync` returns events; per-page `ListenerGate`; `take_open` / `outgoing`;
  tap poll and gate fallback as scheduler jobs (desktop and mobile); native take-by-stream;
  `held` deleted; `widget_action` group check; delivery commands async.
- Files: `src/{outbox.rs, lifecycle.rs, store.rs, lib.rs (on_page_load and mobile on_event blocks only), desktop/delivery.rs, mobile/delivery.rs, commands/delivery.rs}`,
  `ios/Sources/WidgetPlugin.swift` (`pollPendingActions` only), `swift/Sources/TauriWidgets/PendingQueue.swift` (new), `swift/Tests/TauriWidgetsTests/CorpusPending.swift` (new),
  `android/src/main/java/{WidgetBridgePlugin.kt (poll only), WidgetStoreKeys.kt (takePending)}`, `android/src/test/java/git/s00d/widgets/CorpusPending.kt` (new),
  `tests/fixtures/pending/**` (new), `tests/it/{story_widget_lifecycle, story_taps, story_page_reload, corpus_pending}.rs`.
- Verify: common + `-- story_widget_lifecycle:: story_taps:: story_page_reload:: corpus_pending::`;
  `cd swift && bash ../scripts/sh/require-tests.sh swift test --filter CorpusPending > ../target/logs/k2-swift.log 2>&1`;
  `bash scripts/sh/android-gradle.sh :testDebugUnitTest --tests '*CorpusPending*' > target/logs/k2-kotlin.log 2>&1`.

**K3: activities**

- `Activities` owner (one map), `Island` presentation only, `Notifier` handles only; template
  stored unresolved; `resolve_activity_with`; island page `resolveActivity`; store keys deleted
  at `end`; hover and delayed dismiss as scheduler jobs; activity commands async.
- Files: `src/{desktop/activity.rs, desktop/island.rs, desktop/notify.rs, models/activity.rs, commands/activity.rs}`, `widget-src/{island.ts, activity.ts (new)}`,
  `tests/fixtures/activity-template/**` (new), `tests/unit/corpus_activity_template.test.ts` (new),
  `tests/it/{story_island, story_island_lifecycle, story_activity_small, story_activity_template_env, model_activity}.rs`.
- Does **not** rebuild `widget.html` (K7 does, once).
- Verify: common + `-- story_island story_activity model_activity::`; `pnpm vitest run tests/unit/corpus_activity_template.test.ts > node_modules/.cache/logs/k3-vitest.log 2>&1`; `pnpm typecheck:widget`.

**K4: store layer**

- macOS `Read` tri-state, no write over an unreadable transport; `transport=auto` deleted; real
  default; one reload path (macOS queue, mobile throttle in `reload`); `set_controls` through
  `update_items`; test helpers out (`tests/it/common/macos.rs`, `test_support/store.rs`);
  surfaces commands async; throttle and transport docs.
- Files: `src/{macos_transport.rs, transport.rs, config.rs, surfaces.rs, desktop/store.rs, mobile/store.rs, commands/surfaces.rs, test_support/store.rs}`,
  `schemas/plugin-config.v1.json` + `docs/public/schemas/plugin-config.v1.json` (regenerated by `gen_schema`),
  `docs/content/3.api/{5.plugin-config,7.env}.md`, `docs/content/1.guide/07.doctor.md`, `docs/content/2.features/07.widget-updater.md`, `docs/content/1.guide/12.setup/{3.ios,4.macos}.md`,
  `tests/it/common/macos.rs` (new; one `mod macos;` line in `tests/it/common/mod.rs`, the only shared-file edit, agreed with nobody else in the group),
  `tests/it/{story_transports, story_plugin_config, story_macos_store, story_store_unreadable, story_quick_actions, model_store}.rs`.
- Verify: common + `-- story_transports:: story_plugin_config:: story_macos_store:: story_store_unreadable:: story_quick_actions:: model_store::`; `pnpm test:macos:transports > node_modules/.cache/logs/k4-transports.log 2>&1`.

**K5: shared write core**

- `write.rs` with `set_widget_config`, `set_widget_data`, `set_widget_instances` over the port
  surface; desktop and mobile bodies delegate; `sources.rs` `set_widget_data` delegates; mobile
  `store_config` returns its error; `ApplyOutcome.ignored`; config command takes `Value`; store
  commands async.
- Files: `src/{write.rs, apply.rs, desktop/write.rs, desktop/sources.rs, mobile/write.rs, commands/store.rs}`, `tests/it/{story_config_pipeline, story_config_file, model_state}.rs`.
- Verify: common (incl. both mobile targets) + `-- story_config_pipeline:: story_config_file:: model_state::`.

**K6: TS API, error kinds, limits codegen**

- Options overloads for the structure #13 list; `widgetErrorKind`; generated `WidgetErrorKind`,
  `SourceStatus`, limits (TS / Swift / Kotlin); ports read the generated limits; `Error` unsafe
  impls deleted + `from_native`; `WireTypes.kt` and the unused Swift enums gone; `check:codegen`
  list; the `updater.ts` throttle comment fixed.
- Files: `guest-js/{index.ts, api/**}`, `src/{error.rs, limits.rs, codegen.rs, codegen/**, bin/gen_ts.rs, bin/gen_native.rs}`, `guest-js/generated/**`, `swift/Sources/TauriWidgets/Generated/**`,
  `android/src/main/java/render/{WireFields,Surfaces,WireLimits (new),WireTypes (delete)}.kt`, `package.json` (`check:codegen` line),
  `widget-src/resolve.ts`, `swift/Sources/TauriWidgets/{Resolve,LiveActivity}.swift`, `android/src/main/java/{Resolve,ActivityNotifications}.kt`, `src-cli/lib/controls.ts`,
  `docs/content/3.api/{1.js,2.reference}.md`, `tests/unit/story_api_options.test.ts` (new), `tests/it/corpus_limits.rs`.
- Verify: `pnpm check:codegen > node_modules/.cache/logs/k6-codegen.log 2>&1`; `pnpm vitest run tests/unit/story_api_options.test.ts`; `pnpm typecheck`; `cd swift && swift build`; `bash scripts/sh/android-gradle.sh :compileDebugKotlin`; common + `-- corpus_limits:: corpus_codegen::`.

### K7: cleanup, model, ADR status (serial, last)

- Dead-code list (§5); `Clock::sleep` removed; Rust limit consts re-exported from `limits.rs` in
  `resolve.rs`, `models/activity.rs`, `images.rs`, `image_prefetch.rs`, `secrets.rs`,
  `models/surfaces.rs`, `write.rs`; the native literals `ios/Sources/WidgetPlugin.swift:143` and
  `WidgetBridgePlugin.kt:172` use the generated limits; `surfaces.rs:643` uses `kind()`;
  regenerate TS types (`ApplyOutcome.ignored`); rebuild `widget.html`; `model_ipc` new actions;
  `corpus_commands`; ADR 0003 / 0005 / 0008 / 0011 edits + README; `TESTING.md` rows for the new
  tests; `.config/nextest.toml` leftovers; one `cargo fmt` commit.
- Verify: `pnpm test:rust > target/logs/k7-rust.log 2>&1`, `pnpm check:codegen`, `pnpm test:unit`,
  `pnpm test:swift`, `pnpm test:android`, `pnpm test:events`, `cargo fmt --all --check`, both
  mobile targets.

Order: **K0 → K1 → {K2 ‖ K3 ‖ K4 ‖ K5 ‖ K6} → K7.** The five parallel chunks share no file (the
only shared file, `tests/it/common/mod.rs`, gets one line, from K4 alone). After the group,
merge K2…K6 into one integration branch and run the K7 verify there, before K7 starts.

## Consequences

- One background thread per app (the scheduler) instead of up to N+6. Tests drive time only
  with `advance`, and no timer can outlive the app (`stop` on `Exit`).
- Each owner's file is the only place its lock appears. A deadlock now needs two owners nested,
  and the only nesting allowed is written down (`fetcher.slots → store lock`).
- The write path exists once. Platform differences are named methods of the port surface, not
  copied code.
- Costs: one more indirection for every event that goes through the outbox. Timers are
  scheduler-thread latency bound (≤ one job). The island page now resolves templates itself, so
  `widget-src` grows by one small port (with a shared corpus).
- Left out: decoder codegen for Swift/Kotlin, the renderer-decoder corpus, and the Swift
  `awaitHostAnswer` tick. They are separate work and do not touch these owners.

## Implementation notes

Deviations from the text above, each the smallest one that kept a chunk possible, with why.

### K0

- **Delivery state behind an owner of the delivery files.** The ADR deletes the tap `Poller`
  (desktop) and `held` / `fallback_drain_scheduled` (mobile) in K2, but the fields sit in the
  `Widget` structs of `desktop.rs` and `mobile/mod.rs`, which K2 does not own. K0 puts them in
  `desktop::delivery::TapPoller` and `mobile::delivery::Delivery` (fields `poller`, `delivery`),
  so K2 empties those structs inside its own files.
- **`desktop/window.rs` is edited in K0** (the `Windows` owner, and `create_widget_window` /
  `close_widget_window` / `live_widgets` moved there from `desktop.rs`). It is a K1 file, but K0
  and K1 are serial and done by one agent; no parallel chunk is affected.
- **Command grouping.** `commands/windows.rs`: `create_widget_window`, `close_widget_window`,
  `get_active_widgets`, `request_widget`, `set_register_widget`, `refresh_widget_source` (so the
  two sync ones, `request_widget` and `set_register_widget`, become async in K1).
  `commands/store.rs`: items, configs, data, state, instances, images, secrets, the two reload
  commands and `get_widget_push_token`. `commands/delivery.rs`: `widget_action`,
  `poll_pending_actions`, `sync_widget_lifecycle`, receipts, diagnostics, trace.
- **Tooling that read `src/commands.rs`** follows the split: `tests/unit/story_command_inventory.test.ts`
  and `docs/scripts/generate.mjs` read `src/commands/*.rs`; the `docs.yml` path filter and a
  `ci.yml` comment name the new paths. No behaviour change.
- **Mobile `read_view`** (port surface) returns `Unsupported`: the native store has no whole-map
  read today. K4 / K5 decide whether the shared write core needs one.
- **Small activity helpers** (`ACTIVITY_WINDOW_SIZE`, `activity_slot`, `activity_window_label`)
  stay in `desktop.rs` next to the URL helpers: one property test covers both and stays in
  `src` (private items), so the test count does not change.
- **`Store::open(cfg, paths)`** takes no app data dir: the non-macOS store path still comes from
  the app handle at each write, as before.

### K1

- **`Scheduler::start(app)` and `Scheduler::mode()`** are added to the §3 surface. Jobs take
  the `AppHandle`, which `new` does not have; `start` spawns the thread (Thread mode only) once
  the handle exists. `mode()` tells the interim tap poller whether it may join on exit.
- **`JobKey` is `pub`** (reachable only through the `#[doc(hidden)]` `test_support`), so
  `test_support::pending` returns `Vec<(JobKey, u64)>` and tests match on keys.
- **Time is passed in, not installed.** `clock::Time { clock, cursor, mode }`
  (`#[doc(hidden)] pub`) goes through `plugin()` into `desktop::init` / `mobile::init`; apps get
  `SystemClock` + Thread mode. Every test app is built with `test_support::init_for_test` on a
  `VirtualClock` + Manual mode, so `common::island::Clock::install` now returns a handle to the
  app's clock instead of installing one, and its `advance` also runs the jobs due.
  `VirtualClock` starts at the wall time of its creation (the old test host started at 0): the
  receipts age now reads the clock, and native receipts are stamped with wall time.
- **`Widget::cursor`** (desktop): the island hover's cursor seam sits next to `clock`, taken
  from `Time`; `None` reads the runtime's cursor.
- **The `sources` generation map stays.** Listen sources still own a thread (they block on
  the caller's iterator); poll sources are `JobKey::PollSource` jobs and the map is their
  liveness check. Unregistering or replacing a source cancels its job.
- **Interim threads on `Clock::sleep`** (removed in K2 / K3 / K7 as planned): the tap poller,
  the island hover and the delayed dismissal. The tap poller is joined on exit only in Thread
  mode (on a virtual clock it stays parked until time moves, as before).
- **Position save** is a real debounce (`JobKey::SavePositions`, one pending save); a save
  still pending at exit is done in `on_exit` before `sched.stop()`.
- **Mechanical edits outside the K1 file list**: `desktop/{activity,delivery,island,write}.rs`
  and `mobile/{mod,write,delivery}.rs` only swap `test_host` / `gate_now` / `bg_pause` /
  `store::now_ms` for `Widget::clock` / `now_ms()`, and both `Widget`s gain `clock`, `sched`,
  `outbox`. Nothing else in K2–K5 files changed.
- **core 3**: the generation check and the `fetched:` write run under the `slots` lock (lock
  order `slots` → store). A response of a placement nobody shows any more is dropped as well.
  On macOS `set_items` still emits `widget-update` under that lock until K2's outbox.
- **core 2 test**: an Apple app's commands accept one group, so the group-B window is opened
  and listed through the Rust API (`Widget::create_widget_window` / `get_active_widgets`).
- **core 5 test**: besides `advance(refresh)` → no request and no `Fetch` job, the source names
  a missing secret; the old code pushed `sourceError: secret-missing` from inside the failing
  call, which makes the red step synchronous rather than a race with a background fetch.
- **MockRuntime noise**: `window::monitor_query::<R, _>` and `linux::native::<R, _, _>` skip the
  query when `R` is `MockRuntime` (type name), no `catch_unwind`. The Linux path is not compiled
  on the macOS host; Windows is checked as a library (`--features taskbar,notify,workerw`), so
  the Windows-only `story_scheduler` Board step has not run.

### K2

- **iOS take-by-stream lives in the iOS plugin, not in TauriWidgets.** `ios/Package.swift` does
  not depend on the `swift/` package (and the widget extension only appends to the queue), so a
  `swift/Sources/TauriWidgets/PendingQueue.swift` would have no user. The rule is
  `ios/Sources/PendingQueue.swift`, its corpus test `ios/Tests/PluginTests/CorpusPending.swift`
  (iOS Simulator, `xcodebuild test -scheme tauri-plugin-widgets`), not `swift test`.
- **iOS in-app inbox joins the queue.** Quick actions / open-app control taps
  (`AppActionInbox`) are appended to the App Group queue at `pollPendingActions` and taken by
  the same rule, so they wait for their stream like widget taps instead of being handed over
  whole.
- **`Outbox::hold(app, f)`** (added to the §3 surface): sends from this thread inside `f` only
  queue and are drained after `f` returns. Needed where the lock must stay held across the
  send: `desktop/fetch.rs::store_fetched` (generation check + write under `slots`). Without it
  the sender drains, i.e. emits, under `slots` (the K1 macOS note). Red:
  `target/logs/k2-red-fetch.log` (story run against the base `fetch.rs`).
- **Edits outside the K2 file list** (mechanical): `desktop/fetch.rs` (the `hold` above),
  `desktop/store.rs` (the two `widget-update` emits → outbox; its `widget-reload` emits are
  K4's and stay), `desktop.rs` / `mobile/mod.rs` (`outbox` doc, `#[allow(dead_code)]` gone;
  mobile `delivery` field removed with `Delivery`), `schedule.rs` (`Scheduler::mode()` deleted:
  only the tap poller's exit join used it), `lib.rs` desktop `on_event` (`Destroyed` →
  `webview_destroyed`, the gate's `page_gone`), `tests/it/model_ipc.rs` (the pure gate test
  rewritten for the new gate API), `tests/it/story_source_fetch.rs` (one story),
  `tests/it/common/island.rs` (below).
- **`wait_park(_, ACTION_TICK)` returns at once** (`tests/it/common/island.rs`). The tap poll is
  a `TapPoll` job, nothing parks for `ACTION_TICK`, and `advance` returns after the job ran.
  K7 dropped those calls, the shim and the park log.
- **`ListenerGate` stays `pub` + `#[doc(hidden)]`** (not `pub(crate)`): `model_ipc` tests it as
  a pure value. Its old methods (`open`, `is_open`, `stream_open`, `any_open`, `remaining_ms`,
  `started_ms`) are gone. `StreamSet`, `Stream::{name, parse}`, `take_open` are `pub`;
  `outgoing` is `pub(crate)` (returns the crate-private `Outgoing`).
- **Gate pages.** A page the plugin opened (its URL is the `widgetview` origin: widget windows,
  the island) does not count. A page not seen starting (MockRuntime loads no page) counts from
  the app's start. With no page known, the app's start is the one page. The Rust API
  (`mark_stream_ready` / `mark_listener_ready`) opens page `""`: a Rust listener does not go
  away with a reload.
- **`GateFallback` scheduling**: with the tap poll at start (macOS / Windows), at every page
  start, and whenever a poll finds the gate shut (Linux, `handle_args`); the job polls, then
  schedules the next fallback if one is ahead.
- **Kept for callers in other chunks' files**: `Widget::poll_once` (`#[doc(hidden)]`;
  `surfaces::handle_args` and K4 tests), `mark_listener_ready`, `forget_lifecycle_listeners`,
  `ensure_action_poller` / `stop_tap_poller` names (called from `desktop.rs`, `desktop/write.rs`).
  `poller_running` is deleted: `test_support::pending` shows the `TapPoll` job.
- **Page-reload hook seam**: `Widget::page_load_started(label, url)` (`#[doc(hidden)] pub`) is
  what `on_page_load(Started)` calls; MockRuntime fires no page loads, so the story calls it.
  The red step called the base hook's body (`forget_lifecycle_listeners`).
- **`widget_action`**: a group `resolve_group` refuses is `Invalid` (its message kept). No group
  still means the app's group.
- **Red steps**: core 1, core 8, structure 16 → `target/logs/k2-red.log`; core 6 → Kotlin bridge
  story `target/logs/k2-red-kotlin.log` (the base bridge rejects `streams`). The Rust corpus and
  the iOS `PendingQueue` are new functions (no red possible); core 7 (`corpus_commands`) came
  in K7 (red on the K0 base: `target/logs/k7-red-commands.log`).

### K3

- **`Running.ending` and `Activities::dismiss(id, seq)` instead of `is_current`.** A delayed
  end must leave the activity out of `list_activities` while the island still shows its
  final state, so the one map keeps the run with `ending: true`. The dismissal job calls
  `dismiss(id, seq)`, which removes only that ended run (a restart during the delay is a new
  run with a new `seq`, and `start` also cancels `JobKey::DismissActivity(id)`). The ADR's
  "acts only when `is_current(id, seq)` is false" would also fire for a restarted run.
- **`Activities` API** adds `surface(id)`, `focus(id)`, and `end(id, keep)` (keep = delayed).
  `start` replaces a running id in place (same `seq`); an ending or unknown id gets a new one.
- **Island presentation** keeps `expanded`, `polling` and the hover `outside` counter (it was
  a local of the hover thread; a job needs it between samples). `Island::view` /
  `layout` take the activities from `Activities::island()`.
- **Region defaults moved to the page.** The view now carries `request` (unresolved) and
  `template` (the stored JSON) per activity instead of Rust-built `regions`, `url`,
  `keyline`, `staleAt`; `widget-src/activity.ts` has `resolveActivity`, `effectiveLayout`
  and `regions`. Rust `island::regions` and its src test are deleted; the
  `tests/fixtures/activity-template/*.json` corpus (expected values generated from the Rust
  code before the deletion) checks content + layout in Rust and content + layout + regions
  in TS.
- **TS `resolveFields`.** `widget-src/resolve.ts` is K6's file, so `activity.ts` reaches the
  resolver through its exported `resolveConfig` (an element root as a `small` family; any
  other value wrapped as `{type: "_", v}`, which `walk`s it exactly). Kept in K7: the wrapper
  is exact and the shared corpus covers it.
- **Stored config of a templated activity** (`models::activity_config`): the template
  merged with the request *unresolved* (typed, so `when` / `bind` / `use` stay), its
  `effective_layout`, plus the template's `strings` / `templates` / `defaultLocale`. This
  also covers templates without a `layout` (the default layout keeps `{{…}}`). `data:` of
  `activity.<id>` holds the request's `data` (`""` without).
- **`models::activity_template`** (pub) reads and parses the stored template; desktop
  `start` / `update` read it first, so a missing template errors before any state change.
  `prepare_activity` no longer resolves on desktop.
- **Notification** resolves at send time with `now`, `fetch::host_locale()` (made
  `pub(super)`) and `env.isStale` from `staleAt`.
- **Hover job.** Rescheduled at the start of each sample; the island's close (no activity
  left) sets `polling = false` and cancels `JobKey::Hover`, so no timer outlives the island.
- `Notifier::has` deleted; `Toasts::has` is `#[cfg(test)]`.

Files touched outside the K3 list:

- `src/desktop/fetch.rs`: `host_locale` → `pub(super)` (one word).
- `tests/it/corpus_resolve.rs`: `resolve_activity` → `resolve_activity_with(…, &Default::default())`
  (the old one is `#[deprecated]`; clippy `-D warnings`).
- `tests/it/model_ipc.rs`: the model's stored title of a templated activity is now the
  unresolved `"Tpl {{data.name}}"`, and `end` drops the title (the layout key goes).

### K4

- **`Read` lives in `transport.rs`, `pub`.** `Transport` is a public trait; its new required
  method `read_checked(&self) -> Read` cannot return a `pub(crate)` type. `read()` stays as a
  provided method (`read_checked().map()`), used by the best-effort sibling paths (sweep,
  merge, clear) and the tests. `UserDefaults`: a suite value that does not parse is
  `Unreadable`; no suite value is `Missing`.
- **Reads over an unreadable transport.** `read_view` (every read: `get_items`, state
  defaults) falls back to the last map read whole per group (`Store::views`, macOS); writes
  never do. macOS `set_items` checks readability strictly before queueing (an unreadable
  store refuses the write at the command, not later in the writer thread). A queued write
  that finds the store unreadable in the writer is logged and dropped (`ponytail:` comment in
  `write_job`).
- **`FakeTransport` deleted, not moved.** Its only user was the `auto` probe test, deleted
  with the probe. `test_support/store.rs` holds `expire_sweeps` (was `Widget::expire_sweeps`);
  `Widget::store` is private to `desktop.rs`, so a `pub(crate) Widget::expire_sweeps` in
  `desktop/store.rs` backs it.
- **Extension-side file helpers.** `read_file_transports`, `get_config_freshest`,
  `put_config_in_map`, `enqueue_action_like_extension`, `poll_pending_actions_files`,
  `map_with_nonce`, `write_map_file`, `write_sandbox_map` are gone from `src`. Two of them were
  only tested by the test that used them (enqueue → the helper's own poll): that step is
  deleted. The rest is `tests/it/common/macos.rs` (plain `fs` + `serde_json`) plus the real
  transports. `read_map_file` is `pub(crate)`.
- **One reload path (macOS).** `PersistQueue` now holds writes per group *and* reloads; a
  reload runs only when no write is queued or in flight. `reload_all_timelines` /
  `reload_timelines` / `reload(scope)` push a reload and wait for the queue to drain; a queued
  `set_widget_config` reload (`queue_persist(.., reload = true)`) is the same job, not waited.
  Reloads queued together fold (all wins over kinds). `widget-reload` is emitted by the writer
  thread at the moment of the native call. Windows / Linux: direct, as before. A Rust
  `widget-reload` listener that reloads or flushes runs on the writer thread: there
  `wait_idle` does not wait (the reload only queues and runs next), else it would deadlock.
- **Mobile throttle** is in `mobile::store::reload_scope`, the one path for
  `reload_all_timelines`, `reload_timelines`, `reload(scope)` (the interim `throttled_reload`
  alias went in K7). It now covers kind reloads and the explicit command, reads the app clock, and claims the slot before the native call. A
  throttled explicit `reloadAllTimelines()` resolves `false`.
- **`set_controls`** desktop: one `update_items`; an unparsable stored value is an error
  (`Error` kind) and nothing is written. Mobile has no whole-map lock: get + set under
  `surfaces.write`, with the same parse rule.
- **`"auto"` in conf** parses through `transport_or_auto` (untagged): `auto` → `None` +
  `log::warn!`. `WIDGET_TRANSPORT=auto` is an unknown value and is ignored like any other.
- **No red step for structure 3** (`story_macos_store::every_reload_comes_after_the_writes_before_it`):
  on the base the two paths already reloaded after the write (flush, then reload). The
  story pins the order for the single mechanism. Mobile throttle (structure 12) has no runnable
  test (mobile paths do not run under MockRuntime); compile-checked on both targets.
- **Files outside the K4 list** (one line each, the `auto` docs): `docs/content/1.guide/06.transport.md`,
  `docs/content/5.contributing/{2.development,4.visual-stand}.md`. K7: `src-cli`
  `validate.ts` / `doctor.ts` read `auto` as unset with the same warning.
- **Dead code in K4 files** (`macos_transport::{harvest_pending_actions, harvest_pending_in,
  max_nonce_across}`, `config::env_transport_override`, `transport::pick_freshest_maps`,
  `store::map_has_config`) went in K7 with the rest of the §5 list.

### K5

- **`write_config` instead of `store_config` as the config port.** The core calls
  `Widget::write_config(group, scoped_id, json) -> Result<write::Stored>` (defined in
  `desktop/write.rs`, `mobile/write.rs`); `Stored { transports, preview_published }`. The §2
  signature (`-> Vec<String>`) would lose Android's `previewPublished` answer, and the
  `store_config` bodies live in K4's `desktop/store.rs` / `mobile/store.rs`. Desktop
  `write_config` wraps `store_config`. Mobile `write_config` is the native `setWidgetConfig`
  and returns its error (structure #15): no `setItems` fallback. The old mobile
  `store_config` (with the fallback) was deleted in K7, with the unused mobile `read_view`.
- **Single-key reads.** The core reads the current value with the public `get_items`
  (same signature on both `Widget`s), not `read_view`: mobile has no whole-map read. It
  also calls `remember_group` (both sides, same signature).
- **Unchanged data.** No store write and no reload, but `data_written` (push to open
  windows, desktop host rebuild) still runs, as `config_written(changed = false)` does for a
  config. This keeps the command's push (and `model_ipc`'s prediction); the Rust API (and so
  poll / listen sources) now pushes unchanged values too, still returns `false`.
- **Unchanged instance list**: no write, no reload; the command still returns `true`.
- **Reload after data / instances** goes through `reload(Reload::All)`: on mobile the
  throttle now applies there too (decision "one reload path"). A failed reload is logged
  (not traced: only config writes trace their reload, as `model_ipc` predicts), not an
  error: the write stands (the command used to fail after storing).
- **macOS config reload** now goes through the port `reload(All)` (today: wait for the
  write queue, then reload) instead of queuing the reload behind the write itself; same
  order, but the command waits for the queue until K4 makes `reload` a queue job.
- **Windows Board card**: a card that fails to build is logged in `config_written` (port
  returns `()`); the config write used to fail after storing.
- **`ignored`**: a sent field the typed form omits is not reported when its value is a
  serde default (`null`, `false`, `[]`, `{}`), and arrays are compared item by item only
  when their lengths agree (lenient lists that drop bad items would shift indexes).
  `set_widget_config_from_path` and the Rust API pass `sent: None` (nothing reported).
- **Config command parse error** is now `invalid widget config: <serde error>` (was Tauri's
  `invalid args` text); the command takes `config` as `Value`.
- `now_ms` is part of the port but the write core reads no clock (write durations use
  `Instant`, a measurement, not a timer).

Needs a device run (mobile paths do not run under MockRuntime):

- iOS / Android: a failing native `setWidgetConfig` reaches JS as the command's error
  (no `ok: true` trace, nothing written through `setItems`).
- Android 15+: `previewPublished` still comes back in `ApplyOutcome`.
- Mobile `setWidgetData` / `setWidgetInstances` with `TAURI_WIDGET_MIN_RELOAD_SECS` set:
  the reload is throttled.

### K6

- **Two extra copies of `limits.ts`.** `widget-src` and `src-cli` compile under their own
  `rootDir` (tsc TS6059, and the rollup builds emit under it), so they cannot import
  `guest-js/generated/limits.ts`. `gen-ts` writes the same emitter output to
  `widget-src/generated/limits.ts` and `src-cli/lib/generated/limits.ts`; `check:codegen` and
  `corpus_limits` cover all three. New files, no file of another chunk.
- **`guest-js/generated/kinds.ts`** holds the generated `WidgetErrorKind` (from `Error::KINDS`
  in `src/error.rs`) and `SourceStatus` (from `codegen::limits::SOURCE_STATUSES`; the desktop
  `fetch::Start` enum is private to `desktop`, so the list lives in codegen). `RefreshOutcome`
  is now `Exclude<SourceStatus, "not-due" | "fetch-failed">`.
- **Limits** in `src/limits.rs` (one `limits!` macro: the consts plus `ALL` for the
  generators): source bytes, refresh min / max / default, repeat, template depth, activity
  bytes, inflated bytes, image default / store size, quick actions, secret name / value,
  instances. K7 made the Rust users re-export these (the private `MAX_REPEAT`, refresh
  clamp and `MAX_INSTANCES` too) and dropped the interim `rust_users_agree_with_limits`.
- **Ports keep their names as aliases** (`TauriResolve.maxRepeat = TauriLimits.maxRepeat`,
  `Resolve.MAX_REPEAT = WireLimits.MAX_REPEAT`, …) so no test or caller changes.
- **`Error::from_native`** is used by `From<PluginInvokeError>`, so every native reject with a
  `"<Kind>: "` prefix (after Tauri's optional `"[code] - "`) is that variant on mobile.
  Behaviour change on mobile only: e.g. a native `Invalid: …` reject now has `kind()`
  `Invalid` and wire text `Invalid: …` instead of `Plugin invoke error: Invalid: …`.
  K7 switched `request_add_control` from `contains("Unsupported: ")` to `kind()`.
- **Options overloads**: every function of the structure #13 row. Handlers / subjects stay
  first (`endActivity(id, opts)`, `clearImages(keys, opts)`, `onX(handler, opts)`); the second
  (or last) argument is the options object when it is a non-array object, else the old
  positional form. `endActivity`'s `EndActivityOptions` gains `dismissAfterMs`;
  `startWidgetUpdater` takes `{ group, widgetId, ...WidgetUpdaterOptions }`. New exported
  types: `WidgetTarget`, `GroupOptions`, `WidgetConfigOptions`, `ImageOptions`,
  `WidgetUpdaterOptions`, `WidgetErrorKind`, `SourceStatus`. Limits are not exported from the
  package (internal to the ports).
- **`docs/content/3.api/2.reference.md` does not exist**; only `1.js.md` was updated. Other
  docs pages still show positional calls (they work; deprecated) and are not K6 files.
- **Files touched outside the K6 list**: `tests/it/corpus_codegen.rs` (mechanical: the Kotlin
  catalog check and the two deleted Swift enums are gone from its assertions);
  `docs/scripts/generate.mjs` (one line: an overloaded function is listed once in the
  generated JS reference, by its first, current declaration); new generated files
  `widget-src/generated/limits.ts`, `src-cli/lib/generated/limits.ts`.
- **Red before green**: `target/logs/k6-red.log` (`corpus_limits` on the base sources: no
  `codegen::limits`, no `Error::KINDS`), `target/logs/k6-red-ts.log` (`story_api_options` on
  the base `guest-js`: 25 of 25 fail).

### K7

- **Integration (K2–K6 merged, `k-int`).** Textually clean and green but for one K6 slip:
  the `widgetErrorKind` example in `docs/content/3.api/1.js.md` lacked its imports
  (`docs:lint`). The listed risks held: K5's `mobile/write.rs` calls `reload(All)` (K4's
  `throttled_reload` alias was unused), K2's outbox emits in K4's `desktop/store.rs` keep
  `widget-reload` on the writer thread with no lock held, and the shared test files
  (`common/island.rs`, `model_ipc.rs`) merged without a semantic conflict.
- **The iOS plugin package gets its own limits copy.** `ios/Package.swift` does not depend on
  TauriWidgets, so `gen-native` also writes `ios/Sources/Generated/Limits.swift` (same
  emitter; `check:codegen` and `corpus_limits` cover it) for `ActivityState.plain`.
- **Bug found by the model:** the desktop `end_activity` ignored a final content whose
  template was not registered (K3 moved template reads out of `prepare_activity`; the end
  path dropped `update_activity`'s error). It now checks the template first, as `start` /
  `update` do (`story_activity_template_env::an_end_whose_final_content_names_a_missing_template_fails`,
  red log `target/logs/k7-red-end-template.log`).
- **`model_ipc` layout.** `ReloadPage(webview)` lives in the queue model (two pages, the gate
  per page); `FetchCompletes(out_of_order)` and `CreateWindow(bad_label)` in a separate fetch
  model over the loopback `SourceServer` (`fetches_follow_the_model`: stored `fetched:`,
  `Fetch` jobs, no request from a refused window); `EndActivity(delay)` + `Advance` and
  `ListenerReenters` in the main model (pending `DismissActivity` jobs, no store keys of a
  gone activity, every lifecycle event once). A valid random `Start` is rare (~1 in 6), so a
  fixed sequence (`a_delayed_end_follows_the_model`) pins the delayed-end path too.
- **Not run here:** the Windows library check (`cargo xwin` could not fetch its SDK
  headers), the Linux build, and the device checks K5 lists.

### Core re-audit fixes (fix-core2)

- **Listener gate rule.** Open = every stream any page (or the Rust API) polled, plus the
  streams every webview page is ready for; a page is ready for what it polled, or for every
  stream once `fallback_ms` passed since it (re)loaded. So a page's fallback covers only that
  page: an old page that never polls no longer opens a stream while another page reloads.
  The app's start stands in as the one page only until a webview page is seen; with every
  page gone, nothing is open. Red: `target/logs/fcore2-red.log`, `fcore2-red-gate.log`
  (`model_ipc::listener_gate_fallback_covers_only_its_page`).
- **Monotonic scheduler.** `Clock` has `mono_ms` (monotonic) beside `now_ms` (wall, for
  stamps and rendering only). The scheduler, the gate, fetch attempts / throttles and the
  mobile reload throttle run on `mono_ms`. A wall-time due (a Board timeline entry) goes
  through `Scheduler::at_wall`, which turns it into a delay. `VirtualClock::advance` moves
  both; `set_wall_back` steps only wall time
  (`story_island_lifecycle::a_wall_clock_step_back_does_not_stall_timers`).
- **Fetch generation is global** (`Fetcher::gens`), so a slot removed by `source_hidden`
  and recreated never reuses a generation of a request still in flight
  (`story_source_fetch::a_late_answer_of_a_closed_window_is_dropped`). The generation check
  runs inside the store's read-modify-write (`update_items`), and the window-family lookup
  copies the labels out of `slots` first. No IO under `slots`.
- **Lock order now:** `store lock → fetcher.slots` (the brief generation check);
  `lifecycle.acked → windows.open` (desktop live list) / store (Windows Board) / the native
  call (mobile), so the live list is read inside `Tracker::sync`, with events queued under
  `Outbox::hold` and emitted after; `activities.runs → store lock` (`Activities::while_absent`:
  a dismissal deletes the keys only while no new run of the id exists,
  `story_island_lifecycle::a_restart_inside_the_dismissal_keeps_the_new_keys`). The old
  `slots → store` and `slots → windows.open` nestings are gone.
- **Every plugin event goes through the outbox**, `widget-reload`, config / data pushes,
  `activity-island`, `widget-state-changed` and the source events included. No direct
  `app.emit` is left outside `outbox.rs`.
- **Poll sources** run their closure and the store write on a blocking thread, one runner per
  source; ticks that arrive while it runs coalesce into one more run. A source pushes
  `widget-data-push` only when the stored value changed (`set_widget_data(.., push_unchanged)`:
  `false` for sources, `true` for the public API and command)
  (`story_scheduler::a_poll_source_runs_off_the_scheduler_and_pushes_changes_only`, red
  `target/logs/fcore2-red-poll.log`).
- **macOS `PersistQueue` tickets.** Every write and reload takes a ticket; a reload runs once
  the writes with smaller tickets are on disk and waits only through its own ticket, so writes
  queued after it neither block it nor run first. `flush_store` waits through the last ticket.
  `queue_persist` and its dead `reload` flag are gone. A reload queued from a
  `widget-reload` listener runs after the outer reload returns
  (`story_macos_store::every_reload_comes_after_the_writes_before_it` waits for it as an event).
- **Reload errors after a write are logged, not returned**, everywhere
  (`write::reload_after_write`: data, config, state, images); a config write still reports
  its reload in `ApplyOutcome`, and the explicit reload commands return their error.
  `set_widget_state` keeps its own per-platform path (note only, not refactored).
- **Native `Unsupported: ` prefix.** iOS secret errors start with `Unsupported: `, and the
  mobile bridge maps them with `Error::from` (the error kind), not a substring match.
- **iOS action inbox** is drained only after the pending-actions read succeeded, and put
  back at the front when encoding or the write fails
  (`StoryQuickActions.testInboxSurvivesAFailingStore`, red `target/logs/fcore2-red-ios.log`).
- **Fixed by reading, not proven by a red test:** the live list read before the lifecycle
  lock (no hook between the read and the sync), the `PersistQueue` order (no hook to queue a
  reload ahead of a later write), and the IO under `slots`.
- **Not run here:** the Windows check (`cargo xwin` has no SDK headers cached); the Android
  clippy run stops on a `missing_const_for_thread_local` report for the `outbox.rs`
  `thread_local!` that is already `const` (unchanged line; `cargo check` passes).
