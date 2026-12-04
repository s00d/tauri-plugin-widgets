# 0008 — Bundled defaults, lifecycle events, image store, source secrets, compact activities, device preview

Status: Proposed (draft — final design after the app↔widget communication audit)

## Context

Ideas from comparable projects (Voltra, DivKit, home_widget, react-native-android-widget,
expo-live-activity, react-native-widget-extension) that this plugin lacks:

- Before the app's first run, Apple widgets show "No configuration" and the Android picker
  preview has nothing to draw.
- The app learns about added / removed / resized placements only by polling
  `getActiveWidgets()` ([0002](0002-placement-instances.md)).
- Images travel as base64 inside the config (`image_prefetch`), which bloats every store
  write and cannot fit an activity's 4 KB.
- `source` headers with tokens live in the config ([0003](0003-widget-fetched-source.md)).
- `source` refreshes only when its cache expires; the user cannot ask for fresh data.
- Android 15 picker previews are published on every config change, but the system allows
  about two per hour per provider.
- A rich activity layout hits APNs' 4096 bytes quickly.
- `preview` shows only the web renderer; JSX layouts ([0007](0007-activity-push-env-jsx.md))
  cannot be previewed, and they import nothing tied to Tauri, yet the docs never show them
  on a server.

## Decision

Each part has one owner (an agent / a commit series) and its own files; shared pieces are
named.

### 1. Bundled defaults and preview data

- A config may carry `preview` (a data layer, like `data`) used **only** when the system asks
  for a preview (`isPreview` in WidgetKit snapshots, Android `providePreview`, the web
  `preview` command). Store writes never read it.
- `init --initial <widget.json>` (iOS, macOS, Android) bundles a default `WidgetConfig`
  (and optional activity templates) into the extension bundle / Android assets. Read order in
  every native renderer: store → bundled default → built-in placeholder. Bundled activity
  templates let push-to-start work on a fresh install before `registerActivityTemplate`.
- Android picker previews are published only when a fingerprint (hash of the resolved
  preview tree per size) changes; `ApplyOutcome` says whether a preview was published.

### 2. Lifecycle events and a refresh action

- New event stream `widget-lifecycle` with `{ kind: added | removed | resized | reconfigured,
  widgetId, instance?, family? }`, delivered through the **same queue and ListenerGate as
  taps** ([0005](0005-action-listener-gate.md)), so cold-start events arrive exactly once.
  JS: `onWidgetLifecycle(handler)`. Android: from `onUpdate` (first sight of an id),
  `onDeleted`, `onAppWidgetOptionsChanged`, the configure activity. Apple: from the
  placement list diff WidgetKit reports (`getCurrentConfigurations` on the next app start
  and in the push handler) — "added" may arrive late, documented. Desktop: window create /
  close / resize.
- Button action `refresh: "source"`: drops the fetched cache of that widget and reloads it.
  Apple: an AppIntent in the extension (no app launch); Android: expedited unique work;
  desktop: immediate fetch.

### 3. Image store

- `preloadImages([{ key, url | data | svg, maxBytes? }])` downloads / decodes once, writes
  files into the shared container (App Group `widget-images/`, Android `files/widget-images/`,
  desktop app data), with a size cap and an atomic rename. `clearImages(keys?)`.
- The image element's `asset` (from [0007](0007-activity-push-env-jsx.md) D) also resolves to
  a preloaded key: bundled asset first, then the image store. `image_prefetch` stays for
  `url` in configs, but docs point to the store.
- Activities reference images by key, so the 4 KB carries only the name.

### 4. Source secrets and request variables

- `setWidgetSecret(group, name, value)` / `deleteWidgetSecret`: Keychain (shared access
  group) on Apple, EncryptedSharedPreferences / Keystore on Android, the OS keyring on
  desktop (or app-data file with 0600 where no keyring exists, documented).
- `{{secret.<name>}}` is substituted **only in `source.headers` values**, at fetch time, in
  every port; anywhere else it is a validation error. Secrets never enter the config store,
  receipts, traces or diagnostics.
- `source.url` may use `{{env.family}}`, `{{env.platform}}`, `{{env.colorScheme}}`,
  `{{env.locale}}` (the `env` root of [0007](0007-activity-push-env-jsx.md) B).

### 5. (in 2) Refresh action — see above.

### 6. (in 1) Preview fingerprint — see above.

### 7. Compact activity payload

- An activity request over a threshold (e.g. 1.5 KB of JSON) is sent as
  `{ "z": "<base64 raw-deflate of the JSON>" }` inside `ContentState.json`; every reader
  (Swift `TauriActivityContent`, Android push handler, desktop) accepts both forms. The
  4096-byte check runs on the final bytes. Both the plugin (`startActivity` /
  `updateActivity`) and the `push/` crate compress with the same rule; a shared fixture
  proves round-trips.

### 8. Device preview

- `preview --device` starts a local WebSocket server; a debug build with the Cargo feature
  `dev-preview` connects (address via `TAURI_WIDGETS_PREVIEW` env or a config field), and
  applies every saved file with `setWidgetConfig` / `updateActivity`, so WidgetKit / Glance
  render the real thing. `preview` also accepts `.tsx` / `.jsx` entry files (compiled with
  the JSX runtime of [0007](0007-activity-push-env-jsx.md) C).

### 9. JSX on servers

- `tauri-plugin-widgets-api/jsx` must import nothing from `@tauri-apps/*` (a test enforces
  it). Docs: a Node handler that returns a `source` response and a push body built with JSX.

## Consequences

- `preview` data, bundled defaults and the image store add read paths; each renderer keeps
  one read order, tested in every port.
- Lifecycle events on Apple are best-effort ("added" seen at the next app start or token
  change), unlike Android and desktop.
- Secrets add platform storage code on four platforms; the substitution rule is narrow on
  purpose.
- Compression makes activity payloads opaque on the wire; `trace` decodes them.
