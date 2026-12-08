#!/usr/bin/env bash
# Interactive Windows device pass on the UTM VM (ssh host utm-win), driven from the Mac.
# The guest scripts live in scripts/win/device (copied to C:\work\device); everything that
# needs the desktop (UIA, input, screenshots) runs in the logged-on session through ui.ps1.
#
#   scripts/sh/win-device.sh build           # example.exe + example-notify.exe (cargo xwin, x64)
#   scripts/sh/win-device.sh install         # sync repo + scripts, provider package, app exes
#   scripts/sh/win-device.sh ui <x.ps1> [args]   # one guest script in the desktop session
#   scripts/sh/win-device.sh ssh <x.ps1> [args]  # one guest script over plain ssh
#   scripts/sh/win-device.sh pass            # the whole pass (install, then every check)
#   scripts/sh/win-device.sh fetch           # guest shots -> target/device/windows/shots
#   scripts/sh/win-device.sh clean           # stop/remove what the pass installed
#   scripts/sh/win-device.sh down            # shut the VM down
#
# Logs: target/logs/win-device-<step>.log. x64 under emulation: native ARM64 fails on `ring`.
set -euo pipefail

ROOT="$(cd "$(dirname "$0")/../.." && pwd)"
HOST="${UTM_WIN_HOST:-utm-win}"
VM="${UTM_WIN_VM:-Windows}"
LOGS="$ROOT/target/logs"
BIN="$ROOT/target/device/windows/bin"
SHOTS="$ROOT/target/device/windows/shots"
EXAMPLE="$ROOT/examples/tauri-plugin-widgets-example"
mkdir -p "$LOGS" "$BIN" "$SHOTS"

log() { echo "win-device: $*"; }

# Guest script over ssh (no desktop). Args are PowerShell arguments.
gssh() {
  local s="$1"; shift
  ssh "$HOST" "powershell -NoProfile -ExecutionPolicy Bypass -File C:\\work\\device\\$s $*"
}

