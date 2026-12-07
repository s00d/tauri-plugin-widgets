# 0013 — Apple Watch: the iPhone store mirrored over WatchConnectivity

Status: Accepted; superseded in part by [0014](0014-wear-os.md) (additive wire fields, `resent`)

## Context

watchOS widgets and complications run in a watch widget extension with their own App Group
on the watch: they cannot read the iPhone's store. The renderer, the provider and resolve
already compile for watchOS (`env.platform: "watchos"`, `env.family: "accessory"`,
`env.accessoryKind` with `corner`), so the watch only needs the iPhone's widget data and a
way to send its taps back. The only channel between the two apps is WatchConnectivity.

Measured on the iOS / watchOS 27.2 simulator pair (2026-12-06): `updateApplicationContext`
works in both directions and `sendMessage` with a reply works; `transferUserInfo` and
`transferFile` never arrive. Apple documents that the Simulator does not support them
(`transferUserInfo(_:)` / `transferFile(_:metadata:)` references; DTS in forum thread
127460). `wcd` also sends nothing when a context equals the previous one.

CarPlay needs nothing from this record: the iOS 26 CarPlay Dashboard draws the iPhone
`systemSmall` widget without its background, the existing StandBy path
(`env.showsBackground: false`).

## Decision

### Owners of state

| State | Owner |
| --- | --- |
| iPhone store (config, data, state, instances, `pending_actions`, `__watch_epoch__`, `__watch_applied__`) | iPhone App Group file, written by `WidgetPlugin.writeDataMap` and the extension under the store lock |
| Latest context per group, last send error | `WatchBridge` (`ios/Sources/WatchBridge.swift`), only on its serial queue; the WCSession delegate on the iPhone |
| Watch replica (mirrored keys), `__mirror_nonce__`, `__mirror_epoch__`, the outbox `__watch_outbox__` | Watch App Group store through `TauriWidgetDataStore` (`applyMirror`, `watchOutbox`, `syncWatchOutbox`, `forwardTap`) |
| WCSession delegate on the watch, last send error | `TauriWatchSession`, owned by `TauriWatchAppDelegate`; holds no store data |
| Authoritative widget state | **The iPhone store** |

No new locks: every store change runs under the existing store flock.

### Wire format v1: application context both ways, plus a message when reachable

Application context is the durable channel in each direction, the one the simulators can
prove and Apple documents for devices. It is latest-wins, so each side always sends its whole
state. The system delivers it when it chooses: on a real iPhone / watchOS 10 pair a watch tap
took 39 s to arrive (17 taps in one batch). So each send also goes out as a message
(`sendMessage`) with the same dictionary while the other side `isReachable`: the fast
channel. Apple: a message sent by the watch app "while it is active and running wakes the
corresponding iOS app in the background and makes it reachable"; one sent by the iPhone does
not wake the watch app (`sendMessage(_:replyHandler:errorHandler:)` reference). A failed
message is logged and the context still carries it.

- **Watch → iPhone message**: the outbox context, with a reply handler. The iPhone applies it
  through the same exactly-once path and replies with its context after the write (ack,
  `taken`, the mirrored map); the watch applies the reply like a context. The iPhone logs
  `outbox received … via=message|context age=<ms since the newest tap>`.
- **iPhone → watch message**: the same context, no reply, sent only when the watch app is
  reachable (running). The two channels race, so the watch keeps `__mirror_epoch__` with
  `__mirror_nonce__` and ignores a map whose nonce is below the newest one seen of the same
  epoch (an older context arriving after a newer message would otherwise roll the watch back).

- **iPhone → watch**: `{v: 1, groups: {g: {epoch, nonce, map}}, ack: {g: {outboxId: seq}},
  taken?: {g: {outboxId: seq}}}`. `taken` is present only while the app's queue still holds
  watch envelopes (tracked in `__watch_inflight__`, matched by `ts` / `widgetId` / `action`):
  the seq below the first of them. Without it the ack is also the taken seq. It is left out
  of the digest, so the app taking a tap sends nothing; the state write after it does.
  `map` holds the keys with the prefixes `config:`, `data:`, `state:`, `instances:`,
  `source-due:`; nothing else travels (`pending_actions`, receipts, `push-token-endpoint`,
  `__meta_*`, activity templates, images, Keychain secrets). The mirrored values are stored
  as plain text in the watch App Group. It is sent after every store write of the app
  process, at app launch and on each activation, when the digest of `{maps, epochs, acks}`
  changed, so a nonce-only write sends nothing. Writes of the widget extension reach the
  watch at the next launch or activation. The watch applies a group when its mirrored keys
  differ (compared by content; the nonce only orders maps of one epoch, a reset iPhone store
  restarts it under a new epoch), then reloads its timelines.
- **Store epoch**: `__watch_epoch__`, a random id the iPhone store gets with its first watch
  traffic (not mirrored). A wiped or reinstalled store gets a new one.
- **Watch → iPhone**: `{v: 1, outbox: {g: {id, peer, seqStart, envelopes}}}`, the whole
  unacked outbox. `id` is random per outbox (one per watch app install), `peer` the iPhone
  store epoch the outbox last synced with (absent before the first iPhone context), envelope
  `i` is seq `seqStart + i` (from 1), a `$tap` carrying the raw tap.
