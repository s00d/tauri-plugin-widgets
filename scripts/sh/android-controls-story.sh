#!/usr/bin/env bash
# Emulator story (ADR 0010 C3): Quick Settings tiles and app shortcuts on a real System UI.
# Run by hand against an EMULATOR (never a personal phone: it adds / removes QS tiles and
# replaces the app's shortcuts). Needs an installed debug build of an app (PACKAGE) whose
# src-tauri/tauri-widgets.controls.json has
#   controls:     { "id": "lights", "kind": "toggle", "bind": { "isOn": "state.on" }, … } in tile slot 1
#                 (plugins.widgets.tiles = { "lights": 1 }) and no control in slot 2;
#   quickActions: { "id": "compose", "title": "New note", "payload": { "to": "me" } }.
#
# Given the app installed, When it starts, Then slot 1 is an enabled QS_TILE service and slot 2
# is hidden; When `cmd statusbar add-tile` / `click-tile` run, Then the tile's tap reaches the
# state store; When the launcher-equivalent intent of the `compose` shortcut starts the app,
# Then one `shortcut:compose` action is queued. Synchronisation: `am start -W` and
# `logcat -m 1 -e` (blocks until the plugin's log line), no sleeps.
#
# Target: the example app (examples/tauri-plugin-widgets-example, manifest in
# src-tauri/tauri-widgets.controls.json):
#   (cd examples/tauri-plugin-widgets-example && pnpm tauri android build --debug --apk --target aarch64)
#   adb -s emulator-5554 install -r examples/tauri-plugin-widgets-example/src-tauri/gen/android/app/build/outputs/apk/universal/debug/app-universal-debug.apk
#
# Usage: PACKAGE=com.s00d.tauri_plugin_widgets_example ANDROID_SERIAL=emulator-5554 bash scripts/sh/android-controls-story.sh
set -euo pipefail

PACKAGE="${PACKAGE:?set PACKAGE to the app id}"
SERIAL="${ANDROID_SERIAL:?set ANDROID_SERIAL to an emulator (emulator-NNNN)}"
case "$SERIAL" in emulator-*) ;; *) echo "refusing: $SERIAL is not an emulator" >&2; exit 2 ;; esac
ADB=(adb -s "$SERIAL")
TILE1="${PACKAGE}/git.s00d.widgets.TauriTile1"
TILE2="${PACKAGE}/git.s00d.widgets.TauriTile2"

fail() { echo "FAIL: $*" >&2; exit 1; }
ok() { echo "ok: $*"; }
await_log() { "${ADB[@]}" logcat -m 1 -e "$1" -s "$2" >/dev/null; }

"${ADB[@]}" wait-for-device
"${ADB[@]}" shell pm path "$PACKAGE" >/dev/null || fail "$PACKAGE is not installed"

# Cold start: the plugin's load() syncs the slots.
"${ADB[@]}" shell am force-stop "$PACKAGE"
"${ADB[@]}" logcat -c
# --pct-syskeys 0: an emulator has no physical keys and monkey aborts otherwise.
"${ADB[@]}" shell monkey -p "$PACKAGE" --pct-syskeys 0 -c android.intent.category.LAUNCHER 1 >/dev/null
await_log "sync enabled=" TauriTiles
services="$("${ADB[@]}" shell cmd package query-services -a android.service.quicksettings.action.QS_TILE)"
grep -q "git.s00d.widgets.TauriTile1" <<<"$services" || fail "slot 1 not listed as a QS tile"
grep -q "git.s00d.widgets.TauriTile2" <<<"$services" && fail "unused slot 2 is listed"
ok "slot 1 enabled, slot 2 hidden"

# Tile: add, click (toggle lights on), remove.
"${ADB[@]}" logcat -c
"${ADB[@]}" shell cmd statusbar add-tile "$TILE1"
# System UI binds a TileService only while Quick Settings is open: click-tile on a
# collapsed shade never reaches the service.
"${ADB[@]}" shell cmd statusbar expand-settings
"${ADB[@]}" shell cmd statusbar click-tile "$TILE1"
await_log "tap control.lights" TauriTiles
"${ADB[@]}" shell cmd statusbar collapse
# adb shell joins its args into one device command line: the inner quotes keep the
# script one `sh -c` argument there (unquoted, sh runs a bare `cat` on empty stdin).
prefs="$("${ADB[@]}" shell run-as "$PACKAGE" sh -c "'cat shared_prefs/*.xml'")"
grep -q 'state:control.lights.*&quot;on&quot;:true' <<<"$prefs" || fail "tap did not write state:control.lights"
ok "click-tile wrote state:control.lights = on"
"${ADB[@]}" shell cmd statusbar remove-tile "$TILE1"

# Shortcuts: the manifest item was published as dynamic on first run.
shortcuts="$("${ADB[@]}" shell cmd shortcut get-shortcuts --flags 2 "$PACKAGE")"
grep -q "compose" <<<"$shortcuts" || fail "compose is not a dynamic shortcut"
ok "compose published"

# A shortcut launch (what the launcher starts), warm: onNewIntent queues it once.
"${ADB[@]}" logcat -c
main="$("${ADB[@]}" shell cmd package resolve-activity --brief -c android.intent.category.LAUNCHER "$PACKAGE" | tail -1 | tr -d '\r')"
"${ADB[@]}" shell am start -W -n "$main" --es tauri_widgets_shortcut compose \
  --es tauri_widgets_item "'{\"id\":\"compose\",\"title\":\"New note\",\"payload\":{\"to\":\"me\"}}'" >/dev/null
await_log "deliver shortcut:compose" TauriShortcuts
ok "shortcut launch queued shortcut:compose"

echo "story passed on $SERIAL"
echo "manual (device run): OEM QS editor hides disabled slots; requestAddControl dialog (API 33+) and"
echo "its result codes; requiresAuth tile on the lock screen (unlock prompt); open from a tile on"
echo "API 34+ (PendingIntent collapse); launcher long-press shows the shortcuts; pinQuickAction dialog."