# Guest script in the desktop session. Args: one PowerShell argument line, sent base64 so
# quotes, commas and non-ASCII labels survive ssh and both PowerShell parsers.
gui() {
  local s="$1"; shift
  local b64=""
  if [[ $# -gt 0 ]]; then b64="$(printf '%s' "$*" | base64 | tr -d '\n')"; fi
  # UI_TIMEOUT: hang detector per check (ui.ps1 stops the task and exits 1), not pacing.
  ssh -o ServerAliveInterval=15 "$HOST" "powershell -NoProfile -ExecutionPolicy Bypass -File C:\\work\\device\\ui.ps1 -Script $s -TimeoutSec ${UI_TIMEOUT:-240} ${b64:+-ArgB64 $b64}"
}

push_scripts() {
  ssh "$HOST" "New-Item -ItemType Directory -Force C:\\work\\device, C:\\work\\app | Out-Null"
  scp -q "$ROOT"/scripts/win/device/*.ps1 "${HOST}:C:/work/device/"
}

build() {
  # Release + custom-protocol: the page is embedded (no dev server). mt.exe = llvm-mt.
  mkdir -p "$ROOT/target/xwin-bin"
  ln -sf "$(command -v llvm-mt || echo /opt/homebrew/opt/llvm/bin/llvm-mt)" "$ROOT/target/xwin-bin/mt.exe"
  log "frontend"
  pnpm -C "$EXAMPLE" build > "$LOGS/win-device-frontend.log" 2>&1
  local surface
  for surface in island notification; do
    log "cargo xwin build ($surface)"
    (cd "$EXAMPLE/src-tauri" && \
      TAURI_CONFIG="{\"plugins\":{\"widgets\":{\"activitySurface\":\"$surface\"}}}" \
      PATH="$ROOT/target/xwin-bin:$PATH" CARGO_TARGET_DIR="$ROOT/target/xwin" \
      cargo xwin build --release --features tauri/custom-protocol --target x86_64-pc-windows-msvc) \
      > "$LOGS/win-device-xwin-$surface.log" 2>&1
    local name=example.exe
    [[ "$surface" == notification ]] && name=example-notify.exe
    cp "$ROOT/target/xwin/x86_64-pc-windows-msvc/release/tauri-plugin-widgets-example.exe" "$BIN/$name"
  done
  log "built: $(ls "$BIN")"
}

install() {
  bash "$ROOT/scripts/sh/win-up.sh" > "$LOGS/win-device-up.log" 2>&1
  bash "$ROOT/scripts/win/sync.sh" > "$LOGS/win-device-sync.log" 2>&1
  push_scripts
  gui app-stop.ps1 > /dev/null
  log "provider package"
  gssh provider.ps1 -NoRegister > "$LOGS/win-device-provider.log" 2>&1
  gui provider.ps1 -SkipBuild >> "$LOGS/win-device-provider.log" 2>&1
  log "app exes"
  scp -q "$BIN/example.exe" "$BIN/example-notify.exe" "${HOST}:C:/work/app/"
}

fetch() {
  scp -q -r "${HOST}:C:/work/out/shots/*" "$SHOTS/"
  log "shots in $SHOTS"
}

# One check: its guest output goes to target/logs/win-device-<name>.log and the terminal.
FAILED=()
check() {
  local name="$1"; shift
  log "== $name"
  if ! gui "$@" 2>&1 | tee "$LOGS/win-device-$name.log"; then
    log "FAIL $name (see $LOGS/win-device-$name.log)"; FAILED+=("$name")
  fi
}

PRESETS='Weather,Fitness,Tasks,Revenue,Music,Crypto,System,Calendar,Social,Quote,Battery,Countdown,Analog Clock,Traffic Light,Live Metrics,Calculator,User Profile,Dark Mode Demo,Upcoming Payments'

pass() {
  install
  ssh "$HOST" "Remove-Item -Recurse -Force C:\\work\\out\\shots, C:\\work\\out\\frames -ErrorAction SilentlyContinue; exit 0"
  check start app-start.ps1
  check pin board-pin.ps1
  # Every preset at every Board size (one card, resized from its menu).
  local size
  local p
  for size in Small Medium Large; do
    check "size-$size" board-menu.ps1 "-Item '$size' -Shot size-$size"
    # One call (and log) per preset: progress shows, a stuck one fails alone.
    IFS=, read -r -a list <<< "$PRESETS"
    for p in "${list[@]}"; do
      check "preset-$size-${p// /}" preset.ps1 "-Presets '$p' -Prefix $size"
    done
  done
  # Taps: a local `set` tap, an app action, then the calculator chain with the app closed
  # (the app takes the queued actions and the queued taps behind them, in order, at start).
  check tap-preset preset.ps1 "-Presets 'Tasks' -Prefix tap"
  check tap-set board-tap.ps1 "-Keys '*Buy groceries,Add Task' -Shot tap-tasks -AnyType"
  check calc-preset preset.ps1 "-Presets 'Calculator' -Prefix calc"
  check calc-stop app-stop.ps1
  # The Board's labels are ASCII (the card maps the U+2212 minus key to "-").
  check calc-closed board-tap.ps1 "-Keys 'C,5,-,2,-,1,=' -Shot calc-closed"
  check calc-reopen app-start.ps1
  check calc-result snap.ps1 "-Board -Name calc-result"
  # Background updates with the app closed: the timer card moves each minute.
  check watch-preset preset.ps1 "-Presets 'Countdown' -Prefix watch"
  check watch watch.ps1 "-AppClosed -Count 3 -EveryS 65"
  check watch-start app-start.ps1
  # Desktop widget windows: normal (with taps), then behind the desktop icons (display
  # only: the icon view takes the clicks; it must show and stay on Win+D).
  check desk-preset preset.ps1 "-Presets 'Calculator' -Prefix desk -NoBoard"
  check desk-normal desk.ps1 "-Size medium -Layer normal -Keys '7,8' -Name desk-normal"
  check desk-desktop desk.ps1 "-Size medium -Layer desktop -Name desk-desktop -Fresh"
  # Live activities: island (compact, expanded, buttons, end), then toasts of the notify build.
  check island-download island.ps1 "-Demo Download -EndWaitS 12 -Name island-download"
  check island-music island.ps1 "-Demo Music -Tap Next -Name island-music"
  # The toast is text + an in-place progress bar: it has no buttons to tap.
  check toast toast.ps1 "-Demo Download -Tap ''"
  check toast-stop app-stop.ps1
  check toast-back app-start.ps1
  # Tray menu, jump list, lifecycle.
  check tray tray.ps1 "-Ups 1 -Shot tray"
  check jumplist jumplist.ps1 "-Pick 'New note' -Enter"
  check lifecycle lifecycle.ps1 "-QuitUps 2"
  fetch
  if (( ${#FAILED[@]} )); then log "failed checks: ${FAILED[*]}"; return 1; fi
  log "all checks ran; read the logs and shots for the verdicts"
}

case "${1:-}" in
  build) build ;;
  install) install ;;
  ui) shift; push_scripts; gui "$@" ;;
  ssh) shift; push_scripts; gssh "$@" ;;
  pass) pass ;;
  fetch) fetch ;;
  clean) push_scripts; gui cleanup.ps1 ;;
  down)
    ssh "$HOST" "shutdown /s /t 0" || true
    until utmctl status "$VM" 2>/dev/null | grep -q stopped; do sleep 3; done
    log "VM $(utmctl status "$VM")"
    ;;
  *) sed -n '2,15p' "$0"; exit 2 ;;
esac
