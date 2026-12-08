#!/usr/bin/env bash
# Device pass of the example app in the UTM Linux guest (scripts/sh/linux-vm.sh), driven from
# the Mac over VNC (the session's own screen) and ssh, one check per call, one log per check:
#
#   scripts/sh/linux-device.sh <session> <check>   # target/logs/linux-device-<session>-<check>.log
#   scripts/sh/linux-device.sh <session> all
#
# Sessions: gnome-wayland | gnome-xorg | kde (switched with `linux-vm.sh session` when another is up).
# Shots: target/device/linux-vm/<session>/<name>.png (full screen) + <name>-crop.png (the widget /
# state), named <preset>-<size>[-<state>]. Checks:
#   presets    every preset at small / medium / large, as a widget window (layer normal) and on
#              the desktop layer (<preset>-<size>-desktop): rendered, fits its window, not blank
#   taps       Tasks: tap the first task (a `set` in the widget, no app round trip); Calculator:
#              C 5 − 2 − 1 = shows 2; the Calculator tap with the main window closed (app alive)
#   ticking    Analog Clock (1 s ticks), Live Metrics and Music (animation): shots apart differ
#   island     Controls tab: Download (compact, hover-expanded, updates, end), Music (Next, Pause:
#              equalizer still), Timer (compact, expanded, end)
#   quick      the launcher's "New note" .desktop action with the app quit starts it with the action
#   lifecycle  close the main window, quit (SIGTERM, as at logout), relaunch: preset kept
#   layer      where the desktop-layer widget lands and what is above it (KDE: layer-shell surface
#              at its x/y; GNOME Wayland: no layer-shell, the ordinary-window fallback; Xorg: DESKTOP)
#
# The app's main window is tiled to the right half (Super+Right) so widget windows, which the
# compositor places on Wayland, land in the free left half; page controls are clicked relative
# to the page's white card, found in each shot.
set -euo pipefail

ROOT="$(cd "$(dirname "$0")/../.." && pwd)"
SESSION="${1:-}"
CHECK="${2:-}"
V="$ROOT/scripts/sh/linux-vm.sh"
SHOTS="$ROOT/target/device/linux-vm/$SESSION"
LOGS="$ROOT/target/logs"
PY="$ROOT/target/vm-tools/venv/bin/python"
T="${LINUX_DEVICE_TIMEOUT:-60}"
mkdir -p "$SHOTS" "$LOGS"

log() { echo "linux-device: $*" >&2; }
fail() { log "FAILED: $*"; exit 1; }
RESULTS=()
result() { RESULTS+=("$1 | $SESSION | $2 | $3"); log "RESULT $1: $2 ($3)"; }

# One bounded guest call; what it waited for goes in the failure line.
bounded() {
  local what="$1"; shift
  local rc=0
  timeout "$T" "$@" || rc=$?
  if (( rc == 124 )); then log "TIMEOUT after ${T}s waiting for: $what"; fi
  if (( rc != 0 && rc != 124 )); then log "FAILED ($rc): $what"; fi
  return "$rc"
}
vnc() { PYTHONWARNINGS=ignore bounded "vnc $*" bash "$V" vnc "$@"; }
gsh() { bounded "ssh: $1" bash "$V" ssh "$1"; }

