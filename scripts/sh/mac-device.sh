#!/usr/bin/env bash
# Interactive macOS device pass in the UTM guest (scripts/sh/mac-vm.sh), driven from the Mac
# without touching the host's screen: the guest's console over VNC, its shell over ssh.
# Every guest call has a hard bound (MAC_DEVICE_TIMEOUT, default 60 s) and fails loudly.
#
#   scripts/sh/mac-device.sh shot <name>          # console -> target/device/macos-vm/<name>.png (+ <name>-s.png, 1400 px wide)
#   scripts/sh/mac-device.sh snap <dir/name> X Y W H  # full capture + <name>-crop.png of that rect (full-res pixels)
#   scripts/sh/mac-device.sh nc-presets [name..]  # apply presets in the app, open NC, nc/<preset>-<size>{,-crop}.png
#   scripts/sh/mac-device.sh nc-ref               # wallpaper reference (panel closed) for the open/close checks
#   scripts/sh/mac-device.sh nc-open | nc-close | nc-snap <base-with-@>   # verified open/close; shoot (@ = size)
#   scripts/sh/mac-device.sh nc-tap <base-with-@> X Y [wait]  # tap in the open NC, then shoot
#   scripts/sh/mac-device.sh click X Y            # left click at X,Y of the 1400-px shot
#   scripts/sh/mac-device.sh rclick X Y           # right click
#   scripts/sh/mac-device.sh hover X Y            # move the pointer only
#   scripts/sh/mac-device.sh drag X1 Y1 X2 Y2     # press, move, release
#   scripts/sh/mac-device.sh type <text> | key <key>   # vncdo type / key (alt-a = Cmd-A, esc, ...)
#   scripts/sh/mac-device.sh sh <cmd>             # a shell command in the guest
#   scripts/sh/mac-device.sh vnc <vncdo steps..>  # raw steps, one session, framebuffer pixels
#   scripts/sh/mac-device.sh state                # the app group's files (config, actions, controls)
#   scripts/sh/mac-device.sh procs                # app + extension processes (with binary mtime)
#   scripts/sh/mac-device.sh syslog [secs]        # chronod / extension / linkd log lines of the last secs
#   scripts/sh/mac-device.sh quit | launch        # quit the example (Dock icon + Cmd-Q) / open it, window placed
#   scripts/sh/mac-device.sh dock-menu            # right-click the example's Dock icon (its menu stays open)
#   scripts/sh/mac-device.sh hold-start | hold-stop   # keep one idle viewer connected for the pass (see below)
#
# Shots: target/device/macos-vm/. Logs of a check: wrap it as
#   scripts/sh/mac-device.sh <sub> ... > target/logs/mac-device-<check>.log 2>&1
set -euo pipefail

ROOT="$(cd "$(dirname "$0")/../.." && pwd)"
SHOTS="${MAC_DEVICE_SHOTS:-$ROOT/target/device/macos-vm}"
T="${MAC_DEVICE_TIMEOUT:-60}"
APP=/Applications/widget-example.app
GROUP="R6VC7JTLE8.com.s00d.tauriwidgets.example"
# The framebuffer is HiDPI; shots are read at 1400 px wide, clicks map back by this factor.
FB_W="${MAC_DEVICE_FB_W:-3342}"
mkdir -p "$SHOTS"

log() { echo "mac-device: $*" >&2; }

# One bounded guest call: what it waited for goes in the failure line.
bounded() {
  local what="$1"; shift
  local rc=0
  timeout "$T" "$@" || rc=$?
  if (( rc == 124 )); then log "TIMEOUT after ${T}s waiting for: $what"; return 124; fi
  if (( rc != 0 )); then log "FAILED ($rc): $what"; fi
  return "$rc"
}
vnc() { PYTHONWARNINGS=ignore bounded "vnc $*" bash "$ROOT/scripts/sh/mac-vm.sh" vnc "$@"; }
gsh() { bounded "ssh: $1" bash "$ROOT/scripts/sh/mac-vm.sh" ssh "$1"; }
fb() { python3 -c "import sys; print(round(float(sys.argv[1]) * $FB_W / 1400))" "$1"; }

shot() {
  local name="$1"
  mkdir -p "$(dirname "$SHOTS/$name")"
  vnc capture "$SHOTS/$name.png"
  sips -Z 1400 "$SHOTS/$name.png" --out "$SHOTS/$name-s.png" >/dev/null
  log "shot $SHOTS/$name.png ($SHOTS/$name-s.png)"
}

