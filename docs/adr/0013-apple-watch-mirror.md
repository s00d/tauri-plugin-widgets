# 0013 — Apple Watch: the iPhone store mirrored over WatchConnectivity

Status: Accepted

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
| iPhone store (config, data, state, instances, `pending_actions`, `__watch_applied_seq__`) | iPhone App Group file, written by `WidgetPlugin.writeDataMap` and the extension under the store lock |
| Latest context per group, last send error | `WatchBridge` (`ios/Sources/WatchBridge.swift`), only on its serial queue; the WCSession delegate on the iPhone |
| Watch replica (mirrored keys), `__mirror_nonce__`, the outbox `__watch_outbox__` | Watch App Group store through `TauriWidgetDataStore` (`applyMirror`, `watchOutbox`, `ackWatchOutbox`, `forwardTap`) |
| WCSession delegate on the watch | `TauriWatchSession`, owned by `TauriWatchAppDelegate`; holds no data |
| Authoritative widget state | **The iPhone store** |

No new locks: every store change runs under the existing store flock.

### Wire format v1: application context both ways

One path in each direction, the one the simulators can prove and Apple documents for
devices. Application context is latest-wins, so each side always sends its whole state.

- **iPhone → watch**: `{v: 1, groups: {g: {nonce, map}}, ack: {g: seq}}`. `map` holds the
  keys with the prefixes `config:`, `data:`, `state:`, `instances:`, `source-due:`; nothing
  else travels (`pending_actions`, receipts, `push-token-endpoint`, `__meta_*`, activity
  templates, images, Keychain secrets). It is sent after every store write when the digest
  of `{maps, acks}` changed, so a nonce-only write sends nothing. The watch applies a group
  when `nonce != __mirror_nonce__` and the keys differ (`!=`, not `>`: a reset iPhone store
  restarts its nonce), then reloads its timelines.
- **Watch → iPhone**: `{v: 1, outbox: {g: {seqStart, envelopes}}}`, the whole unacked
  outbox; envelope `i` is seq `seqStart + i`, a `$tap` carrying the raw tap.
- **Exactly once**: under the store lock, the iPhone appends envelopes with seq above
  `__watch_applied_seq__` to `pending_actions` and moves the seq in the same write. Malformed
  envelopes are dropped (their seq is consumed); the group must be a `group.*` id. A
  replayed or duplicated context has nothing above the seq and changes nothing.
- **Ack**: the iPhone context carries `ack[g]`; the watch drops envelopes up to it and sends
  its smaller outbox. A repeated ack drops nothing.
- **The resent stamp**: an outbox with nothing new means the watch missed the iPhone's
  latest context. Because `wcd` drops a context equal to the last one, the iPhone sends it
  again with a `resent` stamp (ms) that the watch ignores.
- **Seq starts at the wall clock**: a new outbox numbers from the clock in ms, so a
  reinstalled watch app (outbox gone) still numbers above what the iPhone applied. Ceiling:
  a watch clock set backwards across a reinstall; an epoch field fixes it if it matters.

`tests/fixtures/watch/mirror.json` and `outbox.json` pin the format for both sides. The
plugin package (iOS 13) cannot import TauriWidgets (iOS 17), so each side owns its own
direction: the iPhone builds the mirror and parses outboxes, the watch applies mirrors and
builds outboxes. Both copies of the prefix list are checked against the fixture.

### The iPhone is the authority

A watch `set` tap is applied to the replica at once (instant redraw) and forwarded as a raw
`$tap`. The iPhone applies it through `onWidgetAction` → `apply_widget_tap`, like a queued
iPhone tap, and mirrors the result back; that replaces the watch's value. An unrelated
mirror arriving before the tap's result briefly rolls the watch back; it converges.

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
  watch tap → `pending_actions` once with the iPhone app down and the watch offline, ack,
  redelivered context).
- `scripts/sh/watch-render.sh`: the watch families rendered in the watch simulator.

## Consequences

- Opt-in (`plugins.widgets.watch`, `init-ios --watch`). The plugin becomes the app's only
  `WCSession` delegate: apps that use WatchConnectivity themselves must not enable it.
- `getWatchStatus()` reports `supported`, `paired`, `watchAppInstalled`, `mirroring` and
  `lastError` (`payloadTooLarge`: the context size limit is undocumented; images never
  travel).
- Delivery timing is the system's. A suspended watch app sends its taps at its next launch
  or background task; no background refresh is scheduled.
- Not verified on device: delivery timing, suspended-app taps, Live Activity content on the
  watch, CarPlay, the tinted / vibrant and corner looks.
- Left out until asked: watchOS 26 controls, `RelevanceConfiguration`, watch widget push,
  the curved corner label, instance (AppIntent) widgets on the watch,
  `transferCurrentComplicationUserInfo`.
