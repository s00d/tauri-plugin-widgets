# ADR 0001: One render-time contract with four ports

Status: Accepted

## Context

Until 0.7 a widget showed exactly the JSON the app last wrote. Anything time- or
device-dependent (a schedule, the device language, fresh data) needed the app running to
rewrite the config. WidgetKit, Glance, the desktop webview and Adaptive Cards draw from
four codebases in four languages; a feature in one of them drifts from the others.

## Decision

`WidgetConfig` gains `entries`, `strings`, `defaultLocale`, `data` and `source`. Each
renderer runs the same **resolution** on the stored JSON right before decoding, with what
only the device knows (time, locale, placement, fetched data):

1. active entry: last `at <= now`, per size family;
2. placeholders in every string: `{{t.key}}`, `{{data.path}}`, `{{locale}}`, `{{instance}}`;
3. output keeps only `version` and the size families, so existing decoders are untouched.

`src/resolve.rs` is the reference. `widget-src/resolve.ts`, `swift/…/Resolve.swift` and
`android/…/Resolve.kt` are line-by-line ports. `tests/fixtures/resolve/*.json` (config,
context, expected output, next change, source request) run in all four test suites; a
contract change starts with a fixture.

Resolution works on JSON values, not typed models, so it needs no codegen and survives
unknown fields.

## Consequences

- Placeholders fill **strings only**. `"value": "{{data.p}}"` would fail typed decoding on
  the host; numeric binding is left out until there is demand (upgrade path: resolve
  before the host's typed parse, accept string-or-number in the schema).
- Locale fallback order and number formatting (`21.0` → `21`, like JavaScript) are part of
  the contract and fixed by fixtures; a port that formats differently fails its tests.
- **A whole float is an integer** wherever the contract reads an integer (`entries[].at`,
  `repeat.limit`, `requires.resolve`, `source.refreshMinutes`, …): `500.0` counts as `500`,
  as in JavaScript, which cannot tell them apart. A fractional value (`500.5`) is invalid: the
  field is ignored or takes its documented default, as for any bad value. Every port follows this (Rust once dropped whole
  floats via `as_u64`, Kotlin for `at` / `refreshMinutes`); `tests/fixtures/parsing/*-whole-float.json`
  and `*-fraction.json` pin it in all four suites. A whole number is **0 to 2^53 − 1**
  (`Number.MAX_SAFE_INTEGER`, the largest integer JavaScript holds exactly); a larger one is a
  bad value like any other (`parsing/whole-number-bounds.json`, `requires-huge.json`).
- **The store gate is lenient too.** `set_widget_config` parses a typed `WidgetConfig`, but
  a bad value never rejects the config: top-level fields take their default
  (`src/models/lenient.rs`), an entry without a valid `at` is dropped (resolution ignores
  it anyway), `strings` values that are not strings are kept as the text `{{t.key}}` prints,
  and anything that is not a valid known element (an unknown `type` from a newer version, a
  known one with a bad field, a non-object family root) is `WidgetElement::Unknown` and stored
  exactly as sent. `validate_config` reports each such element as a warning, never an error.
  Hard errors stay only for what is not a config at all (not a JSON object, a file over the
  size limit). The resolve and parsing corpora run through the typed gate in the Rust suite.
  Known elements still drop fields the typed model does not know; `use` keeps every key as a
  template-root override.
- **Objects and arrays in text** (`{{data.obj}}`) print as one canonical JSON text in every
  port: keys sorted by UTF-16 code units, numbers as JavaScript prints them, strings escaped
  like `JSON.stringify` (no `\/`), no spaces (`resolve/text-json.json`).
- **One color grammar** for every `ColorValue` string in all renderers (Apple, Android,
  desktop): `#RGB`, `#RGBA`, `#RRGGBB`, `#RRGGBBAA` (alpha last, any hex case), the
  documented named colors (exact spelling) `label`, `secondaryLabel`, `tertiaryLabel`, `systemBackground`, `secondarySystemBackground`, `separator`, `accent`, `systemRed`, `systemGreen`, `systemBlue`, `systemOrange`, `systemYellow`, `systemPurple`, `systemPink`, `systemGray`, and `transparent`. Anything else (CSS names,
  `rgb()`, no `#`, a wrong length) is invalid: the field is unset and the element's own
  default applies (no black). A light / dark pair with an invalid side is unset as a whole.
  `tests/fixtures/decode/colors.json` runs in Swift, Kotlin, the desktop TS renderer and the Rust
  Adaptive Card transpiler.
  Size and enum decoding have no shared corpus yet (decoder codegen is a separate item).
- **Activity templates** resolve like `resolve_fields`: the template's own `strings` /
  `templates` / `defaultLocale` are its scope and an element slot is a family root (a false
  root `when` drops it); `tests/fixtures/activity/` runs in Rust, Swift and Kotlin.
- Scheduling differs per OS (WidgetKit timeline, Android inexact alarm, desktop timer,
  host rebuild for the Widgets Board) — see the capability matrix.
