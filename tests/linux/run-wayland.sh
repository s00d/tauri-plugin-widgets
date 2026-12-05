#!/usr/bin/env bash
# Wayland + sway headless: assert a layer_shell surface exists.
set -euo pipefail

cd /work
mkdir -p out/png/linux-wayland

export XDG_RUNTIME_DIR="${XDG_RUNTIME_DIR:-/tmp/xdg-wshot}"
mkdir -p "$XDG_RUNTIME_DIR"
chmod 700 "$XDG_RUNTIME_DIR"
export WLR_BACKENDS=headless
export WLR_LIBINPUT_NO_DEVICES=1
# Software renderer: grim captured an empty frame from sway's GLES renderer on llvmpipe.
export WLR_RENDERER="${WLR_RENDERER:-pixman}"
export GDK_BACKEND=wayland

pkill -x sway 2>/dev/null || true
pkill -f widget-probe 2>/dev/null || true
sleep 0.5

sway -c tests/linux/sway.conf >/tmp/sway-wshot.log 2>&1 &
SWAY_PID=$!
sleep 2

# Discover WAYLAND_DISPLAY (usually wayland-1 under headless).
export WAYLAND_DISPLAY="${WAYLAND_DISPLAY:-wayland-1}"
if [[ ! -S "$XDG_RUNTIME_DIR/$WAYLAND_DISPLAY" ]]; then
  for cand in "$XDG_RUNTIME_DIR"/wayland-*; do
    if [[ -S "$cand" ]]; then
      export WAYLAND_DISPLAY="$(basename "$cand")"
      break
    fi
  done
fi
echo "wayland display: ${WAYLAND_DISPLAY:-none}"

FEATURES_ARGS=(--features layer-shell)

fx="${1:-tests/fixtures/presets/weather.json}"
size="${2:-small}"
name=$(basename "$fx" .json)

# Build first (in the foreground): a background `cargo run` raced the fixed wait below.
cargo build --quiet --release --manifest-path examples/widget-probe/Cargo.toml "${FEATURES_ARGS[@]}"
"${CARGO_TARGET_DIR:-examples/widget-probe/target}/release/widget-probe" "$fx" "$size" &
APP=$!
sleep 4

# The probe is not an ordinary toplevel (sway's tree lists toplevels, not layer surfaces)…
export SWAYSOCK="${SWAYSOCK:-$(ls "$XDG_RUNTIME_DIR"/sway-ipc.*.sock 2>/dev/null | head -1)}"
tree=$(swaymsg -t get_tree) || { echo "FAIL: no sway IPC"; kill "$APP" "$SWAY_PID" 2>/dev/null; exit 1; }
if jq -e '.. | objects | select(.name? == "widget-probe")' <<<"$tree" >/dev/null; then
  echo "FAIL: widget-probe is an ordinary window, not a layer-shell surface"
  kill "$APP" 2>/dev/null || true
  kill "$SWAY_PID" 2>/dev/null || true
  exit 1
fi

# …and its surface draws (widget-probe opens at 40,40): a layer window sized only by its
# default size gave the webview no allocation and stayed empty. Polled: the first frame
# comes when the page has rendered.
colors=0
for _ in $(seq 1 30); do
  grim "out/png/linux-wayland/$name.png" || true
  colors=$(convert "out/png/linux-wayland/$name.png" -crop 158x158+40+40 -format '%k' info: 2>/dev/null || echo 0)
  [[ "${colors:-0}" -gt 1 ]] && break
  sleep 0.5
done
if [[ "${colors:-0}" -le 1 ]]; then
  echo "FAIL: layer surface is empty ($name)"
  kill "$APP" 2>/dev/null || true
  kill "$SWAY_PID" 2>/dev/null || true
  exit 1
fi
kill "$APP" 2>/dev/null || true
wait "$APP" 2>/dev/null || true
kill "$SWAY_PID" 2>/dev/null || true
echo "linux wayland: OK ($name)"