# Image helpers (Pillow from the vncdotool venv).
img() {
  "$PY" - "$@" <<'PY'
import sys
from PIL import Image, ImageChops, ImageStat
op, *a = sys.argv[1:]
def load(p): return Image.open(p).convert("RGB")
if op == "card":
    # Top-left of the example page's white card (14 px corners): the topmost row with a white
    # run of 400+ px in the right half, its left end 20 rows lower.
    im = load(a[0]); px = im.load(); W, H = im.size
    def run(y):
        best, start, n = (0, 0), None, 0
        for x in range(W // 2, W):
            if px[x, y] == (255, 255, 255):
                if start is None: start = x
                n = x - start + 1
                if n > best[0]: best = (n, start)
            else:
                start = None
        return best
    for y in range(0, H - 30):
        n, _ = run(y)
        if n >= 400:
            print(run(y + 20)[1], y); sys.exit(0)
    sys.exit(1)
elif op == "bbox":
    # Bounding box of what changed between two shots inside rect x y w h.
    A, B = load(a[0]), load(a[1])
    x, y, w, h = map(int, a[2:6])
    d = ImageChops.difference(A.crop((x, y, x + w, y + h)), B.crop((x, y, x + w, y + h))).convert("L").point(lambda v: 255 if v > 24 else 0)
    bb = d.getbbox()
    if not bb: sys.exit(1)
    print(bb[0] + x, bb[1] + y, bb[2] - bb[0], bb[3] - bb[1])
elif op == "crop":
    x, y, w, h = map(int, a[1:5])
    load(a[0]).crop((x, y, x + w, y + h)).save(a[5])
elif op == "diff":
    # Mean difference of rect x y w h between two shots (0 = identical).
    x, y, w, h = map(int, a[2:6])
    A, B = load(a[0]).crop((x, y, x + w, y + h)), load(a[1]).crop((x, y, x + w, y + h))
    print(round(ImageStat.Stat(ImageChops.difference(A, B).convert("L")).mean[0], 3))
elif op == "colors":
    # Distinct colours in rect x y w h (1 = blank).
    x, y, w, h = map(int, a[1:5])
    print(len(load(a[0]).crop((x, y, x + w, y + h)).getcolors(1 << 24) or []))
elif op == "sheet":
    # Contact sheet: out, then crops (labelled by file name), 6 per row.
    from PIL import ImageDraw
    out, files = a[0], a[1:]
    ims = [Image.open(f).convert("RGB") for f in files]
    cw = max(i.width for i in ims) + 10; ch = max(i.height for i in ims) + 24
    cols = 6; rows = (len(ims) + cols - 1) // cols
    sheet = Image.new("RGB", (cols * cw, rows * ch), (40, 40, 40)); d = ImageDraw.Draw(sheet)
    for k, (f, i) in enumerate(zip(files, ims)):
        x, y = (k % cols) * cw + 5, (k // cols) * ch + 20
        sheet.paste(i, (x, y)); d.text((x, y - 16), f.rsplit("/", 1)[-1].replace("-crop.png", ""), fill=(230, 230, 230))
    sheet.save(out)
PY
}

shot() { mkdir -p "$(dirname "$SHOTS/$1")"; vnc capture "$SHOTS/$1.png"; }
# Full shot + crop of rect "x y w h".
snap() {
  local name="$1" r="$2"
  shot "$name"
  # shellcheck disable=SC2086
  img crop "$SHOTS/$name.png" $r "$SHOTS/$name-crop.png"
  log "shot $SHOTS/$name.png (+ -crop: $r)"
}
click() { vnc move "$1" "$2" pause 0.2 mousedown 1 pause 0.1 mouseup 1 pause "${3:-0.6}"; }

# --- the app in the guest -----------------------------------------------------------------

# The session the guest shows now (gnome-wayland | gnome-xorg | kde | none).
current_session() {
  gsh 'id=$(loginctl list-sessions --no-legend | awk "\$3 == \"tauri\" && \$4 == \"seat0\" { print \$1 }" | head -1)
    [ -n "$id" ] || { echo none; exit 0; }
    t=$(loginctl show-session "$id" -p Type --value); d=$(loginctl show-session "$id" -p Desktop --value)
    case "$t:$d" in x11:*) echo gnome-xorg ;; wayland:*KDE*|wayland:plasma*) echo kde ;; wayland:*) echo gnome-wayland ;; *) echo none ;; esac'
}

CARD="$SHOTS/.card"   # "cx cy": the page card's top-left on screen
app_running() { gsh "pgrep -x widget-example >/dev/null"; }
js_log_mark() { gsh "wc -l < ~/.local/share/com.s00d.tauri-plugin-widgets-example/js-log.txt 2>/dev/null || echo 0"; }
# The app's log lines (js-log.txt, written by the page's addLog) after line $1.
js_log_since() { gsh "tail -n +$(( $1 + 1 )) ~/.local/share/com.s00d.tauri-plugin-widgets-example/js-log.txt 2>/dev/null; true"; }

