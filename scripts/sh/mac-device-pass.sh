#!/usr/bin/env bash
# The macOS device pass, one check per call, one log per check:
#
#   scripts/sh/mac-device-pass.sh <check>     # target/logs/mac-device-<check>.log
#   scripts/sh/mac-device-pass.sh all
#
# Checks (Notification Centre holds the example widget small / medium / large in that order,
# placed once by hand through its Edit Widgets; the example window sits with its title bar at
# y 218 of the 1400-px shot, x 560..960 — see mac-device.sh):
#   presets      every preset applied, the panel shot at each size (nc/<preset>-<size>{,-crop}.png)
#   tasks-tap    Tasks: tap "Call dentist" in the small widget (a `set`), all sizes follow
#   calc-closed  Calculator: app quit, C 5 − 2 − 1 = tapped in the medium widget, app started: 2
#   ticking      Countdown with the app quit: the panel shot twice a minute apart
set -euo pipefail

ROOT="$(cd "$(dirname "$0")/../.." && pwd)"
D="bash $ROOT/scripts/sh/mac-device.sh"
LOGS="$ROOT/target/logs"
mkdir -p "$LOGS"

# Medium Calculator keys in the open panel (1400-px coords; bash 3.2 has no maps).
key_xy() {
  case "$1" in
    C) echo "1139 240" ;; 5) echo "1209 273" ;; -) echo "1345 273" ;;
    2) echo "1209 289" ;; 1) echo "1139 289" ;; =) echo "1345 307" ;;
  esac
}

presets() { $D nc-presets; }

tasks_tap() {
  $D nc-presets Tasks
  $D nc-open
  $D nc-snap tasks-@-before
  $D nc-tap tasks-@-after-tap 1117 111 4
  $D nc-close
}

calc_closed() {
  $D nc-presets Calculator
  $D quit
  $D procs
  $D nc-open
  $D nc-snap calc-@-closed-before
  local i=0 k
  for k in C 5 - 2 - 1 =; do
    i=$((i + 1))
    # shellcheck disable=SC2046
    $D nc-tap "calc-@-closed-$i" $(key_xy "$k") 3
  done
  $D state
  $D nc-close || true
  $D launch
  sleep 8
  $D nc-open
  $D nc-snap calc-@-closed-result
  $D nc-close
}

ticking() {
  $D nc-presets Countdown
  $D quit
  $D nc-open
  $D nc-snap countdown-@-closed-t0
  sleep 60
  $D nc-snap countdown-@-closed-t60
  $D nc-close || true
  $D launch
}

run() {
  local name="$1"
  echo "== $name (log: $LOGS/mac-device-$name.log)"
  "${name//-/_}" > "$LOGS/mac-device-$name.log" 2>&1
}

# One idle viewer held for the whole pass (screensharingd idle-exit race, mac-device.sh).
$D hold-start
trap '$D hold-stop' EXIT

case "${1:-}" in
  all) for c in presets tasks-tap calc-closed ticking; do run "$c"; done ;;
  presets|tasks-tap|calc-closed|ticking) run "$1" ;;
  *) sed -n '2,14p' "$0"; exit 2 ;;
esac