# The example window as placed for the pass (title bar at y 193 of the 1400-px shot, x 560..960):
# preset button centres, row-major as in the app (3 columns).
PRESETS=(Weather Fitness Tasks Revenue Music Crypto System Calendar Social Quote Battery Countdown
  "Analog Clock" "Traffic Light" "Live Metrics" Calculator "User Profile" "Dark Mode Demo" "Upcoming Payments")
preset_xy() {
  local i
  for i in "${!PRESETS[@]}"; do
    [[ "${PRESETS[$i]}" == "$1" ]] && { echo "$((639 + (i % 3) * 120)) $((375 + (i / 3) * 65))"; return; }
  done
  log "no preset '$1'"; return 1
}
# Notification Centre placements (1400-px coords, panel open): small, medium, large.
NC_RECTS=("small 1096 36 142 142" "medium 1096 187 292 142" "large 1096 338 292 292")
slug() { tr 'A-Z ' 'a-z-' <<<"$1"; }
# Whether Notification Centre is open in capture $1: its column differs from the wallpaper
# reference (nc-ref, taken with the panel closed). The clock click toggles the panel and is
# dropped while it animates, so opening is verified, not assumed.
nc_is_open() {
  [[ -f "$SHOTS/.nc-ref.png" ]] || { log "no $SHOTS/.nc-ref.png: run nc-ref with the panel closed"; return 2; }
  python3 - "$1" "$SHOTS/.nc-ref.png" <<'PY'
import sys
from PIL import Image, ImageChops, ImageStat
box = (2620, 90, 3320, 1500)
a = Image.open(sys.argv[1]).convert("L").crop(box)
b = Image.open(sys.argv[2]).convert("L").crop(box)
sys.exit(0 if ImageStat.Stat(ImageChops.difference(a, b)).mean[0] > 12 else 1)
PY
}
nc_open() {
  local i
  for i in 1 2 3; do
    vnc move "$(fb 1340)" "$(fb 12)" pause 0.3 mousedown 1 pause 0.1 mouseup 1 pause 2.5 capture "$SHOTS/.probe.png"
    if nc_is_open "$SHOTS/.probe.png"; then return 0; fi
    log "panel not open after clock click $i"
  done
  log "FAILED: Notification Centre did not open after 3 clock clicks"; return 1
}
# Close it with a click on the app title bar, verified.
nc_close() {
  local i
  for i in 1 2 3; do
    vnc move "$(fb 760)" "$(fb 218)" pause 0.3 mousedown 1 pause 0.1 mouseup 1 pause 1.5 capture "$SHOTS/.probe.png"
    nc_is_open "$SHOTS/.probe.png" || return 0
    log "panel still open after title click $i"
  done
  log "FAILED: Notification Centre did not close"; return 1
}
# One capture of the open panel -> nc/<slug>-<size>[-<state>].png + -crop.png for each size.
nc_snap() {
  local base="$1" r size x y w h full
  shift
  mkdir -p "$SHOTS/nc"
  full="$SHOTS/nc/$base.full.png"
  mkdir -p "$(dirname "$full")"
  # Extra args: vncdo steps run in the same session before the capture.
  vnc "$@" capture "$full"
  for r in "${NC_RECTS[@]}"; do
    read -r size x y w h <<<"$r"
    local out="$SHOTS/nc/${base/@/$size}"
    cp "$full" "$out.png"
    sips -c "$(fb "$h")" "$(fb "$w")" --cropOffset "$(fb "$y")" "$(fb "$x")" "$full" --out "$out-crop.png" >/dev/null
  done
  rm -f "$full"
  log "nc shots: $SHOTS/nc/${base/@/<size>}{,-crop}.png"
}

# The example window's close button (1400-px coords) in capture $1: a red button with the
# yellow one 20 px to its right, topmost first. Nothing printed (exit 1) when there is none.
window_buttons() {
  python3 - "$1" "$FB_W" <<'PY'
import sys
from PIL import Image
im = Image.open(sys.argv[1]).convert("RGB")
k = int(sys.argv[2]) / 1400
near = lambda p, q: all(abs(a - b) < 40 for a, b in zip(p, q))
W, H = im.size
px = im.load()
for y in range(int(40 * k), H - int(100 * k), 2):
    for x in range(0, W - int(30 * k), 2):
        if near(px[x, y], (255, 95, 87)) and near(px[x + int(20 * k), y], (254, 188, 46)):
            print(round(x / k + 5), round(y / k))
            sys.exit(0)
sys.exit(1)
PY
}

