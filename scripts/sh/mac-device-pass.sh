#!/usr/bin/env bash
# The macOS device pass, one check per call, one log per check:
#
#   scripts/sh/mac-device-pass.sh <check>     # target/logs/mac-device-<check>.log
#   scripts/sh/mac-device-pass.sh all
#
# Checks (Notification Centre holds the example widget small / medium / large in that order,
# placed once by hand through its Edit Widgets; the example window sits with its title bar at
# y 193 of the 1400-px shot, x 560..960 — see mac-device.sh):
#   presets      every preset applied, the panel shot at each size (nc/<preset>-<size>{,-crop}.png)
#   tasks-tap    Tasks: tap "Call dentist" in the small widget (a `set`), all sizes follow
#   calc-closed  Calculator: app quit, C 5 − 2 − 1 = tapped in the medium widget, app started: 2
#   ticking      Countdown with the app quit: the panel shot twice a minute apart
#   controls     Lights (placed once in Control Center and the menu bar through Edit Controls):
#                CC tap on, tap off, then the menu-bar tap with the app quit; relaunch replays it
#   island       Controls tab: Download (compact, hover-expanded, updates, end), Music (Next,
#                Pause), Timer (native countdown, end)
#   dock         Dock menu "New note": the app logs the quick action
#   lifecycle    quit, relaunch: one extension process, no stale binary, preset reapplied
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

# Shot plus <name>-s.png and a crop (framebuffer px X Y W H) of a capture taken in one session.
post() { local f="$SHOTS/$1"; sips -Z 1400 "$f.png" --out "$f-s.png" >/dev/null; sips -c "$5" "$4" --cropOffset "$3" "$2" "$f.png" --out "$f-crop.png" >/dev/null; }
SHOTS="$ROOT/target/device/macos-vm"

controls() {
  $D click 1270 12; sleep 2
  $D snap controls/08-cc-lights-off 1140 435 260 70
  $D click 1170 465; sleep 3
  $D snap controls/09-cc-lights-tap1 1140 435 260 70
  $D snap controls/09-applog-lights-on 575 760 370 40
  $D click 1170 465; sleep 3
  $D snap controls/10-cc-lights-tap2 1140 435 260 70
  $D snap controls/10-applog-lights-off 575 760 370 40
  $D quit
  $D click 1207 12; sleep 3
  $D snap controls/11-menubar-tap-app-quit 1100 0 300 30
  $D state
  $D launch; sleep 5
  $D snap controls/12-relaunch-applog 575 760 370 40
}

island() {
  local i="$SHOTS/island"
  $D click 877 294; sleep 2
  $D vnc move 1786 864 pause 0.3 mousedown 1 pause 0.1 mouseup 1 pause 1.5 capture "$i/03-download-compact.png" \
    move 1671 103 pause 1.5 capture "$i/04-download-expanded.png" pause 3 capture "$i/05-download-expanded-later.png" \
    pause 6 capture "$i/06-download-done.png" move 1671 700 pause 3 capture "$i/07-download-ended.png" pause 0.5
  $D vnc move 2148 864 pause 0.3 mousedown 1 pause 0.1 mouseup 1 pause 2 capture "$i/10-music-compact.png" \
    move 1671 103 pause 1.5 capture "$i/12-music-before-next.png" \
    move 1895 220 pause 0.3 mousedown 1 pause 0.1 mouseup 1 pause 1.5 capture "$i/13-music-after-next.png" \
    move 1666 220 pause 0.3 mousedown 1 pause 0.1 mouseup 1 pause 3 capture "$i/14-music-after-pause.png" \
    pause 3 capture "$i/15-music-paused-3s.png" pause 0.5
  $D vnc move 2148 864 pause 0.3 mousedown 1 pause 0.1 mouseup 1 pause 2 capture "$i/16-music-ended.png" \
    move 1447 902 pause 0.3 mousedown 1 pause 0.1 mouseup 1 pause 2 capture "$i/20-timer-compact.png" \
    move 1671 103 pause 1.5 capture "$i/21-timer-expanded.png" pause 3 capture "$i/22-timer-expanded-3s.png" \
    move 1447 902 pause 0.3 mousedown 1 pause 0.1 mouseup 1 pause 2.5 capture "$i/23-timer-ended.png" pause 0.3
  for f in 03-download-compact 04-download-expanded 05-download-expanded-later 06-download-done 07-download-ended \
    10-music-compact 12-music-before-next 13-music-after-next 14-music-after-pause 15-music-paused-3s 16-music-ended \
    20-timer-compact 21-timer-expanded 22-timer-expanded-3s 23-timer-ended; do post "island/$f" 1100 0 1140 520; done
  $D click 642 294
}

dock() {
  $D dock-menu; sleep 1
  $D snap dock/01-dock-menu 1155 620 200 160
  $D click 1202 665; sleep 2
  $D snap dock/02-new-note-applog 575 760 370 40
}

lifecycle() {
  $D procs
  $D quit
  $D procs
  $D launch; sleep 3
  $D procs
  $D shot lifecycle/01-relaunched
}

run() {
  local name="$1"
  echo "== $name (log: $LOGS/mac-device-$name.log)"
  "${name//-/_}" > "$LOGS/mac-device-$name.log" 2>&1
}

# One idle viewer held for the whole pass (screensharingd idle-exit race, mac-device.sh).
# Stopped at exit only when this run started it (a hold already up belongs to its caller).
if [[ ! -f "$SHOTS/.vnc-hold.pid" ]]; then $D hold-start; trap '$D hold-stop' EXIT; fi

case "${1:-}" in
  all) for c in presets tasks-tap calc-closed ticking controls island dock lifecycle; do run "$c"; done ;;
  presets|tasks-tap|calc-closed|ticking|controls|island|dock|lifecycle) run "$1" ;;
  *) sed -n '2,19p' "$0"; exit 2 ;;
esac
