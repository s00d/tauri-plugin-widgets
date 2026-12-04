# ADR 0004: One live-activity request for every OS

Status: Accepted

## Context

iOS has Live Activities (ActivityKit), Android ongoing notifications (Live Updates from
Android 16), desktops nothing native and comparable. Apps want one call.

## Decision

`startActivity / updateActivity / endActivity / listActivities` take one
`ActivityContent`: `title`, `body`, `progress`, `endsAt`, `icon`, `tint`, `actions` (≤ 3),
`url`, `staleAt`, `push`, and optional element trees `layout`, `compactLeading`,
`compactTrailing`, `minimal`.

- Rust fills `layout` from the plain fields when it is missing (`effective_layout`), so
  every surface draws the same default, and validates: id charset, title, actions,
  progress range, and **4 KiB** of JSON on every platform (the ActivityKit limit), so a
  request that works on desktop does not fail on an iPhone.
- iOS: the request JSON is the `ContentState`; `TauriLiveActivity` (Swift package) draws
  `layout` with the widget renderer. The host plugin keeps an identical
  `TauriActivityAttributes` type, which ActivityKit pairs by name.
- Android: `NotificationCompat` with progress, countdown chronometer, actions and
  `android.requestPromotedOngoing`. Notification ids are allocated and stored per activity
  id (no hash collisions).
- Desktop (macOS, Windows, Linux): an always-on-top widget window per activity, top-right,
  drawing `layout` through the existing renderer.
- Taps arrive as `widget-action` with `widgetId = "activity.<id>"`.

### Notes (Apple audit)

- Activities have no state: `ActivityContent::validate` and `register_activity_template` refuse
  a `set` in any slot (the typed JSX already did). It used to pass and, on iOS, wrote
  `state:activity.<id>`, which no activity view reads; reading it was the alternative, but
  an activity is driven by its content state, so one source stays.
- iOS taps: a widget `AppIntent` runs in the extension, so a backgrounded app heard an
  activity button only on its next poll and could not update the activity in time.
  `TauriLiveActivity(appProcessTaps: true)` (template default) builds buttons with
  `TauriActivityActionIntent: LiveActivityIntent`, which the system performs in the app
  process (Apple: it launches the app without opening it). `perform` posts
  `TauriWidgetsActivityTap`; the host plugin's `AppActionInbox` takes it synchronously, acks,
  and wakes JavaScript (`widget-action-pending`). Without an ack (no plugin in the process)
  the tap goes to the App Group queue as before. The intent must be in the app's App Intents
  metadata: `init-ios` adds the TauriWidgets package to the app target (Xcode extracts a
  SwiftPM package's intents, as for the extension; the prebuilt plugin library is not seen).
  Opt-in, because an app built without the package would get a tap the system cannot run.
  Device run pending: the intent running in the app, cold and warm.

## Consequences

- Android ignores `layout` (notifications have fixed templates); desktop and iOS draw it.
- APNs push updates are limited to handing out the token (`pushToken`, `activity-token`
  event); push-to-start and a server SDK are left out.
- The app requests `POST_NOTIFICATIONS` itself on Android 13+.