case "${1:-}" in
  # Apply each preset (all, or the ones named) in the app, open Notification Centre, shoot.
  nc-presets)
    shift
    list=("$@"); (( ${#list[@]} )) || list=("${PRESETS[@]}")
    for p in "${list[@]}"; do
      read -r px py <<<"$(preset_xy "$p")"
      log "== $p"
      nc_close
      "$0" click 642 319
      "$0" click "$px" "$py"
      sleep 2
      nc_open
      sleep "${NC_WAIT:-8}"
      nc_snap "$(slug "$p")-@"
    done
    nc_close ;;
  nc-open) nc_open ;;
  nc-close) nc_close ;;
  # nc-ref: the wallpaper reference for nc_is_open (panel closed, nothing over its column).
  nc-ref) vnc capture "$SHOTS/.nc-ref.png" ;;
  # nc-tap <base-with-@> X Y [wait]: tap X,Y in the open panel, wait, shoot (one session).
  nc-tap) nc_snap "${2:?base}" move "$(fb "$3")" "$(fb "$4")" pause 0.3 mousedown 1 pause 0.1 mouseup 1 pause "${5:-4}" ;;
  # nc-snap <name>: the open panel -> nc/<name>-<size>.png + crops (state shots: tasks-@-after).
  nc-snap) nc_snap "${2:?name with @ for the size, e.g. tasks-@-after}" ;;
  shot) shot "${2:?name}" ;;
  # Full capture <rel>.png plus <rel>-crop.png: the rect X Y W H (1400-px shot coords) cut
  # from the full-resolution framebuffer, no downscale. <rel> may have folders (nc/tasks-small).
  snap)
    mkdir -p "$(dirname "$SHOTS/$2")"
    vnc capture "$SHOTS/$2.png"
    sips -c "$(fb "$6")" "$(fb "$5")" --cropOffset "$(fb "$4")" "$(fb "$3")" "$SHOTS/$2.png" --out "$SHOTS/$2-crop.png" >/dev/null
    sips -Z 1400 "$SHOTS/$2.png" --out "$SHOTS/$2-s.png" >/dev/null
    log "snap $SHOTS/$2.png + -crop.png" ;;
  # Press and release with a pause: vncdo's instant `click 3` never opens a context menu.
  # The trailing pause: an event sent right before the session closes can be lost (a button
  # left pressed, no click), so every gesture ends with a pause.
  click) vnc move "$(fb "$2")" "$(fb "$3")" pause 0.3 mousedown 1 pause 0.1 mouseup 1 pause 0.5 ;;
  rclick) vnc move "$(fb "$2")" "$(fb "$3")" pause 0.3 mousedown 3 pause 0.2 mouseup 3 pause 0.5 ;;
  hover) vnc move "$(fb "$2")" "$(fb "$3")" ;;
  # vncdo's `drag` steps one pixel at a time (minutes across a HiDPI screen): 12 moves instead.
  drag)
    steps=()
    # The window follows only once the window server has seen the drag start: moves sent
    # before that are lost (a +128 px drag came out +97), so the first step is held.
    for i in $(seq 1 12); do
      steps+=(move "$(fb "$(python3 -c "print($2 + ($4 - $2) * $i / 12)")")" "$(fb "$(python3 -c "print($3 + ($5 - $3) * $i / 12)")")" pause "$( ((i == 1)) && echo 0.5 || echo 0.05)")
    done
    vnc move "$(fb "$2")" "$(fb "$3")" pause 0.2 mousedown 1 pause 0.5 "${steps[@]}" pause 0.5 mouseup 1 pause 0.5 ;;
  type) vnc type "$2" pause 0.3 ;;
  key) vnc key "$2" pause 0.3 ;;
  sh) gsh "$2" ;;
  # Raw vncdo steps in one session (framebuffer pixels): timed sequences a 6 s connect would break.
  vnc) shift; mkdir -p "$SHOTS/island" "$SHOTS/controls"; vnc "$@" ;;
  state)
    gsh "cd \"\$HOME/Library/Group Containers/$GROUP\" && ls -la . Library/Preferences 2>/dev/null; for f in Library/Preferences/$GROUP.plist; do [ -f \"\$f\" ] && plutil -p \"\$f\" | cut -c1-400; done; true" ;;
  procs)
    gsh "ps -axo pid,lstart,comm | grep -e widget-example -e TauriWidgetExtension | grep -v grep; stat -f 'binary %Sm %N' $APP/Contents/MacOS/* $APP/Contents/PlugIns/*.appex/Contents/MacOS/* 2>/dev/null; true" ;;
  syslog)
    gsh "/usr/bin/log show --last ${2:-120}s --style compact --predicate '(process == \"chronod\" OR process == \"TauriWidgetExtension\" OR process == \"linkd\" OR process == \"tauri-plugin-widgets-example\") AND (eventMessage CONTAINS[c] \"tauri\" OR eventMessage CONTAINS[c] \"example\" OR process == \"TauriWidgetExtension\")' 2>/dev/null | grep -v '^Timestamp' | cut -c1-300" ;;
  # Quit as a user does: focus the app (its Dock icon: a title-bar click on a hidden window
  # hits the wallpaper), Cmd-Q (no Apple Events: those need an
  # Automation grant for sshd in the guest). The guest's screen sharing reads vncdo's `alt`
  # as Command: `super-q` (and `meta-q`) left the app running, so `quit` always failed.
  quit) vnc move "$(fb 1180)" "$(fb 835)" pause 0.3 mousedown 1 pause 0.1 mouseup 1 pause 0.5 key alt-q pause 0.5
    gsh "for i in \$(seq 1 10); do pgrep -f $APP/Contents/MacOS/ >/dev/null || { echo quit; exit 0; }; sleep 1; done; echo 'still running after 10 s'; exit 1" ;;
  # Launch, then move the window from where it opened to the pass position (title bar at
  # y 193, x 560..960) the coordinates assume. Where it opens varies (centred on a fresh
  # start, title bar at y 64; its last place on a relaunch): the title bar is
  # found by its red / yellow window buttons in a capture, not assumed.
  launch) gsh "open $APP; for i in \$(seq 1 20); do pgrep -f $APP/Contents/MacOS/ >/dev/null && { echo running; exit 0; }; sleep 1; done; echo 'not running after 20 s'; exit 1"
    sleep 4
    vnc capture "$SHOTS/.probe.png"
    read -r bx by <<<"$(window_buttons "$SHOTS/.probe.png")" || { log "FAILED: no window buttons in $SHOTS/.probe.png"; exit 1; }
    # 582,194: what window_buttons reads for the window at the pass position. A drag can fall
    # short (down: +130 px came out +121, cause not found), so each one is measured and the
    # rest dragged again, three at most.
    for try in 1 2 3; do
      log "window close button at $bx,$by (placed: 582,194)"
      (( bx >= 580 && bx <= 584 && by >= 192 && by <= 196 )) && exit 0
      "$0" drag "$((bx + 188))" "$by" 770 194
      vnc capture "$SHOTS/.probe.png"
      read -r bx by <<<"$(window_buttons "$SHOTS/.probe.png")" || { log "FAILED: no window buttons after the move"; exit 1; }
    done
    (( bx >= 580 && bx <= 584 && by >= 192 && by <= 196 )) || { log "FAILED: window at $bx,$by after 3 moves, not 582,194"; exit 1; } ;;
  dock-menu) "$0" rclick 1180 835 ;;
  # screensharingd exits 15 s after its last viewer leaves; a viewer that authenticates as
  # that timer fires wedges it (no ServerInit, the call times out: seen 03:31:33.774 auth,
  # 03:31:34.214 timer). A second, idle viewer held for the pass keeps the timer from arming.
  hold-start)
    pidf="$SHOTS/.vnc-hold.pid"
    if [[ -f "$pidf" ]] && kill -0 "$(cat "$pidf")" 2>/dev/null; then log "hold already up ($(cat "$pidf"))"; exit 0; fi
    PYTHONWARNINGS=ignore nohup timeout "${MAC_DEVICE_HOLD:-3600}" bash "$ROOT/scripts/sh/mac-vm.sh" vnc pause "${MAC_DEVICE_HOLD:-3600}" >/dev/null 2>&1 &
    echo $! > "$pidf"; sleep 8; kill -0 "$(cat "$pidf")" || { log "hold viewer died at start"; exit 1; }
    log "hold viewer up ($(cat "$pidf"))" ;;
  hold-stop)
    pidf="$SHOTS/.vnc-hold.pid"
    [[ -f "$pidf" ]] && { kill "$(cat "$pidf")" 2>/dev/null || true; rm -f "$pidf"; }
    log "hold viewer stopped" ;;
  *) sed -n '2,22p' "$0"; exit 2 ;;
esac
