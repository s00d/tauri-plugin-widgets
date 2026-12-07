# Push from a server

Rust crate `tauri-plugin-widgets-push` (no Tauri dependency): APNs (token auth, `.p8`) and
FCM HTTP v1. Share one `Sender`; it caches the APNs JWT and the FCM access token.

```rust
use tauri_plugin_widgets_push::{Alert, Apns, Fcm, Message, Sender, Target};

let sender = Sender::builder()
    .apns(Apns::new("TEAMID", "KEYID", &p8_text, "com.example.app", "group.com.example.app")?) // .sandbox() for Xcode builds
    .fcm(Fcm::from_service_account_json(&service_account)?.group("group.com.example.app"))
    .build();
let start = Message::start(content.clone()).alert(Alert::new("Order #42", "Driver assigned"));
sender.send(&start, &Target::ApnsPushToStart { token: push_to_start_token }).await?;
sender.send(&start, &Target::Fcm { token: fcm_token }).await?;
sender.send(&Message::update(content), &Target::ApnsActivity { token: activity_token.clone() }).await?;
```

- Targets: `ApnsPushToStart` (`start` only, alert required), `ApnsActivity` (`update` /
  `end`), `Fcm` (every event). A mismatch is an error before any request.
- Content: the same `ActivityContent` as `startActivity`, with `layout` or a registered
  `template` + `data` — the server builds no default layout. Same size rule as on the device
  (always compressed `{"n","z"}`, 4096-byte state / APNs payload, 64 KiB max).
- `Message` fields: `event`, `content`, `alert`, `stale_at`, `dismiss_at`, `timestamp`
  (defaults to now; older pushes never replace newer state), `relevance_score`.
- Widgets: `sender.reload_widgets(&widget_token)` (WidgetKit push, iOS / macOS 26+; token
  from `getWidgetPushToken()`); controls: `sender.reload_controls(&control_token)` (tokens
  from `getControlPushTokens()`, extension built with `init-ios --control-push`).

## App side

- iOS tokens: `startActivity({ …, push: true })` → `pushToken`; `getActivityPushToken(id)`;
  `getActivityPushToStartToken()` (17.2+); `onActivityTokens(e)` reports every change
  (`kind: "activity" | "pushToStart"`), also tokens of activities started by push. Send
  each new token to the server.
- Android: no Firebase dependency in the plugin. In your `FirebaseMessagingService`:
  `if (TauriWidgetsPush.handle(this, message.data)) return` (`git.s00d.widgets`).
  `POST_NOTIFICATIONS` must be granted.
- FCM cannot reach iOS widgets; Android widgets refresh through `source` and the app.

Build push bodies with the app's JSX on the server: [JSX](jsx.md).
Docs: https://s00d.github.io/tauri-plugin-widgets/features/activity-push