# Start the app in the session (the user manager carries the session's display variables),
# tile its window to the right half, find the page card.
launch() {
  gsh "systemctl --user reset-failed widget-example.service 2>/dev/null; systemd-run --user --quiet --collect --unit=widget-example /usr/local/bin/widget-example ${1:-}"
  local deadline=$((SECONDS + 40))
  until app_running; do
    (( SECONDS < deadline )) || fail "app not running after 40 s"
    sleep 1
  done
  sleep 4
  tile
}
# Super+Right on the focused main window, then the card.
tile() {
  local deadline=$((SECONDS + 30)) c=""
  until c="$(shot .probe && img card "$SHOTS/.probe.png")"; do
    (( SECONDS < deadline )) || fail "page card not on screen ($SHOTS/.probe.png)"
    vnc key super-right pause 1.5
  done
  echo "$c" >"$CARD"
  log "page card at $c"
}
quit_app() {
  # SIGTERM as at logout; an instance the launcher started (quick) is not in the unit.
  gsh "systemctl --user stop widget-example.service 2>/dev/null; for p in \$(pgrep -x widget-example); do kill \$p; done; for i in \$(seq 1 20); do pgrep -x widget-example >/dev/null || exit 0; sleep 0.5; done; echo 'still running'; exit 1"
  rm -f "$CARD"
}
ensure_app() {
  if ! app_running; then launch; return; fi
  [[ -f "$CARD" ]] || tile
}
card() { [[ -f "$CARD" ]] || fail "no page card (app not launched)"; cat "$CARD"; }
# Card coordinates (CSS px from the card's top-left) -> screen.
at() { local cx cy; read -r cx cy <<<"$(card)"; echo "$((cx + $1)) $((cy + $2))"; }
cclick() { local x y; read -r x y <<<"$(at "$1" "$2")"; click "$x" "$y" "${3:-0.6}"; }

# The page's controls, card px (496-px card: the window is wider than the 520-px container).
TAB_PRESETS="93 98"; TAB_CONTROLS="401 98"
SIZE_SELECT="87 142"; LAYER_SELECT="212 142"; OPEN_BTN="329 142"; CLOSE_BTN="418 142"
DEMO_DOWNLOAD="222 192"; DEMO_MUSIC="425 192"; DEMO_TIMER="46 216"
PRESETS=(weather fitness tasks revenue music crypto system calendar social quote battery countdown
  analogClock trafficLight liveMetrics calculator userProfile darkModeDemo upcomingPayments)
ROWS=(171 259 343 427 515 603 687)
preset_xy() { local i="$1"; echo "$((90 + (i % 3) * 157)) ${ROWS[$((i / 3))]}"; }
preset_index() { local i; for i in "${!PRESETS[@]}"; do [[ "${PRESETS[$i]}" == "$1" ]] && { echo "$i"; return; }; done; fail "no preset $1"; }
apply_preset() {
  local x y
  cclick $TAB_PRESETS 0.4
  read -r x y <<<"$(preset_xy "$(preset_index "$1")")"
  cclick "$x" "$y" "${2:-2}"
}
# A <select> option: the popup lists its options 24 px apart, the first 28 px below the box.
pick() {
  local sx sy
  read -r sx sy <<<"$1"
  cclick "$sx" "$sy" 0.6
  cclick "$((sx - 17))" "$((sy + 28 + 24 * $2))" 0.4
}
SIZES=(small medium large)
declare_dims() { case "$1" in small) echo "170 170" ;; medium) echo "360 170" ;; large) echo "360 380" ;; esac; }

# Open the widget window at size $1 / layer $2 (normal | desktop); its rect (screen) in $WIDGET.
# Found as what changed in the left half between a shot before and after; the expected size
# pins it (a widget with transparent edges changes less than its window).
WIDGET=""
open_widget() {
  local size="$1" layer="$2" i w h bb x y bw bh
  cclick $TAB_CONTROLS 0.5
  gsh "true"
  cclick $CLOSE_BTN 1.2
  shot .before
  for i in "${!SIZES[@]}"; do [[ "${SIZES[$i]}" == "$size" ]] && pick "$SIZE_SELECT" "$i"; done
  pick "$LAYER_SELECT" "$([[ "$layer" == desktop ]] && echo 1 || echo 0)"
  cclick $OPEN_BTN 3
  shot .after
  read -r w h <<<"$(declare_dims "$size")"
  # From x 70 / y 34: the GNOME dock and top bar change too. A widget at the work area's
  # corner is cut there, its right / bottom edge is not: the origin comes from that edge.
  bb="$(img bbox "$SHOTS/.before.png" "$SHOTS/.after.png" 70 34 880 1100)" || { WIDGET=""; log "no widget window appeared ($size, $layer)"; return 1; }
  read -r x y bw bh <<<"$bb"
  log "widget $size/$layer changed rect $bb (window ${w}x${h})"
  (( x > 70 || bw >= w )) || x=$((x + bw - w))
  (( y > 34 || bh >= h )) || y=$((y + bh - h))
  WIDGET="$x $y $w $h"
  echo "$WIDGET" >"$SHOTS/.widget"
}

