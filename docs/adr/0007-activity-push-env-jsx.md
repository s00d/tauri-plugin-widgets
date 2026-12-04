# 0007 — Server push for activities, render environment, JSX authoring, setup assets

Status: Accepted

## Context

Live activities ([0004](0004-live-activities.md)) start, update and end only from the running
app. iOS already hands the app a push token and a push-to-start token, but nothing in this
project sends to them, and Android has no remote path at all. Layouts are JSON trees, written
by hand. A layout cannot react to how the system shows it (stale, StandBy, Apple Watch). The
iOS setup cannot bundle images into the widget extension and cannot show what it would change.

## Decision

Four independent parts. Each owns its files; the shared contract is the activity request JSON
of [0004](0004-live-activities.md) (`ActivityContent`), unchanged except for the additions
below.

### A. Push sender crate and Android push entry

- New crate `push/` (`tauri-plugin-widgets-push`), **no tauri dependency**, so a server
  builds it alone. Not a workspace member of the plugin build; its own `Cargo.toml`,
  `Cargo.lock`, tests and CI job.
- Types: `Message { event: Start | Update | End, content: serde_json::Value (ActivityContent
  JSON), alert: Option<Alert>, stale_at, dismiss_at, timestamp, relevance_score }`;
  `Target::{ApnsPushToStart { token }, ApnsActivity { token }, Fcm { token }}`;
  `Sender::builder().apns(Apns).fcm(Fcm).build()`; `sender.send(&message, &target).await`.
- APNs: token auth (ES256 JWT from a `.p8`, cached and refreshed before the 60-minute limit),
  topic `<bundle>.push-type.liveactivity`, `apns-push-type: liveactivity`, payload
  `aps { timestamp, event, content-state: { json: <ActivityContent as string> },
  attributes-type: "TauriActivityAttributes", attributes: { id, group }, alert?, stale-date?,
  dismissal-date?, relevance-score? }` — `content-state` mirrors
  `TauriActivityAttributes.ContentState` in `swift/Sources/TauriWidgets/LiveActivity.swift`.
  Start goes only to a push-to-start token; update and end only to the activity's own token
  (a mismatch is an error before any request). Payload over 4096 bytes is an error before
  any request.
- FCM: HTTP v1, OAuth2 access token from a service-account JSON (RS256 JWT exchange, cached),
  a **data-only** message `{ "tauriWidgets": "activity", "event", "content", "group"? }`.
- Every endpoint (APNs host, FCM host, OAuth token URL) is injectable, so tests run against
  an in-process fake server; no real network in tests, no sleeps.
- Android: public `object TauriWidgetsPush { fun handle(context, data: Map<String, String>):
  Boolean }` in the plugin. It returns `false` for messages that are not ours, and otherwise
  calls `ActivityNotifications.post` / `end` (with the same timestamp ordering as local
  updates). The plugin takes **no Firebase dependency**: the app's own
  `FirebaseMessagingService.onMessageReceived` forwards `remoteMessage.data`. The group the
  plugin was configured with is persisted, so a cold start from a push finds it.

### B. Render environment `env.*` and the small family

- The render-time contract ([0001](0001-render-time-resolution.md)) gains a third read-only
  root, `env`, next to `data` and `state`, in all four ports and the shared fixtures. A
  renderer fills what it knows; a missing key reads as falsey. Keys: `env.isStale` (activity
  past `staleAt`), `env.isFullscreen` (StandBy / full-screen activity), `env.family`
  (`"medium"` for the Lock Screen, `"small"` for Apple Watch / CarPlay; widget sizes for home
  widgets), `env.platform` (`ios`, `macos`, `android`, `desktop`). The keys are the
  `ENV_KEYS` table of `src/resolve.rs` and nothing else; the device locale is not one of
  them, it is the `{{locale}}` root.
- No new condition keywords: `when: { "path": "env.isStale", "eq": true }` uses the existing
  `when`.
- `ActivityContent.small: Option<WidgetElement>`: the Apple Watch / CarPlay slot
  (`supplementalActivityFamilies([.small])`, iOS 18+); falls back to the Lock Screen slot.
  Other platforms ignore it.
- Template merge is per slot: a request's own slot replaces the template's slot of the same
  name, even when the own slot's `when` is false at render time: the slot is then absent
  (the usual family fallback applies, e.g. `lockScreen` → `layout`), and the template's
  slot of that name is not used instead. Fields the request leaves out come from the
  template. Pinned by Rust `model_activity` (merge) and Swift `ModelActivityEnv` (merge +
  `when` per presentation).
- Activity limits become capability **warnings** (not errors): a compact / minimal slot
  with more than a few nodes, an island region over 12 nodes, a slot deeper than 8, more than
  4 interactive elements in one slot. The 4096-byte payload stays an error.

### C. JSX authoring

- Subpaths `tauri-plugin-widgets-api/jsx-runtime`, `/jsx-dev-runtime` (automatic runtime) and
  `/jsx` (components). Components are plain functions that return `WidgetElement` objects —
  `<VStack spacing={8}><Text bind="eta" /></VStack>` is exactly the JSON tree. String children
  become `content`; arrays and fragments flatten; `null`/`false` drop out.
- Component names and prop types come from the existing generated element types, so the JSX
  layer never drifts from the schema. No React dependency; works with `jsxImportSource`.

### D. Setup: dry run, assets, device reports

- `init`/`init-ios` (and the other init commands) take `--dry-run`: print every file it would
  create or patch, write nothing.
- `--asset <file>` (repeatable): copy an SVG/PNG into the widget extension's asset catalog as
  an image set named after the file. The image element gains `asset: "<name>"`: Apple draws
  `Image(name)` from the extension bundle; Android looks up a drawable of that name; desktop
  and Adaptive Cards fall back to `url`/`data` when present.
- `.github/ISSUE_TEMPLATE/device.md`: OS, device, plugin and Tauri versions, steps, what
  appeared.
- An iOS UI test (simulator) starts, updates and ends an activity in a host app and checks
  the Lock Screen through SpringBoard; it waits on element existence, never on time.

## Consequences

- The push crate duplicates the activity JSON shape by contract, not by type; a fixture
  shared with the plugin tests keeps both sides in step.
- `env` widens the contract: every port and fixture set changes together.
- Not taken: a Dioxus binding (this is a Tauri plugin) and a Python docs generator.