- **Exactly once**: under the store lock, the iPhone applies only an outbox whose `peer` is
  its own epoch; it appends envelopes with seq above `__watch_applied__[id]` to
  `pending_actions` and moves that seq in the same write. Applied seqs are per outbox id, so
  two watches (or a reinstalled watch app) never shadow each other. Malformed envelopes are
  dropped (their seq is consumed); the group must be a `group.*` id. A replayed or duplicated
  context has nothing above the seq and changes nothing.
- **Ack and epoch sync**: the iPhone context carries `epoch` and `ack[g][id]`. The watch
  first syncs its outbox with the epoch: an outbox synced with another epoch drops its
  envelopes (the old store may have applied them; at most once, never twice; counted in
  `dropped`), one that never synced keeps them. Then it drops envelopes up to its ack and
  sends its smaller outbox. A repeated ack drops nothing.
- **Bounded outbox**: at most 64 envelopes and 32 KiB of context; older taps are dropped and
  counted. Apple names a "maximum size limit" (`WCError.Code.payloadTooLarge`) without a
  number, so the budget is fixed far below what is likely; `TauriWatchSession.status()`
  reports `pending`, `dropped`, `synced` and the last send error on the watch.
- **The resent stamp**: an outbox with nothing new means the watch missed the iPhone's
  latest context. Because `wcd` drops a context equal to the last one, the iPhone sends it
  again with a `resent` stamp (ms). The watch then sends its outbox again (amended by 0014:
  the iPhone app can be handed the older of two close contexts, so `resent` also means
  "resend yours").
`tests/fixtures/watch/mirror.json`, `outbox.json` and `reset.json` pin the format for both sides. The
plugin package (iOS 13) cannot import TauriWidgets (iOS 17), so each side owns its own
direction: the iPhone builds the mirror and parses outboxes, the watch applies mirrors and
builds outboxes. Both copies of the prefix list are checked against the fixture.

### The iPhone is the authority

A watch `set` tap is applied to the replica at once (instant redraw) and forwarded as a raw
`$tap`. The iPhone applies it through `onWidgetAction` → `apply_widget_tap`, like a queued
iPhone tap, and mirrors the result back; that replaces the watch's value. Until then the
watch keeps its drawn value over the mirror (`__watch_local__`: per state key the iPhone's
value under the tap, the drawn one, the tap's seq): while the mirrored value is still the
one under the tap and the tap's seq is above `taken`, the ack context (sent when the tap was
only queued, with the old state) and later contexts do not roll it back, which made a
toggle flip back and forth on a real watch. Once the iPhone wrote the key, or its app took
the tap, the iPhone's value stands. A tap the outbox gives up puts the iPhone's value back.
A context sent between the app taking a tap and writing its state (another store change in
those milliseconds) still shows the old value briefly.

### Why not `transferUserInfo`

It is queued and ordered on devices, which would fit taps, but it cannot be run in the
Simulator, so the transport would ship without a test. Application context plus seq / ack
gives the same exactly-once result on a latest-wins channel and is provable on the paired
simulators.

### Testing

- Pure functions on the fixtures: `swift/Tests/TauriWidgetsTests/StoryWatchMirror.swift`
  (watch side, `swift test`) and `ios/Tests/PluginTests/StoryWatchBridge.swift` (iPhone side).
- The real transport on paired simulators, no fakes: `scripts/sh/watch-e2e.sh` runs the
  plugin's WatchConnectivity code on both ends (phone write → watch, watch app not running,
  extension-style write mirrored at app launch, watch tap → `pending_actions` once with the
  iPhone app down and the watch offline, a wiped iPhone store applying nothing of the old
  outbox, ack, redelivered context, taps through the watch app UI arriving as a message, with
  the delay measured).
- `scripts/sh/watch-render.sh`: the watch families rendered in the watch simulator.

## Consequences

- Opt-in (`plugins.widgets.watch`, `init-ios --watch`). The plugin becomes the app's
  `WCSession` delegate; it never takes over one that is already set (the mirror stays off
  and `lastError` says so). Apps that use WatchConnectivity themselves must not enable it.
- `getWatchStatus()` reports `supported`, `paired`, `watchAppInstalled`, `mirroring` and
  `lastError` (`payloadTooLarge`: Apple names a maximum size without a number; images never
  travel).
- A wiped iPhone store loses the taps it never applied (at most once, never twice).
- Delivery timing is the system's. A suspended watch app sends its taps at its next launch
  or background task; no background refresh is scheduled.
- Not verified on device: delivery timing, suspended-app taps, Live Activity content on the
  watch, CarPlay, the tinted / vibrant and corner looks.
- Left out until asked: watchOS 26 controls, `RelevanceConfiguration`, watch widget push,
  the curved corner label, instance (AppIntent) widgets on the watch,
  `transferCurrentComplicationUserInfo`. ADR 0014 (Apple parity) builds the controls, the
  corner label and the instance widgets, and gives the reasons for the rest.
