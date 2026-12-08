# Testing

Behaviour is tested the way it is used: the plugin through its IPC commands as a webview
calls them, the push crate as a server talks to APNs / FCM, a renderer the way a host draws
it. Tests go through the public API; what the public API cannot reach stays in `src/` with
a first line that says why.

## Kinds

| Kind | What | Example |
| --- | --- | --- |
| **model** | Random action sequences (or inputs) run against the real code and against a small reference model of the rules. The model predicts every result, error kind and event; the state is checked after **every** step. Invalid actions are part of it. A step that cannot be observed in the current state is skipped by the model, not filtered out by the generator. On failure the tool shrinks to the shortest sequence. | Rust `tests/it/model_ipc.rs` (proptest `TestRunner`, `failure_persistence: None`), TS `tests/unit/model_state.test.ts` (fast-check `fc.commands`), Swift `ModelState` (swift-property-based), Kotlin `ModelWidgetState` (Kotest `checkAll`) |
| **story** | One user journey per test, start to end, with a `Given / When / Then` doc comment. Every step's observable result is checked, not one function. | Rust `tests/it/story_island_lifecycle.rs`, push `story_apns.rs`, TS `story_resolve.test.ts`, Swift `StoryTransport`, Kotlin `StoryWidgetState`, C# `StoreTests` |
| **corpus** | Shared vectors and goldens: the resolve / parsing fixtures every port runs, the activity push fixtures, Adaptive Card snapshots, render goldens, generated files that must match. | Rust `tests/it/corpus_resolve.rs`, TS `corpus_resolve.test.ts`, Swift `CorpusResolve` / `CorpusRender`, Kotlin `CorpusResolve` / `CorpusGeometry`, Playwright `render.spec.ts` |

## Rules

- Compare values, states, events and **error kinds**, not message texts (except where the
  text is the contract, e.g. a validation message the docs quote).
- A regression is a new step in a story or a case the model now generates, never a new
  one-function test.
- No timing: no sleeps, no real-time limits, no poll-until-timeout as synchronisation.
  Wait for events (a channel, a fake server's request log). Timed work (island hover,
  delayed dismissal, tap poll, listener-gate fallback, source refetch, position saves) is a
  scheduler job on the injected clock: it runs when the test advances the clock past it
  (`test_support::advance` / `pending`, [ADR 0012](docs/adr/0012-core-structure.md)); push
  token lifetimes run on a hand-moved clock.
- Every case starts clean; what a case leaves behind is removed in `Drop` / `defer` /
  `Dispose`. Test processes never share a store: each has its own sandbox, its own
  `StorePaths` (incl. `defaults_file` instead of the machine-wide `UserDefaults` suite) and
  the app's own default group ([ADR 0011](docs/adr/0011-store-and-delivery-fixes.md#test-isolation)).
- **Flaky = broken.** A test that fails even 1 run in 100 is a bug to root-cause in the
  code or the test. No retries (nextest, Playwright `retries: 0`), no quarantine, no raised
  timeouts. `.config/nextest.toml` only bounds how long a hung test takes to fail.
- A named filter that matches zero tests is a failure, not a pass:
  `scripts/sh/require-tests.sh` wraps every filtered run in CI and in `package.json`.
- Shared fixtures are one contract for every port: a contract change starts with a fixture
  under `tests/fixtures/resolve/` or `tests/fixtures/parsing/` (a fixture may list the
  `platforms` it applies to).
- Mutation testing, not coverage counts, says whether tests check results. Mutators run
  locally only, one at a time, cargo-mutants without `-j`
  ([ADR 0016](docs/adr/0016-mutation-testing-local.md), `pnpm mutants:rust|js|kotlin|swift`).
- Logs of long runs go in full to `target/logs/<task>.log` (Rust) or
  `node_modules/.cache/logs/<task>.log` (JS), never truncated.

## Fakes

- **Quick-action shell**: every test app is built with `init_with_store_paths_and_shell` (a
  `NoShell`, or the story's recording fake via `App::clean_with_shell`), so no test reaches the
  real jump list or Dock menu.
- **Plugin app** (`tests/it/common/mod.rs`): Tauri `MockRuntime` with the plugin, the real
  ACL built from `permissions/`, IPC helpers shaped like the JS API (camelCase JSON through
  `get_ipc_response`), a channel of the plugin's events and a per-process store sandbox
  passed through `init_with_store_paths`.
- **Log capture** (`tests/it/common/log.rs`): every `log` record copied into the
  subscribers' channels; capability warnings are compared by slot name, not text.
- **Virtual clock and fake cursor** (`tests/it/common/island.rs`): time moves only when the
  test advances it, and an advance runs the scheduler jobs that fall due in it.
- **macOS store files** (`tests/it/common/macos.rs`): the extension's view of the App Group
  files (plain `fs`), for the host / extension stories.
- **Push server** (`push/tests/it/common/mod.rs`): one in-process server plays APNs, FCM
  and the OAuth token endpoint; a hand-moved clock drives provider / OAuth token lifetimes.
- **Swift**: `StoreSandbox` (temp App Group / container files; `WIDGET_DEFAULTS_DIR` makes
  `TauriDefaults.suite` a plist per suite in the sandbox instead of the machine-wide
  `UserDefaults` suite; `restore()` fails the test if a real suite of its group has a
  domain), an injectable `tick` for `awaitHostAnswer`, `ImageRenderer` / `NSHostingView` for
  goldens. The iOS plugin's `takeOpenControl` takes an `OpenControlSlot` (in-memory fake in
  `StoryQuickActions`). A named suite always leaves `~/Library/Preferences/<suite>.plist`
  (cfprefsd rewrites it, emptied, after `removePersistentDomain` and a delete), so the two
  tests that do use a real suite (`StoryTransport/testRealUserDefaultsSuiteLeavesNoFile`,
  `testUserDefaultsChain`) name it by an absolute temp path and remove the folder.
- **Kotlin**: Robolectric (SDK 24, 26, 31, 34, 35 per `@Config`; pixel tests 26+), `RenderHarness` bitmaps,
  Kotest `checkAll` / `Arb` for the models.
- **TypeScript**: the Rust `resolve_stdin` binary as the oracle for the parity model,
  `mockIPC` from `@tauri-apps/api/mocks`, the real `adaptivecards` 3.0.6 and
  `adaptivecards-templating` 2.3.1.

## Layout

