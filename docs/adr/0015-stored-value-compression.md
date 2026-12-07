# 0015 — Every stored value compressed, one codec per port; timeline entries that carry only values

Status: Accepted (2026-12-07). Supersedes [0008](0008-defaults-lifecycle-assets-secrets.md) §7
(compact activity payload). Design: `target/research/compression-design.md`.

## Context

- **Configs are large.** The 19 example presets weigh 2.72 MB as plain JSON. Analog Clock and
  Live Metrics alone are about 450 KB each. A timeline repeats the whole layout in every entry.
- **One medium refused them outright.** With every preset in one group, the Apple Watch
  context is over its own 1 MiB cap (`WATCH_CONTEXT_MAX_BYTES`), so it was not sent at all.
- **The store is read on every redraw.** WidgetKit, Glance and the Board read the whole
  store map to find the freshest copy (0011), and then parse it.
- **Activities had a second format.** 0008 §7 compressed content states only above 1536 bytes
  (`COMPACT_THRESHOLD`), in four separate implementations.

## Decision

### 1. One envelope, always

Every value a writer stores or sends, on every port and medium, is the envelope:

```
{"n":<byte length of the UTF-8 plain text>,"z":"<RFC 4648 base64, padded, of a raw deflate stream (RFC 1951)>"}
```

- **Where it applies:**
  - the `widget_data.json` map;
  - UserDefaults;
  - SharedPreferences;
  - the Windows store file;
  - the Apple Watch and Wear mirrors (they carry values byte for byte);
  - every activity content state, from the plugin and from the `push/` crate.
- **No size threshold.** `COMPACT_THRESHOLD` is deleted. A 2-byte value is an envelope too.
- **Format of the written bytes.** `n` comes first. Writers build the bytes by concatenating
  strings, so that no serializer escapes `/`. Readers parse JSON.
- **Granularity is one value, never a whole file.** Each medium keeps its container, and only
  the values inside it change. In memory, a map holds stored values. A writer encodes once,
  when it sets the value. Rewriting a whole map never deflates again.
- **Deflate level.** Each port uses its best level:
  - Rust `miniz_oxide` 9;
  - Apple `COMPRESSION_ZLIB` (raw deflate);
  - Kotlin `Deflater(BEST_COMPRESSION, nowrap)`;
  - .NET `CompressionLevel.SmallestSize`.

  The output bytes differ between ports by design. Only decoding is compared across ports.

### 2. One read rule, strict, in every port

A reader classifies each value as `Plain`, `Inflated(text)` or `Broken`:

- **Plain.** The value is not envelope-shaped: it is not a JSON object with exactly the keys
  `n` and `z` and nothing after it. The reader returns it as written. This covers 0.8.0
  stores and older push servers, so nothing migrates.
- **Inflated.** The value is envelope-shaped and passes every check:
  - `n` is an integer in `0..=max`;
  - `z` is valid base64;
  - inflating into an `n+1` buffer gives exactly `n` bytes;
  - those bytes are valid UTF-8.
- **Broken.** The value is envelope-shaped but fails a check. It is an error:
  - `getItems` and `getWidgetConfig` fail;
  - a renderer treats the value as unreadable (no config, so the placeholder);
  - an activity state is rejected.

  A reader never returns a broken envelope's raw text.

Each port decodes lazily, through one accessor that its store layer owns:

| Port | Accessor |
| --- | --- |
| Rust | `codec`, `store::StoredValue` |
| Swift | `TauriCodec` (`map.text`) |
| iOS plugin | its copy, `TauriPluginCodec` |
| Kotlin | `WidgetCodec`, `WidgetStoreKeys.read` / `put` |
| C# | `WidgetCodec.Readable` |

A redraw therefore decodes only the values of the placement it draws. The Kotlin inventory
test fails on any raw store read or write outside these accessors.

### 3. Limits

| Name | Value | Rule |
| --- | --- | --- |
| `MAX_STORED_VALUE_BYTES` (new) | 4 MiB of plain text | Writers refuse more (an error, never a truncation). Readers reject an envelope whose `n` is over it. |
| `MAX_INFLATED_BYTES` | 64 KiB | The cap for an activity request. Unchanged. |
| `MAX_ACTIVITY_BYTES` | 4096 | Checked on the final bytes, so on the envelope (0011 A1). Unchanged. |

All three are generated into every port (`pnpm codegen`).

Platform limits checked against primary sources (2026-12-07):