# --- checks ---------------------------------------------------------------------------------

check_presets() {
  ensure_app
  local layer size p suffix
  for layer in normal desktop; do
    for size in "${SIZES[@]}"; do
      apply_preset weather 1
      if ! open_widget "$size" "$layer"; then result "presets $size $layer" FAIL "$SHOTS/.after.png"; continue; fi
      suffix=""; [[ "$layer" == desktop ]] && suffix="-desktop"
      local crops=()
      local prev="" tries
      for p in "${PRESETS[@]}"; do
        apply_preset "$p" 2.5
        snap "presets/$p-$size$suffix" "$WIDGET"
        # A widget still showing the previous preset (a slow apply): shoot again, 10 s at most.
        tries=0
        # shellcheck disable=SC2086
        while [[ -n "$prev" ]] && (( tries < 10 )) &&
          awk -v d="$(img diff "$prev" "$SHOTS/presets/$p-$size$suffix.png" $WIDGET)" 'BEGIN { exit !(d < 2) }'; do
          tries=$((tries + 1)); sleep 1
          snap "presets/$p-$size$suffix" "$WIDGET"
        done
        (( tries < 10 )) || result "preset $p $size$suffix" "FAIL still the previous preset" "$SHOTS/presets/$p-$size$suffix-crop.png"
        prev="$SHOTS/presets/$p-$size$suffix.png"
        local n
        # shellcheck disable=SC2086
        n="$(img colors "$SHOTS/presets/$p-$size$suffix.png" $WIDGET)"
        log "$p $size$suffix: $n colours"
        (( n > 12 )) || result "preset $p $size$suffix" "FAIL blank ($n colours)" "$SHOTS/presets/$p-$size$suffix-crop.png"
        crops+=("$SHOTS/presets/$p-$size$suffix-crop.png")
      done
      img sheet "$SHOTS/presets/sheet-$size$suffix.png" "${crops[@]}"
      log "sheet $SHOTS/presets/sheet-$size$suffix.png"
    done
  done
  cclick $TAB_CONTROLS 0.5
  cclick $CLOSE_BTN 1
}

check_taps() {
  ensure_app
  local m x y r
  # Tasks, small: the first task row toggles in the widget itself (a `set`).
  apply_preset tasks 1
  open_widget small normal
  read -r x y _ _ <<<"$WIDGET"
  snap taps/tasks-small-before "$WIDGET"
  click "$((x + TASK_X))" "$((y + TASK_Y))" 2
  snap taps/tasks-small-after-tap "$WIDGET"
  r="$(img diff "$SHOTS/taps/tasks-small-before.png" "$SHOTS/taps/tasks-small-after-tap.png" $WIDGET)"
  log "tasks tap: widget diff $r"
  result "taps tasks small" "$(awk -v d="$r" 'BEGIN { print (d > 0.5) ? "PASS" : "FAIL" }') (diff $r)" "$SHOTS/taps/tasks-small-after-tap-crop.png"

  # Calculator, medium: C 5 − 2 − 1 = -> 2.
  apply_preset calculator 1
  open_widget medium normal
  read -r x y _ _ <<<"$WIDGET"
  m="$(js_log_mark)"
  snap taps/calculator-medium-before "$WIDGET"
  local k i=0
  for k in C 5 - 2 - 1 =; do
    i=$((i + 1))
    read -r kx ky <<<"$(calc_key "$k")"
    click "$((x + kx))" "$((y + ky))" 1.2
    snap "taps/calculator-medium-$i-$k" "$WIDGET"
  done
  sleep 1
  snap taps/calculator-medium-result "$WIDGET"
  js_log_since "$m"
  result "taps calculator medium" "see shot (expect 2)" "$SHOTS/taps/calculator-medium-result-crop.png"

  # The main window closed (the app lives on with its widget window): C 5 − 2 = -> 3.
  # A widget window belongs to the app process on Linux, so there is no "app quit" variant.
  cclick 248 30 0.5
  vnc key alt-f4 pause 2
  app_running || fail "the app exited with its main window"
  for k in C 5 - 2 =; do
    read -r kx ky <<<"$(calc_key "$k")"
    click "$((x + kx))" "$((y + ky))" 1.2
  done
  sleep 1
  snap taps/calculator-medium-main-closed "$WIDGET"
  result "taps calculator medium, main window closed" "see shot (expect 3)" "$SHOTS/taps/calculator-medium-main-closed-crop.png"
  quit_app
}
# Calculator medium key centres (widget px), measured on the guest.
calc_key() { case "$1" in C) echo "$CALC_C" ;; 5) echo "$CALC_5" ;; -) echo "$CALC_MINUS" ;; 2) echo "$CALC_2" ;; 1) echo "$CALC_1" ;; =) echo "$CALC_EQ" ;; esac; }
# Tasks small: the "Call dentist" check box.
TASK_X=18; TASK_Y=88
CALC_C="50 65"; CALC_5="137 108"; CALC_MINUS="309 108"; CALC_2="137 130"; CALC_1="50 130"; CALC_EQ="309 152"