| Where | Runner | Kinds |
| --- | --- | --- |
| `tests/it/` | the plugin's **only** Rust test binary (`cargo test --test it`), `main.rs` declares `model_*`, `story_*`, `corpus_*` | all three |
| `src/**` `#[cfg(test)]` | `cargo test --lib`; only modules over private items, each with a "Stays in src" first line | unit |
| `push/tests/it/` | the push crate's only test binary | model, story, corpus |
| `tests/unit/` | vitest (`vitest.config.ts`); `jsx-types/`, `typed-types/`, `typed-register/`, `typed-activity/`, `typed-perf/` are `tsc` fixtures | model, story, corpus |
| `tests/cli/` | `node --test` against `dist-cli/` | story |
| `tests/desktop/` | Playwright (Chromium), goldens in `tests/golden/{desktop,linux-chromium,windows}` | corpus, story |
| `swift/Tests/TauriWidgetsTests/` | `swift test` in `swift/` (XCTest + swift-testing) | all three |
| `ios/Tests/PluginTests/` | `xcodebuild test` in `ios/` on an iOS Simulator (the iOS plugin bridge; Tauri's API needs UIKit) | story |
| `tests/ios-ui/` | XCUITest on a Simulator (`scripts/sh/ios-activity-uitest.sh`, `ios-quick-actions-uitest.sh`); `DeviceUITests` on a paired iPhone (`scripts/sh/ios-device-uitest.sh`); `WatchRenderTests` on a watchOS Simulator (`scripts/sh/watch-render.sh`, goldens in `tests/golden/watchos`); `WatchPhoneHost` / `WatchHost` / `WatchUITests` on a paired iPhone + Apple Watch Simulator (`scripts/sh/watch-e2e.sh`) | story, corpus |
| `android/src/test/` | Gradle `:testDebugUnitTest` (Robolectric) | all three |
| `android/wear-phone/src/test/`, `android/wear/src/test/` | Gradle `:wear-phone:testDebugUnitTest`; the standalone watch build `-p wear testDebugUnitTest` (Robolectric, goldens in `tests/golden/wearos`; tiles per host OS in `tests/golden/wearos/<os>`, `<os>` = `macos` / `linux` / `windows`). Shared fakes (`WearFakes.kt`: manual executor, clock, in-memory Data Layer with links per node; `WearRig.kt`: one phone + N watches over it) live in `android/core/src/test` | story, corpus |
| `tests/wear-e2e/` | the phone / watch hosts of `scripts/sh/wear-e2e.sh` (emulators, `-PwearE2e`) | story |
| `templates/windows-widget/WidgetProvider.Tests/` | xUnit, `dotnet test` (Windows: NTFS semantics) | story |
| `fuzz/` | cargo-fuzz target `config` (resolve, normalize, AC, rasterize on untrusted JSON) | fuzz |

## Running

```bash
# Rust: everything (CI: --profile ci, JUnit in target/nextest/ci/junit.xml)
cargo nextest run --all-features
cargo test --lib                                     # the few src/ modules
cargo test --doc --all-features                      # doctests (nextest skips them)
cargo nextest run --all-features -E 'test(/^story_island::/)'   # one area
bash scripts/sh/require-tests.sh cargo test --all-features --test it corpus_capabilities::

# Push crate
(cd push && cargo test --locked)

# TypeScript / CLI / desktop
pnpm test:unit                                       # vitest
pnpm build && pnpm test:cli                          # node --test tests/cli/*.test.mjs
pnpm test:desktop                                    # Playwright, host OS goldens
pnpm test:desktop:linux                              # the CI image's Chromium (Docker)
pnpm test:geometry                                   # Android vs desktop geometry gate
pnpm typecheck

# Swift
pnpm test:swift                                      # cd swift && swift test
pnpm test:ios:visual                                 # CorpusRender/testIosCases
pnpm test:macos:visual                               # CorpusRender/testMacCases
pnpm test:macos:transports                           # Rust story_transports + Swift StoryTransport
# iOS plugin bridge (Tauri's API package is checked in at .tauri/tauri-api; it imports UIKit,
# so `swift test` on macOS cannot build it)
(cd ios && xcodebuild test -scheme tauri-plugin-widgets -destination 'platform=iOS Simulator,name=iPhone 17')
bash scripts/sh/ios-activity-uitest.sh               # Lock Screen activity, Simulator
bash scripts/sh/ios-quick-actions-uitest.sh          # Home Screen quick actions, cold + warm, Simulator
bash scripts/sh/watch-render.sh                      # watch accessory families vs tests/golden/watchos, watchOS Simulator
WATCH_PAIR=<pair udid> bash scripts/sh/watch-e2e.sh  # iPhone + Apple Watch Simulator pair: mirror, taps, images, secrets, controls
IOS_DEVICE=<udid> bash scripts/sh/ios-device-uitest.sh  # the example app on a paired iPhone, by hand (build the .ipa first)
bash scripts/sh/typecheck-controls.sh                # CLI-generated controls Swift vs iOS 17 / macOS 14
PACKAGE=<app id> ANDROID_SERIAL=emulator-5554 bash scripts/sh/android-controls-story.sh  # QS tiles + shortcuts, emulator only, by hand

# Android (JDK 17/21). Needs the `:tauri-android` project, as CI copies it:
mkdir -p android/.tauri && cp -R "$(dirname "$(cargo metadata --format-version 1 | jq -r '.packages[] | select(.name=="tauri") | .manifest_path')")/mobile/android" android/.tauri/tauri-api
pnpm test:android                                    # :testDebugUnitTest, :wear-phone, -p wear (Robolectric SDK 24-35)
pnpm e2e:wear                                        # phone + watch emulators paired headless (scripts/sh/wear-e2e.sh)
bash scripts/sh/android-gradle.sh :lintDebug         # NewApi below minSdk etc., abortOnError

# Windows widget template (on Windows)
dotnet test templates/windows-widget/WidgetProvider.Tests/WidgetProvider.Tests.csproj -c Release
```

Recording goldens after an intended change: `UPDATE_SNAPSHOTS=1` (Rust snapshots, Adaptive
Card v2 cases), `GOLDEN_RECORD=1 CASE=<name>` (Swift), `pnpm test:android:update`,
`pnpm test:desktop:update`. With `CI` set a missing golden fails.

CI (`.github/workflows/ci.yml`): `test` (clippy `-D warnings`, nextest (lib + `tests/it`),
doctests, `check:codegen` and docs drift, `corpus_capabilities`, TS unit, CLI), `msrv`
(`cargo +<rust-version> check --locked`, plugin and push crate), `macos` (nextest on
macOS: the macOS-only store / transport modules), `push`, `windows` (cargo test, template
build, `dotnet test`), `ios-build`, `mobile-targets`, `playwright`, `swift` (+ the packaged
Swift packages, `scripts/sh/check-packaged-swift.sh`), `android` (`:lintDebug`,
`:testDebugUnitTest`, Robolectric jars cached).

## Inventory

`pnpm check:testing` (CI) checks the Rust tables against the code: every test a row names
exists, and every `tests/it` / `push/tests/it` module has a row.

### Rust `tests/it` (`cargo test --test it`)

| Module | Kind | Tests |
| --- | --- | --- |
| `model_ipc` (desktop) | model | `plugin_follows_the_model_over_ipc` (every IPC command, valid and invalid args), `concurrent_state_increments_are_all_kept`, `queued_envelopes_follow_their_streams` (two pages; a page reload re-gates its streams), `state_tap_waits_for_its_listener`, `placement_keys_most_specific_first`, `active_placements_from_receipts_and_windows`, `listener_gate_holds_each_stream_until_ready_or_fallback`, `controls_follow_the_model_over_ipc` (ADR 0010: `set_controls` / `get_controls` / `reload_controls` / `set_quick_actions` / `get_quick_actions` and control taps against a manifest in plugin config; error kinds in the documented order, `Unsupported` off macOS, jump-list warnings); `plugin_follows_the_model_over_ipc` also sets / deletes secrets (valid and invalid names and values) and fails when a sent secret value shows up in any answer, event, log line or file but the secret store; `fetches_follow_the_model` (feature `image-prefetch`: refreshes with held answers, out-of-order completions, clock moves, refused windows; stored `fetched:` is the newest fetch's, `Fetch` jobs, no request from a refused window); the main model also ends activities with a delay (`Advance`, pending `DismissActivity` jobs, no store keys of a gone activity) and re-enters from a lifecycle listener (every event once); `a_delayed_end_follows_the_model` pins the delayed end |
| `model_lifecycle` | model | `diff_follows_the_reference_model` (pure `lifecycle::diff` vs a per-key reference + replay), `ipc::lifecycle_follows_the_model_over_ipc` (desktop: windows opened / closed / resized / reconfigured, listeners added / removed, wakes, restarts, invalid group / listener; events and the ack file after every step) |
| `model_state` | model | `state_layers_follow_the_model` |
| `model_store` (macOS, Windows) | model | `host_and_extension_follow_the_model`, `concurrent_increments_are_all_kept` |
| `model_resolve` | model | `resolve_keeps_version_and_strips_meta`, `next_change_is_strictly_future_and_nothing_changes_before_it`, `upcoming_is_sorted_unique_bounded`, `data_values_are_not_interpolated_again`, `resolve_is_idempotent_on_its_output`, `widget_config_roundtrip_is_stable`, `plain_http_only_reaches_loopback`, `env_behaves_as_data`, `missing_env_key_is_falsey`, `set_never_writes_env` |
| `model_activity` | model | `default_layout_follows_the_model`, `own_fields_override_template`, `size_check_counts_final_content_state`, `content_state_round_trips`, `timer_dates_are_iso8601_utc` |
| `model_trace` | model | `trace_store_follows_the_model`, `flushed_event_wire_format` |
| `model_receipt` | model | `receipt_store_follows_the_model`, `receipts_survive_a_restart_through_the_file`, `untimed_receipts_are_stamped_and_count_as_live` |
| `model_codec` | model | `pack_then_text_is_identity`, `unpack_classifies_any_input` (ADR 0015: any text round-trips through the envelope; any input, near-envelopes included, is plain, an envelope or broken, never a panic) |
| `model_apply` | model | `throttle_and_hash_follow_the_model`, `throttled_reload_on_the_wire` |
| `model_ids` | model | `validators_match_reference_models`, `group_resolution_matches_the_model`, `rejections_name_the_bad_value` |
| `model_images` | model | `images_follow_the_model` (`ImageStore` vs a reference: preload data / url / svg / junk, clear, restart, crash before / after the rename; files, index order, cap and `read` after every step) |
| `story_acl` | story | `default_permission_allows_every_command_but_the_file_reader`, `renderer_set_is_what_widget_windows_call` (`widgets:renderer`, the widget windows' set), `commands_denied_without_permission` |
| `story_activity_small` | story | `jsx_small_slot_template_resolves`, `small_slot_travels_alone_within_the_shared_budget`, `templated_small_stays_out_of_the_layout` |
| `story_config_file` | story | `preset_files_are_applied`, `bad_paths_are_rejected_alike` (blank, device, directory, missing, outside, symlink, `..`, not a config: one error, nothing stored), `default_permission_does_not_read_files` |
| `story_config_pipeline` | story | `parse_normalize_validate_transpile`, `semantic_colors_expand_through_every_layout`, `text_style_and_stack_spacing_become_explicit`, `image_url_prefetch_degradation_by_platform_and_data`, `config_warnings_by_platform`, `icon_lookup_then_svg_then_png`, `bad_values_are_defaults_and_warnings`, `unknown_fields_of_known_elements_are_reported`, `command_and_rust_api_share_one_write_path` |
| `story_env_render` | story | `env_switches_branches` |
| `story_stored_values` | story | `a_0_8_0_store_reads_and_only_the_written_value_becomes_an_envelope`, `a_mixed_store_reads_and_a_broken_envelope_is_an_error`, `a_value_over_the_limit_is_refused` (ADR 0015 on the real store file) |
| `story_board` | story | `a_board_set_tap_without_the_app_writes_state_and_redraws_the_card`, `a_board_card_picks_the_entry_by_time_and_names_the_next_change`, `a_running_timer_names_the_next_board_tick`, `a_board_countdown_shows_minutes_that_stay_true_until_the_next_redraw`, `no_board_card_stacks_stretch_images_in_a_column`, `a_board_tap_reading_state_queues_behind_an_untaken_action`, `a_board_tap_writes_its_placement_the_layer_the_app_answers_into`, `a_board_card_steps_through_values_only_entries` (Widgets Board helper mode: `board::card` / `board::tap`) |
| `story_render_safety` | story | `extreme_inputs_draw_finite_non_negative_geometry` |
| `story_store_bom` | story | `a_store_file_with_a_utf8_bom_still_reads` |
| `story_image_prefetch` | story | `remote_image_is_fetched_off_the_command_then_stored`, `a_newer_config_is_not_overwritten_by_the_landed_image`, `non_http_and_filled_images_are_left_alone` |
| `story_images` | story | `preload_read_clear` (over IPC: data / url (loopback) / svg, per-item errors, invalid key rejects the call, `widgetview` `/images/` serves then 404s after `clearImages`), `store_changes_reload_widgets_unless_skipped` |
| `story_island` (not Linux) | story | `island_lifecycle_with_events` |
| `story_island_lifecycle` (not Linux) | story | `delayed_dismissal_keeps_the_final_state_until_the_delay`, `expanded_island_collapses_when_the_cursor_is_away`, `activity_store_keys_go_at_end` (`config:` / `data:` / `stale:activity.<id>` gone at the end or after the delay, no job left), `restart_during_a_delayed_dismissal_keeps_the_new_run` |
| `story_activity_template_env` (not Linux) | story / corpus | `template_activity_resolves_with_env_at_render_time` (stored unresolved with `data:`, the window draw changes after `staleAt` on the test clock, the island view carries request + template), `activity_template_fixtures_match` (`tests/fixtures/activity-template/*.json`: content + default layout), `an_end_whose_final_content_names_a_missing_template_fails` |
| `story_macos_store` (macOS) | story | `both_sides_lock_the_shared_data_file`, `host_write_keeps_extension_state`, `every_reload_comes_after_the_writes_before_it` (each `widget-reload` sees the config on disk), `a_read_right_after_a_write_sees_it`, `a_source_refresh_makes_the_extension_cache_due` (`refreshWidgetSource` stamps `source-due:` on disk before its reload; throttled: no stamp, no reload), `a_secret_change_makes_the_extension_caches_due` (set / delete stamps every config naming the secret, not another, before the reload) |
| `story_store_unreadable` (macOS) | story | `an_unreadable_app_group_file_is_never_overwritten` (write → `Io`, bytes unchanged; repaired → the next write keeps every key) |
| `story_plugin_config` | story | `transport_spellings_in_conf_and_env`, `defaults_then_effective_transport`, `driver_choice_from_config`, `initial_groups_for_each_config_shape`, `default_group_belongs_to_the_app` |
| `story_scheduler` | story | `refetches_leave_one_fetch_timer`, `a_poll_source_runs_on_the_clock` (registered source on the test clock; unregistered → no job, no call), `board_rebuilds_leave_one_board_timer` |
| `story_render_size` | story | `size_fallback_then_board_branches_then_board_timeline` |
| `story_resolve_chains` | story | `timeline`, `localization`, `placeholders_and_bind`, `conditions`, `templates`, `data_source` |
| `story_quick_actions` (desktop) | story | `a_cold_start_action_waits_for_the_first_poll`, `a_warm_start_action_arrives_at_once` (`handle_args` with `--tauri-widgets-action`), `the_gate_fallback_delivers_after_ten_seconds` (the listener gate on the test clock: nothing at 9.9 s, once at 10 s), `the_shell_shows_static_then_dynamic_items` (a fake `QuickActionShell` in place of the jump list / Dock menu: static then dynamic, override by id, a failing shell keeps the stored list, invalid never shown), `the_tray_menu_routes_clicks` (`quick_actions::menu_entries` / `handle_menu_event`), `the_tray_follows_every_set` (`quick_actions::on_change`, the core of `attach_tray`), macOS: `set_controls_changes_the_stored_controls_in_one_locked_write` (unparsable `controls` → error, untouched; 200 `setControls` ‖ 200 extension writes, nothing lost), Windows: `the_tray_menu_has_the_shown_items` (`quick_actions::menu`; muda needs the main thread on macOS / GTK) |
| `story_taps` | story | `queued_taps_reach_the_app_once`, `a_native_tap_reaches_the_running_app_and_the_poller_stops_at_exit` (the `TapPoll` job on the test clock), `a_tap_with_a_bad_group_is_rejected`, `a_controls_state_starts_from_its_defaults`, `taps_before_a_redraw_chain` |
| `story_page_reload` | story | `a_reload_holds_taps_until_the_new_page_listens` |
| `story_transports` | story | `freshest_map_wins`, `file_driver_write_read_concurrent_and_recovery` (incl. Missing / Unreadable reads), `config_delivery_freshest_and_recovery`, `action_queue_clear_and_merge`, `a_drained_tap_is_not_delivered_again_from_a_sibling`, `auto_is_the_default_transport_and_probes_nothing` (`transport: "auto"` → container, no `__probe__`), `host_write_keeps_the_providers_newer_board_list` |
| `story_widget_lifecycle` | story | `placements_are_reported_once_across_listeners_and_restarts` (+ Windows: Board placements via `poll_once`), `a_listener_that_syncs_from_inside_the_event_does_not_deadlock` |
| `story_window_lifecycle` | story | `window_is_reused_then_closed` |
| `corpus_resolve` | corpus | `fixture_selection_rules`, `fixtures_match`, `parsing_fixtures_match`, `tap_fixtures_match` (`tests/fixtures/tap`) |
| `corpus_normalize` | corpus | `fixtures_normalize_without_panic`, `secret_fixtures_validate_and_fill` (`tests/fixtures/validate/secret-*.json`: validator kind + filled request, shared with the CLI, Swift, Kotlin) |
| `story_source_fetch` | story | `host_fetch_with_a_secret_header_and_refresh` (ADR 0008 §4–5: secret validation errors, 0600 store, host fetch with the filled header on a loopback server, `fetched:` + push, 60 s refresh throttle on the test clock, delete → `secret-missing` with the cache kept, secret in url / layout refused, refused host sends nothing, leak scan of every file, event, log, trace and diagnostics), `changing_a_secret_refetches_the_placements_that_name_it` (set → the naming placement fetches at once with the new value, another does not; delete → `secret-missing`, cache kept), `a_redirect_never_carries_the_secret_elsewhere` (302 to a second loopback server: it gets nothing, `sourceError: fetch-failed`), `secrets_go_only_to_listed_hosts`, `a_redirect_never_leaves_the_allowed_hosts`, `a_late_answer_to_an_older_fetch_is_dropped`, `a_listener_of_the_fetch_write_may_call_the_fetcher` |
| `corpus_adaptive_card` | corpus | `transpiled_card_passes_structure_check_and_broken_ones_fail`, `non_ac_nodes_flatten_or_rasterize`, `weather_small_matches_golden_or_writes_hint`, `v2_cases_match_snapshots`, `v2_mapping_details`, `timer_text_vectors`, `resolved_text_with_template_markers_is_escaped_for_the_board`, `fixtures_transpile_to_valid_cards` |
| `corpus_rasterize` (PNG steps: feature `rasterize`) | corpus | `svg_snapshots`, `elements_render_to_svg_then_png`, `solid_png_round_trips`, `zstack_badge_layout_and_frame` |
| `corpus_snapshot` | corpus | `core_and_extended_partition_element_types`, `core_layout_snapshot` |
| `corpus_codegen` | corpus | `every_element_type_reaches_every_emitter`, `native_decoders_are_generated_and_current`, `jsx_table_is_exhaustive_against_the_schema`, `jsx_element_files_are_generated_and_current`, `surface_types_follow_the_models` (`SURFACE_SPECS` vs the controls schema; `surface-types.ts`, `controls-manifest.v1.json` current), `surface_fields_reach_swift` (`Surfaces.swift` has every field, current), `kotlin_surface_fields_are_generated_and_current` (`render/Surfaces.kt`) |
| `corpus_capabilities` | corpus | `matrix_has_every_cell_and_renders_to_markdown`, `capability_matrix_doc_matches`, `capabilities_json_matches` |
| `corpus_complication` | corpus | `complication_fixtures_match` (`tests/fixtures/complication/*.json`, shared with Kotlin), `no_slot_no_complication` |
| `corpus_controls` | corpus | `display_fixtures_match` (`tests/fixtures/controls/*.json` through `resolve_control`), `manifest_fixtures_match` (`tests/fixtures/controls/manifest/*.json`: error kind or per-platform warnings), `placed_control_kinds_map_to_ids` (native `placed` JSON plus the extension's `control_placements` record to ids, instances and push tokens) |
| `corpus_images` | corpus | `board_follows_the_read_order` (`tests/fixtures/images/asset-order.json` through the Widgets Board inlining) |
| `corpus_wire` | corpus | `build_serialize_parse_and_walk_layouts`, `wire_format_unchanged`, `style_wire_spellings_and_defaults`, `color_and_padding_roundtrip` |
| `corpus_codec` | corpus | `vectors_decode_as_listed`, `every_port_encoder_decodes_here` (each port's `by-<port>.json`), `example_configs_read_back`, `legacy_and_mixed_stores_read` (`tests/fixtures/codec`) |
| `corpus_activity_push` | corpus | `push_fixture_is_valid_content`, `escaped_near_limit_fits_once_compact`, `compact_states_decode_or_are_rejected`, `corpus_files_are_all_read`, `set_in_slot_is_refused` (`set-in-slot.json`, the push crate runs it too) |
| `corpus_pending` | corpus | `pending_fixtures_match` (`tests/fixtures/pending/*.json` through `store::take_open`; Kotlin and iOS run them too) |
| `corpus_limits` | corpus | `generated_limits_equal_the_rust_values` (`src/limits.rs` vs the generated TS (×3), Swift (both packages) and Kotlin), `generated_kinds_name_every_error_kind_and_source_status` (`kinds.ts`), `native_refresh_outcomes_are_source_statuses` (Android `refreshNow`, iOS `refreshSource` answers) |
| `corpus_commands` | corpus | `every_command_is_async` (every `#[tauri::command]` in `src/commands/` is `async fn`, off the main thread) |

### Rust `src/` (`cargo test --lib`), private items only

| Module | Tests |
| --- | --- |
| `rasterize::helper_tests` | `helpers` |
| `image_prefetch::imp_tests` | `fetch_limits_types_and_mime_guess`, `url_lifecycle_fetch_cache_stale_failure`, `cache_eviction_disk_store_and_sweep` |
| `desktop::builtin_url_tests` | `query_encoding_and_activity_labels_are_reversible`, `encoding_label_and_slot_examples` |
| `desktop::island` | `screen_sources_and_macos_float`, `island_state_machine` |
| `desktop::placement` | `placement_keeps_the_offset_from_its_anchor`, `remembered_position_across_monitor_changes`, `window_config_to_native_modes` |
| `desktop::window` | `open_position_over_a_session`, `restored_only_when_grabbable_else_placed`, `window_modes_applied_over_reuse_and_platforms` |
| `desktop::notify` | `activity_text_then_show_without_backend`, `toast_progress_updates_in_place_and_reshows_when_gone` (fake `ToastHost`) |
| `desktop::dock_menu` (macOS) | `the_dock_method_is_added_once_and_never_replaces` (`class_addMethod` on fresh objc classes) |
| `error::tests` | `error_is_send_and_sync_by_its_fields` (no `unsafe impl`), `from_native_keeps_the_kind_and_the_wire_text` |

### Push crate `push/tests/it`

| Module | Kind | Tests |
| --- | --- | --- |
| `model_sender` | model | `sender_matches_model` (sends, widget and control reloads, clock moves, server / OAuth replies, provider swaps) |
| `story_apns` | story | `activity_start_update_end`, `widget_reload_shares_provider_token`, `rejected_pushes_and_expired_provider_token`, `broken_p8_key_fails_at_build` |
| `story_fcm` | story | `oauth_token_life`, `oauth_refusal_sends_no_message`, `broken_service_account_fails_at_build` |
| `corpus_fixtures` | corpus | `apns_start_is_the_fixture`, `fcm_start_is_the_fixture`, `compressed_start_is_the_fixture`, `rejected_compact_states_fail_the_reader_rule`, `reloads_are_the_fixture` (`apns-reload.json`: widgets / controls reload headers and body), `set_in_slot_is_refused` (`set-in-slot.json`: refused before sending) (`tests/activity-push/`) |

### TypeScript `tests/unit` (vitest)

| File | Kind | What |
| --- | --- | --- |
| `model_resolve_parity.test.ts` | model | 300 generated configs: `widget-src/resolve.ts` equals Rust `resolve_stdin` |
| `model_state.test.ts` | model | `fc.commands` over set patches, scope clears and redraws |
| `model_jsx.test.tsx` | model | generated element trees through `jsx` / `jsxs` / `Fragment` equal the JSON; illegal children rejected; `ControlToggle` / `ControlButton` / `QuickAction` / `defineControl` equal hand JSON |
| `model_to_jsx.test.tsx` | model | `toJsx` output builds the same JSON (generated + presets) and type-checks against the kit it registers |
| `corpus_resolve.test.ts` | corpus | every `tests/fixtures/resolve` and `parsing` fixture; `tests/fixtures/tap` chains |
| `corpus_controls.test.ts` | corpus | every `tests/fixtures/controls` fixture through `resolveControl` |
| `corpus_decode.test.ts` | corpus | `tests/fixtures/decode/colors.json` through the renderer's color decoder (canonical form, or unset when invalid; same file as Swift / Kotlin `CorpusDecode`) |
| `corpus_adaptive_parse.test.ts` | corpus | every `tests/snapshots/adaptive` card parses in adaptivecards 3.0.6 (v1.5) with no parse events |
| `corpus_adaptive_templating.test.ts` | corpus | board cards per size through adaptivecards-templating 2.3.1; app text stays literal (`${` escaping) |
| `corpus_image_order.test.ts` | corpus | `tests/fixtures/images/asset-order.json` through the renderer's `imageSources`; the store URL names the group, lowercases the key, none outside the plugin's windows, changes after a reload |
| `story_resolve.test.ts` | story | schedule, locale, placeholders, `when`, task list (templates + repeat + state + bind + requires) |
| `story_jsx.test.tsx` | story / corpus | JSX → JSON, full layouts (music preset, activity template), JSX types |
| `story_command_inventory.test.ts` | story | every `build.rs` command has a guest-js wrapper (or a listener helper / the renderer) and a Rust handler, camelCase args; listener helpers subscribe first |
| `story_config_layers.test.ts` | story | instance window config: the placement's own over the widget-wide one in any pull / push order; cleared own falls back |
| `story_refresh_tap.test.ts` | story | `refresh: "source"` tap: `set`, then the refresh, then `action`; a failing refresh does not stop the action |
| `story_lifecycle.test.ts` | story | `onWidgetLifecycle`: group filter, unlisten uncounts the listener, a failed subscribe leaves no listener (mocked events) |
| `corpus_activity_template.test.ts` | corpus | `tests/fixtures/activity-template/*.json` through the island page's `resolveActivity`, `effectiveLayout`, `regions` (Rust runs them too) |
| `story_api_options.test.ts` | story | each converted function: the options form and the deprecated positional form send the same IPC; `widgetErrorKind` |
| `typed.test.tsx` | story / corpus | typed layouts equal hand JSON byte for byte, handles, plain imports and template bodies build the hand JSON, app-side wrappers, `small` / `env` round trip |
| `story_dev_preview.test.ts` | story | `liveWidgets` (ADR 0008 §8): no-op without a hot context; applies configs / activities on load and on each accepted HMR update, nothing after dispose; failures reported without breaking HMR (fake hot context, recorded IPC) |
| `story_jsx_server.test.ts` | story | JSX on a server (ADR 0008 §9): the built `dist-js` `jsx` / `jsx-runtime` / `jsx-dev-runtime` (ESM + CJS) load no `@tauri-apps/*` module, build a push body and share a `defineWidget` module. Needs `pnpm build` first; skipped under Stryker |
| `story_docs_lint.test.ts` | story | `docs:lint` on made-up pages: a call to a `@deprecated` (positional) form fails; a page with a `declare module … Register` fence is its own program, so the registration types only that page |

`tsc` fixtures: `tests/unit/jsx-types` (nothing registered), and with a kit registered for the plain `/jsx` imports (module augmentation, so each its own project; expected errors snapshotted): `typed-types` (one widget), `typed-register` (a union: two widgets and an activity), `typed-activity` (one activity, the docs example); `typed-perf` (a 3-kit union under an instantiation budget).

### CLI `tests/cli` (node --test, stories)

`consumer.test.mjs` (validate, trace format, preview server on port 0, the npm tarball's
schemas), `doctor.test.mjs`, `entitlements.test.mjs` (`signing --apply` / `--write-entitlements`
keep and use the macOS group), `init-ios.test.mjs` (e2e build with `IOS_E2E=1`, `pnpm test:ios:e2e`),
`require-tests.test.mjs` (every filtered run in scripts / CI is wrapped), `auto` transport read as unset with a warning (`consumer.test.mjs` validate, `doctor.test.mjs`),
`setup-plan.test.mjs`, `validate.test.mjs` (incl. the shared `secret-*` fixtures: `secret-outside-headers`), `windows-scripts.test.mjs`, `controls.test.mjs` (ADR 0010: the
shared manifest corpus, `validate` on a manifest, tile slots (first 4 controls), Swift string literals (`swiftc -parse`), each platform's app group, `tauri-widgets controls` against the goldens in
`tests/cli/fixtures/controls/` — `TauriControls.generated.swift` with `defaults:` and the iOS `openButton`,
`TauriOpenAppIntent.swift` (deleted with the last `open` control only when ours), `urlButton` for `open.url`, the `project.yml` app-target line added and removed, `Info.ios.plist`, the Android
tile labels —, `doctor` drift, Linux `.desktop` actions: identifier mapping and the printed golden
`desktop-actions.txt`). The Swift goldens are type-checked by `scripts/sh/typecheck-controls.sh` (CI `swift` job). Bundled defaults
(ADR 0008 §1): `--initial` in `init-ios.test.mjs` (widgets and `activities`; also `--control-push`: entitlement once, a push handler per control) and
`setup-plan.test.mjs` (Widgets Board card via `resolve-stdin`), the Android asset check in
`doctor.test.mjs`.

### Desktop renderer `tests/desktop` (Playwright)

| File | Kind | What |
| --- | --- | --- |
| `render.spec.ts` | corpus | every `tests/cases` case against its golden |
| `adaptive.spec.ts` | corpus | Adaptive Cards through the JS renderer with `hostconfig/` light / dark |
| `events.spec.ts` | story | config push vs a reload in flight (generation guard), event corpus |
| `island.spec.ts` | story | compact pill / hover / taps, minimal circles, `env.isStale` / `platform` / `family`, activity window staleness |
| `geometry-diff.mjs` | corpus | Android vs desktop element geometry (`pnpm test:geometry`) |

### Swift `swift/Tests/TauriWidgetsTests` (`swift test` in `swift/`)

| Class | Kind | Tests |
| --- | --- | --- |
| `ModelState` (swift-testing) | model | `storeMatchesModel` |
| `ModelActivityEnv` | model | `testPresentationsFollowTheEnvTable` |
| `CorpusResolve` | corpus | `testSharedFixtures`, `testParsingFixtures`, `testTapFixtures` |
| `CorpusDecode` | corpus | `testColors` (`tests/fixtures/decode/colors.json`: canonical form, or unset when invalid) |
| `CorpusRender` | corpus | `testIosCases`, `testMacCases`, `testIosEnvMatrix`, `testIosAccessoryFamilies`, `testNullFieldsNeverRenderLiteralNull`, `testRenderingModeIsNotObservableHostSide`, `testOverflowingRootKeepsItsTop`, `testFlexStackKeepsItsAlignment` (a flex vstack / hstack starts at its slot's leading edge) |
| `CorpusActivityRender` | corpus | `testLockScreenBanner`, `testDynamicIslandRegions`, `testAbsentExpandedRegionsDrawNothing` |
| `CorpusActivityPush` | corpus | `testStartPayloadsDecodeIntoContent`, `testCompactStatesInflateOrAreRejected` |
| `CorpusCodec` | corpus | `testVectorsDecodeAsListed`, `testWritesEnvelopesRustReads` (`by-swift.json`), `testExampleConfigsReadBack`, `testLegacyAndMixedStoresRead` (`tests/fixtures/codec`, ADR 0015) |
| `StoryStoredValues` | story | `testLegacyStoreReadsAndOnlyTheWrittenValuesBecomeEnvelopes`, `testOnePlacementDecodesOnlyItsOwnValues`, `testBrokenEnvelopeIsUnreadable` |
| `StoryActivity` | story | `testActivityTemplateLifecycle`, `testActivityTemplateReadOrderStoreThenBundle`, `testActivityEnvPerPresentation`, `testActivityAttributesMatchHost` |
| `StoryDecoding` | story | `testLossyTreeToWidgetURL`, `testAccessoryAndTransitionThroughEntries`, `testEveryDocsGroupRenders`, `testImageAssetLookup`, `testReadOrderStoreThenBundleThenPlaceholder` |
| `StoryInstance` | story | `testInstanceChain` |
| `StoryPushReporter` | story | `testRequestFromStoredEndpoint`, `testReportGoesThroughSession`, `testHostBundleId` |
| `StoryResolve` | story | `testEntriesTimelineChain`, `testInterpolationChain`, `testSourceRequestChain` |
| `StoryState` | story | `testSetTapChain`, `testActionWaitsForTheAppsAnswer`, `testResolveWithState`, `testTapsBeforeARedrawChain` |
| `StoryTransport` | story | `testTransportRace`, `testFreshestByNonceAcrossTransports`, `testStoreLockNextToContainerFileWithoutAppGroup`, `testRealUserDefaultsSuiteLeavesNoFile` |
| `CorpusImageOrder` | corpus | `testSharedFixture` (`asset-order.json`), `testInlineImagesDecodeAtTheirDrawnSize` |
| `CorpusControls` | corpus | `testDisplayFixtures` (`tests/fixtures/controls/*.json` through `TauriControlDisplay.resolve`) |
| `StoryControlIntent` | story | `testToggleTapReachesStateAndApp`, `testButtonSharesWidgetState`, `testIdleButtonAndShapeChange` (`TauriControlTap.run` then the value provider), `testPlacementRecordForTheHost` (`TauriControlPlacements.record`: instances by `ControlInfo.id`, rewrite only on change) |
| `CorpusSecrets` | corpus / story | `testSharedFixturesFill`, `testFetchWithSecretHeaderChain` (header filled, value in no store, refresh throttle, missing secret → no request + receipt skip, redirect not followed), `testRefreshTapMarksTheSourceDue`, `testHostRefreshStampMakesTheCacheDue` (the host's `source-due:` stamp makes a fresh cache due once), `testSecretChangeStampRefetchesWithTheNewValue` (after `secret-missing`, the stamp sends the new value), `testKeychainRoundTrip` (skipped without a keychain access group, e.g. unsigned `swift test`) |

| `StoryWatchMirror` | story | `testIphoneContextReplacesTheMirroredKeysAndAcksTheOutbox`, `testEveryGroupTheWatchCarriesIsMirrored`, `testWatchAppListsEachMirroredWidget`, `testOutboxContextAndAck`, `testResetIphoneStoreRebasesTheOutbox`, `testForcedIphoneContextMakesTheWatchResendItsOutbox`, `testForwardTapDrawsLocallyAndQueuesTheRawTap`, `testOutboxIsCappedByCountAndBytes`, `testOlderIphoneMapAfterANewerOneIsIgnored`, `testWatchTapStaysDrawnUntilTheIphoneAppTakesIt` (`tests/fixtures/watch/mirror.json`, shared with Kotlin) |
| `StoryWatchPlacements` | story | `testPlacementsOfEveryGroup`, `testIntentKeyResolvesToAPlacement` |
| `StoryWatchBlobs` | story | `testWantedBlobsOfTheFixture`, `testImagesArePulledInChunksAndDrawn`, `testWrongBytesAreRefused`, `testDroppedRefsAndANewEpochClearTheImages`, `testRendererReadsAPulledUrlImage`, `testStoreWritePostsTheStoreWrittenNotification` |
| `StoryWatchSecrets` | story | `testSecretsArePulledOnlyForANewRevision`, `testSecretsFollowTheRevision`, `testOptOutAndANewEpochDeleteTheSecrets`, `testTheFreshestResponseIsDrawn`, `testFetchedBlobsMayExceedTheImageLimit` |
| `StoryWatchAppScreen` | story | `testTheAppScreenTicksThroughTheEntries`, `testTheCornerLabelComesFromTheComplicationSlot` |
| `StoryWatchControls` | story | `testToggleTapGoesToTheIphoneAsOneTap`, `testStateOfButtonSendsTheActionThenThePatch`, `testOwnStateCountsFromTheControlDefault`, `testEmptyTapQueuesNothing` |

`StoryTimelineParse` (story): `testEveryEntryResolvesLikeTheRawConfigAtItsTime`, `testValuesOnlyEntriesMakeTheTimeline`.

`StoryResolve/testEntriesTimelineChain` also re-resolves an entry for StandBy (`showsBackground: false`, `renderingMode`).

`ios/Tests/PluginTests` `WidgetPluginTests` (story): `testPluginInit`, `testCommandArgsChain`,
`testUserDefaultsChain`, `testWidgetStateChain`, `testPushTokenKeptForLateListeners`,
`testActiveEntriesCarryPlacementIds`, `testActivityLifecycleChain`, `testImageStoreBesideTheSharedDataFile`, `testWidgetSecretKeychainItem`, `testSecretChangeMakesThePlacementsNamingItDue`, `testRefreshWidgetSourceTakesTheTapPath`. `CorpusPending` (corpus): `testPendingFixtures`. `CorpusCodec` (corpus, the plugin's codec copy): `testVectorsDecodeAsListed`, `testWritesEnvelopesRustReads` (`by-ios-plugin.json`), `testLegacyAndMixedStoresRead`. `StoryQuickActions` (story): `testItemsRoundTrip`, `testHooksDeliverColdAndWarmOnce` (fake delegate classes), `testInboxDrainsOnce`,
`testControlKindsMapToIds`. `StoryWatchBridge` (story, a fake `WCSession`): `testContextCarriesTheMirroredKeysEpochAndAck`,
`testOutboxAppliesExactlyOncePerOutboxId`, `testOutboxOverBothChannelsAppliesEachTapOnce`, `testWatchTapsTheAppHasNotTakenAreReported`,
`testResetStoreAppliesNothingFromTheOldEpoch`, `testGroupWrittenInAnEarlierLaunchIsInTheFirstContext`, `testEpochIsCreatedOnce`,
`testAppDelegateIsNotStolen`, `testForeignContextsAreDropped`. `StoryWatchExtras` (story): `testImageRefsAndContextBlobs`,
`testPrefetchedUrlImageTravelsAsABlob`, `testStoreImageSource`, `testWatchBytesAreBounded`, `testPullRepliesInChunks`,
`testContextEntryCarriesFetchedResponsesAndSecretsRev`, `testSecretsReplyHoldsOnlyNamesSentToListedHosts`,
`testWireRevisionFollowsTheNamesAReplyHolds`, `testSecretChangesRotateTheRevision`, `testExtensionWriteNotificationReachesTheApp`. `WatchRenderTests` (watchOS Simulator):
`testCornerKind`, `testAccessoryFamilies`, `testInstancePlacementRenders`, `testCornerLabel`, `testControlResolvesOnTheWatch`.
`scripts/sh/watch-e2e.sh` (real WatchConnectivity between paired Simulators): context and mirror, the launch needs no
store write, `WatchUITests/testToggleAndButtonTapsInTheApp` taps reach the iPhone once, images and secrets pulled, a
widget-extension write reaches the watch. `tests/ios-ui` (XCUITest): `testStartUpdateEndOnLockScreen`, `QuickActionsUITests/testColdThenWarmDeliverOnce`
(QuickHost: tao-shaped scene delegate; SpringBoard icon long-press). `ExampleDeviceUITests` (a real iPhone, the
installed example app): `test1Launch`, `test3LiveActivityStartUpdateEnd` (Lock Screen card, position moves,
compact / expanded island, end), `test4ActivityButtonReachesJs` (`appProcessTaps` pause → `onWidgetAction`).
Screenshots outside the app are cropped to the element or the island; the result bundle (XCTest's own SpringBoard
captures) is deleted after the export. `RemoteControl/testStep` drives the phone by hand, one step at a time
(`scripts/sh/iphone.sh "tap X Y; swipe …; press home"`: one screenshot per command, a hard timeout, and the new
lines of the debug build's `js-log.txt`). Keep typed text short (a few dozen keystrokes); put a config in with
`devicectl device copy to` as `<app data>/debug-config.json`, which a debug build applies at start.

Manual (device): controls in the Control Center gallery, tap, Lock Screen and Action button (no XCUITest access to
the controls gallery; never add them to a real Control Center from a script), macOS 26 Control Center, StandBy.

### Kotlin `android/src/test` (Robolectric)

| Class | Kind | Tests |
| --- | --- | --- |
| `ModelWidgetState` | model | `stateStoreAgreesWithAMapModel` |
| `ModelActivityTimestamp` | model | `timestampGuardAgreesWithModel` |
| `CorpusResolve` | corpus | `sharedFixtures`, `parsingFixtures`, `tapFixtures` |
| `CorpusDecode` | corpus | `colors` (`tests/fixtures/decode/colors.json`: canonical form, or unset when invalid), `activityColors` (the same corpus through the activity `tint` / segment decoder) |
| `CorpusGeometry` (SDK 24–35) | corpus | `allFixturesGeometry` |
| `CorpusActivityPush` (SDK 24–35) | corpus | `sharedFixtures`, `compactStatesInflateOrAreDropped`, `escapedNearLimitPostsOnAndroid`, `defaultGroupIsRustsDefault` (`tests/fixtures/plugin/default-group.json`, Rust `story_plugin_config` runs it too) |
| `CorpusCodec` | corpus / story | `vectorsDecodeAsListed`, `writesEnvelopesRustReads` (`by-kotlin.json`), `exampleConfigsReadBack`, `legacyAndMixedStoresRead`, `readersDecodeOnlyWhatTheyRead`, `everyStoreValueGoesThroughTheCodec` (no raw store read or write outside `WidgetStoreKeys` / `WidgetCodec`) |
| `CorpusEnvironment` | corpus | `largeFont` |
| `CorpusParcel` | corpus | `everyCaseFitsOneTransaction` (RemoteViews under the Binder limit) |
| `StoryActivityNotifications` (SDK 24–35) | story | `templateReadsEnv`, `templateReadOrderStoreThenBundle`, `activityLifecycleWithTemplateAndStaleGuard`, `dismissedActivityIsNotRepostedByUpdate`, `activityGoneAfterRebootIsNotRevived`, `endShowsFinalContentThenDismisses`, `notificationContentMapsFields` |
| `StoryActivityPush` (SDK 24–35) | story | `foreignMessagesAreDeclined`, `startUpdateEndScenario` |
| `StoryElementFields` | story | `accessorsReadValuesAndFallBack` |
| `StoryGlanceBehaviour` (SDK 24–35) | story | `tapsAndTogglesOnTheGlanceTree` (incl. a `refresh: "source"` button), `generatedPreviewUsesStoredConfigDataAndState`, `generatedPreviewDrawsTheBundledDefaultWithPreviewData`, `pickerPreviewsPublishOncePerInputChange` |
| `StoryImageAsset` | story | `assetNameMapsToDrawable`, `missingAssetFallsBackToData`, `imagesDecodeAtTheirDrawnSize` (SDK 34, native graphics) |
| `StoryImageFetch` | story | `downloadAnswersBytesOrTheFailureKind` (`fetchImage` download vs a loopback server: bytes, non-2xx, oversize, declared non-image, untyped / octet-stream, non-http) |
| `CorpusImageOrder` | corpus | `sharedFixture` (`asset-order.json`: drawable, store, `data`, `url`) |
| `CorpusPending` | corpus / story | `pendingFixturesMatch` (`tests/fixtures/pending/`), `theBridgeTakesOnlyOpenStreams` |
| `CorpusSecrets` | corpus / story | `sharedFixturesFill`, `encryptedStoreChain` (AES-GCM with a software key: ciphertext only, AAD binds the slot), `noRedirectWithASecretHeader` (loopback server), `refreshThrottle`, `secretChangeRefetchesThePlacementsNamingIt` |
| `StoryRender` | story | `layoutMathAndDescriptions`, `renderedTreeHonoursV2Fields` |
| `StoryResolve` | story | `scheduledEntriesSwitchLayoutsAndWakeTheScheduler`, `localeNegotiationPicksTablesAndStrings`, `placeholdersFormatAndBindKeepTypes`, `conditionsRepeatAndTemplatesExpand`, `newerContractFallsBack`, `remoteSourceRules`, `valuesOnlyEntriesWakeTheAlarmAndSwitchTheValues` |
| `StoryWidgetLifecycle` (SDK 24–35) | story | `receiverWakesTheLivePluginWithTheGroupsOfItsIds` (update / options / delete / configure wake only a live plugin; `activePlacements` ids) |
| `StoryWidgetPersistence` | story | `placementBindingAndGroupResolution`, `readOrderStoreThenBundleThenPlaceholder`, `actionQueueAppendsAndRecovers`, `restoreMovesPlacementsToNewIds`, `alarmSchedulingKeepsTheEarliestWake`, `sourceFailureBacksOffLikeASuccess` |
| `StoryWidgetPlatform` | story | `configActivityPicksPlacementInstance`, `configActivityRefusesAnotherAppsPlacement` (exported: an id not bound to this package finishes cancelled), `sourceIsQueuedOnceAndWorkerBacksOff`, `tickReschedulesWithoutProvideGlance`, `renderFallbacks` |
| `StoryWidgetSize` | story | `launcherSizePicksTheBranch`, `pickerEntryGivesTheFirstFamilyAndTheSizeWinsAfter` (small / medium / large entries draw their family before a size is reported, the size wins after, the generic entry's placements keep working, `WidgetReceivers.ids` lists all) |
| `StoryWidgetState` | story | `placedWidgetTapsThroughStateLayers`, `concurrentTapAndPluginIncrementsAllLand`, `tapAndPluginSetInterleavedLoseNothing`, `setOperatorsKeepNumberTypes`, `tapOnABundledDefaultStartsFromItsStateDefaults`, `secondTapBeforeRedrawBuildsOnTheFirst` |
| `CorpusControls` | corpus | `sharedFixtures` (`tests/fixtures/controls` through `TileDisplay`) |
| `StoryTile` (SDK 31) | story | `tilesFollowTheManifestAndTapsReachStateAndApp` (slot sync with `ShadowPackageManager`, default then runtime config, toggle / locked auth button taps through the state store and queue, `requestAddControl` enables the slot first, placed tiles), `openUrlViewsTheUrl` |
| `StoryShortcuts` | story | `quickActionsBecomeShortcutsThatReachTheAppOnce` (`ShadowShortcutManager`: publish / list / pin, a launch queues once and is consumed, `url` opens, manifest items seeded once, the launcher cap) |
| `StoryBridgeCommands` | story | `ioCommandsAlwaysAnswerAndEndCarriesFinalContent` (`WidgetBridgePlugin` with Tauri `Invoke`s: a throwing io body rejects, `endActivity` final content / `dismissAfterMs`) |
| `CorpusWearWire` | corpus | `phoneContext`, `watchAppliesMirror`, `outboxBothWays`, `foreignOutboxesParseNothing`, `resetBothWays`, `forcedPhoneContextResendsTheOutbox`, `forwardTapAndCaps`, `localTapStaysUntilTaken`, `digestIgnoresNonceAndTaken`, `placementsOfEveryGroup` (`tests/fixtures/watch/mirror.json`, shared with Swift) |
| `ModelWear` | model | `outboxRules`, `cacheMatchesReferences` |
| `StoryWearMirror` | story | `everyGroupIsMirrored`, `tapViaRequest`, `tapViaItemWithPhoneUnreachable`, `twoWatches`, `phoneKilled`, `watchKilled`, `offlineTwoTaps`, `resetStore`, `largeContexts`, `duplicateDelivery`, `linkErrorInStatus`, `activityAction`, `staleEventAppliesTheCurrentItem`, `selections` (`WearRig`: one phone, N watches) |
| `StoryWearBlobs` | story | `imagesAndResponsesTravelOnce`, `changedImageGetsNewSha`, `largeImagesAreReEncoded`, `wrongShaRefused`, `epochChangeKeepsOnlyReferenced`, `twoWatchesOnePut`, `missingBytesWait` |
| `StoryWearSecrets` | story | `pulledOnRevision`, `configNamingASecretLaterIsPulled`, `unreferencedNamesAreNotAnswered`, `optOutDeletes`, `retryOnCapabilityChange`, `epochChangeWipes` |
| `StoryWearSource` | story | `freshestWins`, `dueRule`, `secretsGoOnlyToListedHosts`, `secretChangeMakesNamingPlacementsDue`, `failureKeepsCache`, `perPlacementRequest` |
| `StoryWearActivities` | story | `snapshotFromPrefs`, `startUpdateEnd` |

`android/wear-phone/src/test`: `StoryPhoneRuntime` (story) `listenersMirrorEveryStoreChange`, `outboxThroughTheService`,
`secretsThroughTheService`.

`android/wear/src/test` (the watch library, `-p wear`):

| Class | Kind | Tests |
| --- | --- | --- |
| `CorpusProtoLayout` | corpus | `everyCaseMapsToItsDump` (the render corpus through the ProtoLayout mapper) |
| `GoldenTile` | corpus | `everyCaseOnBothScreens` (`tests/golden/wearos/<os>`, large and small round) |
| `GoldenComplication` | corpus | `everyFixtureAsEveryType` (`tests/fixtures/complication/*.json`) |
| `GoldenWatchApp` | corpus | `appAndPicker` |
| `StoryTile` | story | `newTileDrawsThePicker`, `emptyMirrorSaysOpenThePhone`, `pickingAPlacementDrawsIt`, `twoTilesAreIndependent`, `removeDropsTheSelection`, `vanishedPlacementDrawsThePicker`, `toggleTapDrawsTheNewValueAtOnce`, `largestTapRoundTrips`, `freshnessFollowsTheConfig`, `imagesAreResourcesByContent`, `imagesStayWithinTheBudget`, `defaultPlacementSkipsThePicker`, `mirrorChangesRequestEveryTile`, `fitShrinksThenOverflows`, `denseGridOpensTheApp` |
| `StoryComplication` | story | `eachTypeFromTheSlot`, `missingFieldsAreNoData`, `selectionPerInstance`, `tapThroughTheReceiver`, `storedImageIcon`, `mirrorChangesUpdateEverySlot` |
| `StoryWatchApp` | story | `listsEveryPlacement`, `appListHasEveryRow`, `emptyMirrorSaysOpenThePhone`, `tapGoesToThePhone`, `storeChangeRedraws`, `timerTicksEachSecond`, `linkOpensOnThePhone`, `failedLinkShowsTheUrl`, `linkStatusScrollsIntoView`, `placementExtraScrollsToIt`, `pickerSelectsForATile`, `pickerSelectsForAComplication`, `pickerWithoutTargetCancels` |
| `StoryWatchActivities` | story | `phoneActivitiesAreNotBridged`, `activityShowsAsOngoingNotification`, `endedActivityIsCancelled`, `actionReachesThePhone`, `urlActionOpensTheLink`, `notificationsOffPostsNothing` |
| `StoryWatchServices` | story | `dataChangedAppliesAndRequestsTiles`, `blobItemsAreFetched`, `capabilityChangeReadsTheMirror` |
| `StoryWearSourceWorker` | story | `okWritesAndRedraws`, `failuresRetryThenRecord` |

`scripts/sh/wear-e2e.sh` (`pnpm e2e:wear`): a rooted `google_apis` phone emulator and Wear OS emulators paired without
a Google account (the emulator Data Layer route); the scenarios are listed at the top of the script.
The AVDs are created once by hand:

```bash
sdkmanager "system-images;android-36;google_apis;arm64-v8a" "system-images;android-37.2;android-wear-signed;arm64-v8a"
avdmanager create avd -n tw-e2e-phone -k "system-images;android-36;google_apis;arm64-v8a" -d pixel_9
for w in tw-e2e-watch1 tw-e2e-watch2; do
  avdmanager create avd -n "$w" -k "system-images;android-37.2;android-wear-signed;arm64-v8a" -d wearos_large_round
done
# then in each watch's ~/.android/avd/<name>.avd/config.ini: hw.lcd.circular=true, hw.ramSize=2048
```

Setup the script does itself: boots them (the phone image must be `google_apis`, rootable, not Play); enables
`may_run_without_wearable_app` with a root phenotype override, adds the `emulator` server row to the phone's GMS
`connectionconfig.db` and forwards `tcp:5601`, so each watch's GMS connects to the phone; builds and installs the
hosts (`tests/wear-e2e/phone`, `watch`, `face`, under `-PwearE2e`); starts the fixture server
(`scripts/sh/wear-http.mjs`, port `WEAR_E2E_HTTP_PORT`, default 8799) and `adb reverse`s it to the watch, whose
`source` takes `http` for `localhost` only. Delays are measured against each device's clock offset over adb.
Offline is airplane mode on the watch (removing the forward keeps the open connection). `WEAR_E2E_KEEP=1` leaves
the emulators running; scenario names as arguments run those (S1 always first). Logs: `target/logs/wear-e2e*.log`,
screenshots and UI dumps in `target/logs/wear-e2e/`.

Instrumented (device, not CI): `android/src/androidTest` `WidgetRenderTest`
(`pnpm test:android:visual`).

### C# `templates/windows-widget/WidgetProvider.Tests` (xUnit, stories)

`StoreTests`: `HostReaderNeverSeesAPartialMap`, `ProviderReadsNeverBlockHostRename`.
`InstanceTests`: `EachInstanceGetsItsOwnCardElseTheLogicalOne`, `BundledCardUntilTheHostWritesOne`,
`CustomizeShowsTheCustomizeCardUntilDone`, `CustomizeCardButtonsMatchTheFlow`,
`CustomStateRoundTripsThroughRecover`, `BoardTapNamesTheLogicalWidgetItsInstanceAndGroup`,
`ProviderLivesWhileAnyInstanceIsPinned`.
`CodecTests` (corpus): `VectorsDecodeAsListed`, `WritesEnvelopesRustReads` (`by-dotnet.json`),
`ExampleConfigsReadBack`, `LegacyAndMixedMapsRead`, `AWriteOverALegacyMapEnvelopes`.

### Where the old tests went

| Old | Now |
| --- | --- |
| `tests/offline_model.rs` | `tests/it/model_ipc.rs` |
| `tests/state_machine.rs` | `tests/it/model_state.rs` |
| `tests/resolve_props.rs` | `tests/it/model_resolve.rs` (+ `env` generation) |
| `tests/activity_props.rs` | `tests/it/model_activity.rs` |
| `tests/actions.rs` | `tests/it/story_taps.rs` (virtual clock, no `poll_until`) |
| `tests/activities.rs` | `tests/it/story_island.rs`, `story_island_lifecycle.rs` (virtual clock, fake cursor) |
| `tests/config_from_path.rs`, `image_prefetch.rs`, `permissions.rs`, `macos_store.rs`, `transports.rs` | `tests/it/story_config_file.rs`, `story_image_prefetch.rs`, `story_acl.rs`, `story_macos_store.rs`, `story_transports.rs` |
| `tests/common/` | `tests/it/common/` |
| `src/resolve.rs` tests | `corpus_resolve`, `story_resolve_chains` |
| `src/normalize.rs`, `icons.rs`, `capabilities.rs` (warnings) tests | `corpus_normalize`, `story_config_pipeline` |
| `src/adaptive_card/**` tests | `corpus_adaptive_card`, `story_render_size` |
| `src/rasterize.rs`, `snapshot.rs`, `codegen.rs`, `capabilities.rs`, `models/**` tests | `corpus_rasterize`, `corpus_snapshot`, `corpus_codegen`, `corpus_capabilities`, `corpus_wire`, `corpus_activity_push`, `model_activity` |
| `capabilities::activity_limits_warn_past_each_boundary` | `model_ipc` (log capture) |
| `src/trace.rs`, `receipt.rs`, `apply.rs`, `group.rs` tests | `model_trace`, `model_receipt`, `model_apply`, `model_ids` |
| `src/store.rs` tests | `model_ipc` (lookup keys, placements, action queue, listener gate), `story_transports` |
| `src/config.rs`, `transport.rs` tests | `story_plugin_config`, `story_transports` |
| `push/tests/sender.rs` | `push/tests/it/{model_sender,story_apns,story_fcm,corpus_fixtures}.rs` |
| `tests/unit/resolve.parity.test.ts`, `resolve.test.ts`, `jsx.test.tsx` | `model_resolve_parity`, `corpus_resolve` + `story_resolve` + `model_state`, `story_jsx` (+ new `model_jsx`) |
| Swift `RenderTests` / `MacRenderTests`, `ResolveTests`, `StateModelTests`, `TransportTests`, `StateTests`, … | `CorpusRender`, `CorpusResolve` + `StoryResolve`, `ModelState`, `StoryTransport`, `StoryState`, … |
| Kotlin `*Test` classes | `Model*` / `Corpus*` / `Story*` above; `ExampleInstrumentedTest.kt` deleted |
| `tests/desktop/flaky-report.mjs`, nextest quarantine | deleted: flaky = broken |