| Medium | Limit | Source |
| --- | --- | --- |
| ActivityKit content state (local and push) | 4 KB | [Apple, Displaying live data with Live Activities](https://developer.apple.com/documentation/activitykit/displaying-live-data-with-live-activities) |
| APNs payload | 4096 bytes | [Apple, Generating a remote notification](https://developer.apple.com/documentation/usernotifications/generating-a-remote-notification) |
| FCM message | 4096 bytes | [Firebase, Set message type](https://firebase.google.com/docs/cloud-messaging/customize-messages/set-message-type) |
| Binder transaction | 1 MB per process | [Android, TransactionTooLargeException](https://developer.android.com/reference/android/os/TransactionTooLargeException) |
| Wear `DataItem` | 100 KB | [Android, Sync data items with the Data Layer API](https://developer.android.com/training/wearables/data/data-items) |
| WorkManager `Data` | 10240 bytes (`MAX_DATA_BYTES`, read from the AAR with `javap`) | [androidx.work.Data](https://developer.android.com/reference/androidx/work/Data) |
| WatchConnectivity context | no published number, only `WCError.payloadTooLarge` | [Apple, payloadTooLarge](https://developer.apple.com/documentation/watchconnectivity/wcerror/code/payloadtoolarge) |

### 4. Contract v5: entry `values` and the `{{entry.…}}` root

Compression fixes storage and transport. It does not fix the decoded size or the parse time.
For that, contract v5 adds `values`:

- **Where `values` goes.** On the config, and on each timeline entry. An entry that carries
  only `values` keeps the base layouts.
- **What `entry` reads.** `entry` is a typed root, like `data`: it keeps the JSON type in
  `bind`, `when` and `repeat.each`, and `{{entry.path}}` reads it.
  - With an active entry, `entry` is that entry's `values`, whole. They are not merged with
    the config's `values`, and nothing falls back to them.
  - Before the first entry, `entry` is the config's own `values`.
- **Shadowing.** A loop variable named `entry` shadows the root.
- **Version.** `CONTRACT_VERSION` is 5. A config that uses `entry` sets
  `requires: { resolve: 5 }` and a `fallback`.
- **Ports.** It is implemented in `src/resolve.rs`, `widget-src/resolve.ts`, `Resolve.swift`
  and `Resolve.kt`, against the shared `entry-values*` fixtures.
- **Presets.** The example's `ticking()` presets now write their layouts once and step their
  values. Analog Clock and Live Metrics are rebuilt on `ticking()`. Their times and cadences
  are unchanged, and every preset resolves to the same output as before at the fixture clock
  (`expected` and the tap fixtures are identical).

## Measurements

The 19 example presets, compact JSON (`target/audit/measure.py`). Logs:
`target/logs/measure-before.log` and `target/logs/measure-after.log`.

| | plain | stored (envelope) |
| --- | --- | --- |
| Before (all presets) | 2,719,195 | 140,457 |
| After v5 presets (all) | 1,101,987 | 107,956 |
| Analog Clock, before / after | 452,189 / 110,382 | 11,319 / 7,675 |
| Live Metrics, before / after | 456,517 / 41,797 | 12,451 / 5,614 |

- **Size.** A store holding every preset falls from 2.72 MB to 108 KB, so the Apple Watch
  context fits its 1 MiB cap again.
- **Parse time.** On the decoded side, Analog Clock went from 4.2 ms to 1.1 ms and Live
  Metrics from 4.1 ms to 0.42 ms (CPython).
- **Analog Clock binds whole lists.** Each entry's `values` carry every face's hands as a
  whole `elements` list, bound with `bind: { elements: "entry.<face>" }`. The typed config
  keeps `bind` on elements only, not on single draw commands.

Push payloads against 4096 bytes (`target/audit/push_sizes.py`, `target/logs/push-sizes.log`):

| Fixture | Plain content | Envelope | Escaped in APNs | Payload before | Payload after |
| --- | --- | --- | --- | --- | --- |
| `apns-start` | 532 | 408 | 414 | 932 | 720 |
| `fcm-start` | 532 | 408 | 414 | 792 | 580 |
| `compressed-content` | 2089 | 825 | 831 | | |
| `escaped-near-limit` (4062 plain, 4096+ escaped) | 4062 | 117 | 123 | | |

- **Every push fixture is now smaller.** Even a 500-byte state saves about 120 bytes.
- **The 4096-byte check counts the escaped envelope.** Text that does not compress (ids,
  hashes) still runs out near 3 KB of plain text, because base64 adds 33 %.

## Consequences

- **Stale Windows provider.** `init-windows` copies the C# template into the app and never
  refreshes it. An older copy shows broken cards after the plugin update. Mitigations:
  - the provider stamps `TemplateVersion` (2);
  - `doctor` names a stale copy and the fix, `init-windows --force`;
  - `init-windows` copies every `.cs` file;
  - the CHANGELOG marks it Breaking.
- **Downgrade.** An app taken back to 0.8.0 over an envelope store reads `{"n","z"}` text, and
  its widgets break until it rewrites its configs. This cannot be mitigated without a store
  flag. It is documented.
- **Rollout of pushes.** Apps and extensions on 0.8.0 cannot read an enveloped content state.
  Ship the app update before the push server moves to this crate version.
- **Truncated deflate on Apple.** `COMPRESSION_ZLIB` decoding through `compression_decode_buffer`
  does not report a truncated stream. The `n+1` buffer and the exact-`n` check catch it: a
  short result is `Broken`. The shared vector `inflates shorter than n` pins that rule in
  every port.
- **Watch blobs stay plain bytes.** Images and fetched responses travel as Assets or chunks,
  and they are not text values. The envelope applies only to the mirrored store values.
- **4 MiB is a new hard limit.** A config over it now fails to write. Before, no limit existed.
- **Two Swift copies.** The TauriWidgets package and the iOS plugin each have a copy of the
  codec, and the `push/` crate has its own. The shared vectors keep them in line:
  - `tests/fixtures/codec/vectors.json`;
  - the legacy and mixed stores;
  - `example-stored.json`;
  - each port's `by-<port>.json`, written by that port and decoded by the Rust reference.
- **A reader is lenient only about valid JSON.** The parsers differ, so the shape test is only
  as strict as each port's JSON parser. Kotlin's `org.json` also accepts single quotes. That
  matters only for text that no writer produces.