check_ticking() {
  ensure_app
  local p r
  for p in analogClock liveMetrics music; do
    apply_preset "$p" 1
    open_widget medium normal
    snap "ticking/$p-medium-t0" "$WIDGET"
    sleep 3
    snap "ticking/$p-medium-t3" "$WIDGET"
    # shellcheck disable=SC2086
    r="$(img diff "$SHOTS/ticking/$p-medium-t0.png" "$SHOTS/ticking/$p-medium-t3.png" $WIDGET)"
    result "ticking $p medium" "$(awk -v d="$r" 'BEGIN { print (d > 0.05) ? "PASS" : "FAIL" }') (diff $r)" "$SHOTS/ticking/$p-medium-t3-crop.png"
  done
  cclick $TAB_CONTROLS 0.5
  cclick $CLOSE_BTN 1
}

# The island window: what changed outside the page between two shots.
island_rect() { img bbox "$1" "$2" 66 0 920 400; }
# Click a demo button, then wait (20 s at most) for the page to log `want`: the island's
# start takes several seconds on Xorg, a fixed pause shot an empty screen.
demo() {
  local n x y deadline=$((SECONDS + 20))
  # Count the matching lines (the log file is not only appended: a line-number mark from
  # before the click matched an older start).
  local count="grep -c '$2' ~/.local/share/com.s00d.tauri-plugin-widgets-example/js-log.txt 2>/dev/null; true"
  n="$(gsh "$count")"
  read -r x y <<<"$1"
  cclick "$x" "$y" 0.3
  until (( $(gsh "$count") > n )); do
    (( SECONDS < deadline )) || { log "TIMEOUT after 20s waiting for the log line: $2"; return 1; }
    sleep 1
  done
  sleep 1.5
}
check_island() {
  ensure_app
  local b r x y w h
  cclick $TAB_CONTROLS 0.8
  shot island/00-before
  demo "$DEMO_DOWNLOAD" "Download: started" || true
  shot island/03-download-compact
  r="$(island_rect "$SHOTS/island/00-before.png" "$SHOTS/island/03-download-compact.png")" || { result "island download" "FAIL no island" "$SHOTS/island/03-download-compact.png"; return; }
  read -r x y w h <<<"$r"
  log "island compact at $r"
  # The island and its expanded pill: top centre, or the work area's corner where the
  # compositor places it (GNOME Wayland, no layer-shell). Not the page on the right.
  if (( x < 460 )); then ISL="60 0 900 420"; else ISL="460 0 1000 420"; fi
  img crop "$SHOTS/island/03-download-compact.png" "$((x - 20))" 0 "$((w + 40))" "$((y + h + 20))" "$SHOTS/island/03-download-compact-crop.png"
  # Hover: the expanded pill, then a later frame (progress moves), then done and ended.
  local cxp=$((x + w / 2)) cyp=$((y + h / 2)) i="$SHOTS/island"
  vnc move "$cxp" "$cyp" pause 1.5 capture "$i/04-download-expanded.png" pause 2 capture "$i/05-download-expanded-later.png" \
    pause 5 capture "$i/06-download-done.png" move 700 900 pause 3 capture "$i/07-download-ended.png" pause 0.3
  for f in 04-download-expanded 05-download-expanded-later 06-download-done 07-download-ended; do
    img crop "$i/$f.png" $ISL "$i/$f-crop.png"
  done
  # Music: compact, hover, Next, Pause (equalizer still across 3 s), end.
  demo "$DEMO_MUSIC" "Music: started" || true
  shot island/10-music-compact
  r="$(island_rect "$SHOTS/island/00-before.png" "$SHOTS/island/10-music-compact.png")" || r="$x $y $w $h"
  read -r x y w h <<<"$r"
  cxp=$((x + w / 2)); cyp=$((y + h / 2))
  vnc move "$cxp" "$cyp" pause 1.5 capture "$i/12-music-expanded.png"
  echo "$cxp $cyp" >"$i/.music-centre"
  for f in 10-music-compact 12-music-expanded; do img crop "$i/$f.png" $ISL "$i/$f-crop.png"; done
  log "music: expanded shot $i/12-music-expanded.png; Next/Pause by MUSIC_NEXT / MUSIC_PAUSE (screen px)"
  # Measured on 12-music-expanded per session (the island sits where the compositor puts it).
  case "$SESSION" in
    gnome-wayland) : "${MUSIC_NEXT:=380 108}" "${MUSIC_PAUSE:=264 108}" ;;
    gnome-xorg) : "${MUSIC_NEXT:=1074 114}" "${MUSIC_PAUSE:=958 114}" ;;
  esac
  if [[ -n "${MUSIC_NEXT:-}" ]]; then
    read -r nx ny <<<"$MUSIC_NEXT"; read -r px py <<<"$MUSIC_PAUSE"
    vnc move "$nx" "$ny" pause 0.3 mousedown 1 pause 0.1 mouseup 1 pause 1.5 capture "$i/13-music-after-next.png" \
      move "$px" "$py" pause 0.3 mousedown 1 pause 0.1 mouseup 1 pause 2 capture "$i/14-music-after-pause.png" \
      pause 3 capture "$i/15-music-paused-3s.png" pause 0.3
    for f in 13-music-after-next 14-music-after-pause 15-music-paused-3s; do img crop "$i/$f.png" $ISL "$i/$f-crop.png"; done
    r="$(img diff "$i/14-music-after-pause.png" "$i/15-music-paused-3s.png" $ISL)"
    result "island music paused equalizer still" "$(awk -v d="$r" 'BEGIN { print (d < 0.05) ? "PASS" : "FAIL" }') (diff $r)" "$i/15-music-paused-3s-crop.png"
  fi
  vnc move 700 900 pause 1
  cclick $DEMO_MUSIC 2
  shot island/16-music-ended
  img crop "$i/16-music-ended.png" $ISL "$i/16-music-ended-crop.png"
  # Timer: compact, expanded, a later frame, end.
  demo "$DEMO_TIMER" "Timer: started" || true
  shot island/20-timer-compact
  r="$(island_rect "$SHOTS/island/00-before.png" "$SHOTS/island/20-timer-compact.png")" || r="$x $y $w $h"
  read -r x y w h <<<"$r"
  vnc move "$((x + w / 2))" "$((y + h / 2))" pause 1.5 capture "$i/21-timer-expanded.png" pause 3 capture "$i/22-timer-expanded-3s.png" move 700 900 pause 0.5
  cclick $DEMO_TIMER 2.5
  shot island/23-timer-ended
  for f in 20-timer-compact 21-timer-expanded 22-timer-expanded-3s 23-timer-ended; do img crop "$i/$f.png" $ISL "$i/$f-crop.png"; done
  r="$(img diff "$i/21-timer-expanded.png" "$i/22-timer-expanded-3s.png" $ISL)"
  result "island timer ticks" "$(awk -v d="$r" 'BEGIN { print (d > 0.01) ? "PASS" : "FAIL" }') (diff $r)" "$i/22-timer-expanded-3s-crop.png"
  js_log_since 0 | tail -n 30
}

