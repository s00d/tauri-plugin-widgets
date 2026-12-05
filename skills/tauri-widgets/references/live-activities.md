# Live activities

```ts
import { startActivity, updateActivity, endActivity } from "tauri-plugin-widgets-api";

await startActivity({ id: "order.42", title: "Order #42", body: "Driver en route",
  icon: "bicycle", progress: 0.3, endsAt: Date.now() + 12 * 60_000,
  actions: [{ id: "call", label: "Call driver" }] });
await updateActivity({ id: "order.42", title: "Order #42", progress: 0.9 });
await endActivity("order.42", { dismissAfterMs: 5_000 });
```

- iOS 16.2+: Lock Screen + Dynamic Island. Extension bundle has `TauriLiveActivity()`;
  app Info.plist `NSSupportsLiveActivities = YES` (`init-ios` adds both).
- Android 8+: ongoing notification (progress, countdown, ≤ 3 actions); Android 16 promotes
  it to a Live Update chip when the user allows: `canPromoteActivities()`,
  `openActivityPromotionSettings()`. Needs `POST_NOTIFICATIONS` at runtime on 13+: `requestActivityPermission()` prompts (iOS: reads the Live Activities switch).
  Android draws from `title` / `body` / `icon` / `progress` / `endsAt` / `actions` and
  ignores `layout` and the island slots.
- Desktop (macOS / Windows / Linux): by default (`activitySurface: "island"`) a
  Dynamic-Island pill at the top centre (around the notch on notched Macs), expands on hover;
  window label `activity-_island` (allow `"activity-*"` in the capability).
  `"window"`: small window top-right; `"notification"`: system notification (feature
  `notify`). An id restarted during `dismissAfterMs` keeps its surface.
- Custom look: `layout` (any element tree), `lockScreen`, `compactLeading`,
  `compactTrailing`, `minimal`, `small` (Apple Watch / CarPlay, iOS 18+). `when` reads
  `env.isStale` (after `staleAt`), `env.isFullscreen` (StandBy), `env.family`.
- Size: request JSON ≤ 1536 bytes travels as is; longer travels compact
  `{"z": base64(raw deflate), "n": bytes}`. The content state (compressed when compact)
  must fit 4096 bytes, counted including the layout the plugin builds when `layout` is
  omitted; requests over 64 KiB are refused. Apps on plugin ≤ 0.8.0 cannot read compact
  states.
- Templates: `registerActivityTemplate(name, layout)`, then requests with
  `template: name, data` send only data (`defineActivity` in [JSX](jsx.md)).
- Taps: `onWidgetAction` with `widgetId: "activity.<id>"`. OS events: `onActivityState`,
  `onActivityContent`. iOS extras: `relevanceScore`, `alert`, `timestamp`,
  `endActivity(id, ms, { content, dismissalPolicy })`.
- Push: `push: true` → `pushToken`; `getActivityPushToken(id)`, `onActivityTokens(cb)` for
  rotations and the iOS 17.2+ push-to-start token (`getActivityPushToStartToken()`). Server
  side: [push](push.md).

Docs: https://s00d.github.io/tauri-plugin-widgets/features/live-activities, /features/dynamic-island