check_quick() {
  quit_app || true
  local m
  m="$(js_log_mark)"
  case "$SESSION" in
    gnome-*)
      # The launcher pinned to the dock; its context menu lists the .desktop actions.
      gsh "gsettings set org.gnome.shell favorite-apps \"['widget-example.desktop', 'org.gnome.Nautilus.desktop']\""
      sleep 2
      shot quick/01-dock
      # The first dock icon; its menu with the app quit: New Window, New note, Unpin.
      : "${QUICK_ICON:=33 68}" "${QUICK_ITEM:=122 118}"
      ;;
  esac
  log "quick: right-click the launcher at QUICK_ICON, then its 'New note' at QUICK_ITEM (screen px)"
  if [[ -n "${QUICK_ICON:-}" ]]; then
    read -r ix iy <<<"$QUICK_ICON"; read -r qx qy <<<"$QUICK_ITEM"
    vnc move "$ix" "$iy" pause 0.3 mousedown 3 pause 0.2 mouseup 3 pause 1.2 capture "$SHOTS/quick/02-menu.png" \
      move "$qx" "$qy" pause 0.3 mousedown 1 pause 0.1 mouseup 1 pause 0.5
    local deadline=$((SECONDS + 40))
    until js_log_since "$m" | grep -q 'Quick action: "compose"'; do
      (( SECONDS < deadline )) || break
      sleep 2
    done
    shot quick/03-app-after-action
    js_log_since "$m"
    if js_log_since "$m" | grep -q 'Quick action: "compose"'; then result "quick action New note (app quit)" PASS "$SHOTS/quick/03-app-after-action.png"
    else result "quick action New note (app quit)" FAIL "$SHOTS/quick/03-app-after-action.png"; fi
  fi
  rm -f "$CARD"
}

check_lifecycle() {
  ensure_app
  local m
  apply_preset countdown 1
  open_widget small normal
  snap lifecycle/01-before-quit "$WIDGET"
  # The window manager's close on the main window (its title bar button: Alt+F4 on the focus).
  cclick 248 30 0.5
  vnc key alt-f4 pause 2
  shot lifecycle/02-main-closed
  if app_running; then
    log "main window closed, app still running (its widget window keeps it alive)"
    result "lifecycle close main window" "app keeps running with the widget" "$SHOTS/lifecycle/02-main-closed.png"
  else
    result "lifecycle close main window" "app exited" "$SHOTS/lifecycle/02-main-closed.png"
  fi
  quit_app || true
  shot lifecycle/03-quit
  m="$(js_log_mark)"
  launch
  sleep 3
  shot lifecycle/04-relaunched
  js_log_since "$m"
  if js_log_since "$m" | grep -q 'Applied "Countdown"'; then result "lifecycle relaunch preset kept" PASS "$SHOTS/lifecycle/04-relaunched.png"
  else result "lifecycle relaunch preset kept" FAIL "$SHOTS/lifecycle/04-relaunched.png"; fi
}

check_layer() {
  ensure_app
  apply_preset weather 1
  open_widget small desktop || true
  shot layer/01-desktop-widget
  gsh "xprop -root _NET_ACTIVE_WINDOW 2>/dev/null; for w in \$(xdotool search --name desktop-widget 2>/dev/null); do xprop -id \$w _NET_WM_WINDOW_TYPE _NET_WM_STATE WM_NAME; xdotool getwindowgeometry \$w; done; true"
  # A normal window dragged over the widget: a desktop-layer widget stays below it.
  cclick 248 30 0.3
  vnc key super-left pause 1.5
  shot layer/02-main-over-widget
  vnc key super-right pause 1.5
  tile
  [[ -n "$WIDGET" ]] && img crop "$SHOTS/layer/02-main-over-widget.png" $WIDGET "$SHOTS/layer/02-main-over-widget-crop.png"
  result "layer desktop placement" "see shots" "$SHOTS/layer/01-desktop-widget.png"
  cclick $TAB_CONTROLS 0.5
  cclick $CLOSE_BTN 1
}

run() {
  local name="$1"
  echo "== $SESSION $name (log: $LOGS/linux-device-$SESSION-$name.log)"
  RESULTS=()
  { "check_${name//-/_}"; printf '%s\n' "${RESULTS[@]+"${RESULTS[@]}"}" | sed 's/^/RESULTROW /'; } >"$LOGS/linux-device-$SESSION-$name.log" 2>&1
  grep '^RESULTROW ' "$LOGS/linux-device-$SESSION-$name.log" | sed 's/^RESULTROW //' || true
}

case "$SESSION" in gnome-wayland|gnome-xorg|kde) ;; *) sed -n '2,25p' "$0"; exit 2 ;; esac
case "$CHECK" in presets|taps|ticking|island|quick|lifecycle|layer|all) ;; *) sed -n '2,25p' "$0"; exit 2 ;; esac
if [[ "$(current_session)" != "$SESSION" ]]; then
  bash "$V" session "$SESSION"
  rm -f "$CARD"
fi
if [[ "$CHECK" == all ]]; then
  for c in presets taps ticking island quick lifecycle layer; do run "$c"; done
else
  run "$CHECK"
fi
