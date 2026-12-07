#!/usr/bin/env bash
# Wear OS e2e on emulators (ADR 0014, design §10.6): the plugin's real Data Layer code on a
# phone and two watches, no fakes.
#   - phone:  tests/wear-e2e/phone (the plugin core + :wear-phone, E2eWriter writes the stores)
#   - watch:  tests/wear-e2e/watch (the init-android --wear app over :wear, E2eHooks)
#   - face:   tests/wear-e2e/face  (WFF, two slots defaulting to our complication source)
#   - http:   scripts/sh/wear-http.mjs on the host (10.0.2.2 from the emulators)
#
# Pairing, no Google account and no companion app (simee #424, "route B"): a rooted
# `google_apis` phone gets the GMS Phenotype flag `may_run_without_wearable_app` and a Network
# server row in GMS connectionconfig.db; the host forwards tcp:5601 to it; each watch's GMS
# dials 10.0.2.2:5601 itself. Private flag and schema: if a GMS update breaks it, this script
# fails at "pair" with the evidence, never skips.
#
# Scenarios (each waits for its log lines with a deadline, then checks the stores):
#   S1  mirror: a phone write reaches both watches (context applied, mirrored=true); delay logged
#   S2  watch app process killed / force-stopped: the listener (or start()) catches up
#   S3  phone app killed, tile tap: the outbox goes as a data item (via=item), one $tap
#   S4  duplicate: the same outbox again → applied=false
#   S5  offline: watch1 in airplane mode, two taps, back online → each applied once
#   S6  reset: phone store cleared (pm clear) with an unacked tap → applied=false, force=true
#   S7  request path: phone process up → via=request
#   S8  complications: the test face, SHORT_TEXT + MONOCHROMATIC_IMAGE slots drawn, picker
#       selection per slot
#   S9  two watches: a tap on W1 reaches W2 after the phone applies it; each outbox acked
#   S10 groups and instances: two groups, both listed in the watch app; a second tile (the
#       second tile service: the carousel offers each once) picks the other group
#   S11 images and activities: store image + url image as blobs; an activity → one ongoing
#       notification on the watch; its action reaches the phone queue
#   S12 source and secrets: the watch fetches from the fixture server with the secret header
#       on a listed host only; with the phone link cut it still fetches; a link is handed to
#       the phone (no companion app: the url is shown); watchSecrets off deletes them
#
#   pnpm e2e:wear                          # every scenario
#   bash scripts/sh/wear-e2e.sh S1 S3      # some
#   WEAR_E2E_KEEP=1 …                      # leave the emulators running
#
# Logs: target/logs/wear-e2e.log (+ -phone / -watch1 / -watch2 logcat, -http, -gradle);
# screenshots in target/logs/wear-e2e/.
set -euo pipefail

ROOT="$(cd "$(dirname "$0")/../.." && pwd)"
LOG_DIR="${ROOT}/target/logs"
SHOT_DIR="${LOG_DIR}/wear-e2e"
NAME="wear-e2e"
LOG="${LOG_DIR}/${NAME}.log"
SDK="${ANDROID_HOME:-${ANDROID_SDK_ROOT:-${HOME}/Library/Android/sdk}}"
ADB="${SDK}/platform-tools/adb"
EMULATOR="${SDK}/emulator/emulator"
PKG="git.s00d.widgets.e2e"
FACE_PKG="${PKG}.face"
TAG="TauriWear"
DEADLINE="${WEAR_E2E_DEADLINE:-90}"
HTTP_PORT="${WEAR_E2E_HTTP_PORT:-8799}"
PHONE_AVD="${WEAR_E2E_PHONE_AVD:-tw-e2e-phone}"
WATCH_AVDS=(${WEAR_E2E_WATCH_AVDS:-tw-e2e-watch1 tw-e2e-watch2})
PHONE="emulator-5570"
WATCHES=(emulator-5572 emulator-5574)

mkdir -p "$LOG_DIR" "$SHOT_DIR"
: >"$LOG"
say() { echo "${NAME}: $*" | tee -a "$LOG" >&2; }
fail() {
  say "FAIL: $*"
  exit 1
}
for tool in "$ADB" "$EMULATOR" node python3; do
  command -v "$tool" >/dev/null 2>&1 || fail "$tool not found"
done
now_ms() { python3 -c 'import time; print(int(time.time()*1000))'; }

PIDS=()
cleanup() {
  local rc=$?
  for p in "${PIDS[@]:-}"; do [[ -n "$p" ]] && kill "$p" 2>/dev/null || true; done
  if [[ -z "${WEAR_E2E_KEEP:-}" ]]; then
    for s in "$PHONE" "${WATCHES[@]}"; do "$ADB" -s "$s" emu kill >/dev/null 2>&1 || true; done
    # `emu kill` returns at once and the emulator takes up to 20 s to go, still listed by adb:
    # wait until every emulator process is gone, so a next run never takes a dying one.
    local t0 avd
    t0=$(date +%s)
    declare -F emu_pid >/dev/null || exit "$rc" # failed before the emulator helpers
    for avd in "$PHONE_AVD" "${WATCH_AVDS[@]}"; do
      while [[ -n "$(emu_pid "$avd")" ]] && (($(date +%s) - t0 < 60)); do sleep 1; done # bounded poll
      [[ -z "$(emu_pid "$avd")" ]] || echo "${NAME}: ${avd} still running 60 s after emu kill (pid $(emu_pid "$avd"))" >&2
    done
  else # kept for the next run: a failed S5 / S6 leaves no watch offline
    for s in "${WATCHES[@]}"; do online "$s" >/dev/null 2>&1 || true; done
  fi
  exit "$rc"
}
trap cleanup EXIT

# ── emulators ───────────────────────────────────────────────────────────────────────────────
# The script starts and stops its own AVDs; it never relies on emulators started elsewhere
# (an adb entry alone may be a stale one of an emulator that is shutting down).
emu_pid() { # avd → pid of the emulator process running it, or nothing
  ps -Ao pid=,command= | awk -v a="-avd $1 " 'index($0 " ", a) && /emulator|qemu-system/ { print $1; exit }'
}
avd_of() { # serial → avd
  [[ "$1" == "$PHONE" ]] && { echo "$PHONE_AVD"; return; }
  local i
  for i in "${!WATCHES[@]}"; do [[ "${WATCHES[$i]}" == "$1" ]] && { echo "${WATCH_AVDS[$i]}"; return; }; done
}
emu_fail() { # serial message → fail with the emulator log tail
  local f="${LOG_DIR}/${NAME}-emu-$(avd_of "$1").log"
  say "emulator log tail (${f}):"
  tail -n 25 "$f" 2>/dev/null | sed "s/^/  /" | tee -a "$LOG" >&2 || true
  fail "$2"
}
alive() { # serial → its emulator process runs and adb sees it as a device
  [[ -n "$(emu_pid "$(avd_of "$1")")" ]] && [[ "$("$ADB" -s "$1" get-state 2>/dev/null)" == "device" ]]
}
wait_device() { # serial [deadline s]: bounded, fails at once if the emulator process is gone
  local s="$1" t0
  t0=$(date +%s)
  until [[ "$("$ADB" -s "$s" get-state 2>/dev/null)" == "device" ]]; do
    [[ -n "$(emu_pid "$(avd_of "$s")")" ]] || emu_fail "$s" "${s}: the emulator of $(avd_of "$s") is not running"
    (($(date +%s) - t0 < ${2:-120})) || emu_fail "$s" "${s}: no adb device in ${2:-120} s"
    sleep 1 # poll interval; bounded above
  done
}
boot() { # avd serial
  local avd="$1" serial="$2" port="${2#emulator-}"
  [[ -d "${HOME}/.android/avd/${avd}.avd" ]] || fail "no AVD ${avd} (create it: see TESTING.md, Wear OS e2e)"
  if [[ -n "$(emu_pid "$avd")" ]]; then
    alive "$serial" && say "${avd} already running as ${serial} (pid $(emu_pid "$avd"))" ||
      say "${avd} process up (pid $(emu_pid "$avd")), not yet a device: waiting"
    return
  fi
  "$EMULATOR" -avd "$avd" -port "$port" -no-window -no-audio -no-boot-anim -no-snapshot \
    >"${LOG_DIR}/${NAME}-emu-${avd}.log" 2>&1 &
  say "booting ${avd} as ${serial} (pid $!)"
}
wait_boot() { # serial
  local s="$1" t0 boot=""
  t0=$(date +%s)
  wait_device "$s" 300
  while [[ "$boot" != "1" ]]; do
    (($(date +%s) - t0 < 300)) || emu_fail "$s" "${s} did not finish booting in 300 s"
    alive "$s" || wait_device "$s" 60
    boot=$("$ADB" -s "$s" shell getprop sys.boot_completed 2>/dev/null | tr -d '\r' || true)
    [[ "$boot" == "1" ]] || sleep 2 # poll interval; bounded by the loop
  done
  say "ok: ${s} booted"
}

# ── logs: one logcat file per device, waits read from it ─────────────────────────────────────
logfile() { echo "${LOG_DIR}/${NAME}-$1.log"; }
start_logcat() { # serial label
  "$ADB" -s "$1" logcat -c || true
  "$ADB" -s "$1" logcat -v epoch -s "${TAG}:*" TauriWearE2e:* >"$(logfile "$2")" 2>&1 &
  PIDS+=($!)
}
# mark label → line count now; later waits only look past it
mark() { wc -l <"$(logfile "$1")" | tr -d ' '; }
# wait_line label from regex [deadline] → prints the matching line
wait_line() {
  local f t0 line
  f=$(logfile "$1")
  t0=$(date +%s)
  while :; do
    line=$(tail -n "+$(($2 + 1))" "$f" | grep -m1 -E "$3" || true)
    [[ -n "$line" ]] && {
      echo "$line"
      return
    }
    (($(date +%s) - t0 < ${4:-$DEADLINE})) || fail "$1: no line /$3/ in ${4:-$DEADLINE} s (log $(logfile "$1"))"
    sleep 0.2 # poll interval; the deadline above bounds the wait
  done
}
count_lines() { tail -n "+$(($2 + 1))" "$(logfile "$1")" | grep -cE "$3" || true; }

# ── pairing (route B) ───────────────────────────────────────────────────────────────────────
GMS="com.google.android.gms"
GMS_DB="/data/data/${GMS}/databases"
pair_phone() {
  # Right after boot adbd may close the root request ("unable to connect for root: closed"):
  # ask again until it runs as root, bounded.
  local t0
  t0=$(date +%s)
  until [[ "$("$ADB" -s "$PHONE" shell id -u 2>/dev/null | tr -d '\r')" == "0" ]]; do
    (($(date +%s) - t0 < 60)) ||
      emu_fail "$PHONE" "pair: adb root refused on ${PHONE_AVD} for 60 s (route B needs a google_apis userdebug image, not Play)"
    "$ADB" -s "$PHONE" root >/dev/null 2>&1 || true
    wait_device "$PHONE" 60
    sleep 1 # poll interval; bounded above
  done
  "$ADB" -s "$PHONE" shell am broadcast -a com.google.android.gms.phenotype.FLAG_OVERRIDE \
    --es package com.google.android.gms.wearable --es user "'*'" \
    --esa flags may_run_without_wearable_app --esa values true --esa types boolean "$GMS" >>"$LOG" 2>&1
  local work="${LOG_DIR}/${NAME}-db"
  mkdir -p "$work"
  "$ADB" -s "$PHONE" pull "${GMS_DB}/connectionconfig.db" "${work}/connectionconfig.db" >>"$LOG" 2>&1 ||
    fail "pair: no ${GMS_DB}/connectionconfig.db (GMS Wearable never started?)"
  local rows
  rows=$(python3 - "${work}/connectionconfig.db" <<'PY'
import sqlite3, sys
db = sqlite3.connect(sys.argv[1])
have = db.execute("select count(*) from connectionConfigurations where name='emulator'").fetchone()[0]
if not have:
    db.execute("insert into connectionConfigurations(name,pairedBtAddress,connectionType,role,connectionEnabled) values('emulator','',2,2,1)")
    db.commit()
print(have)
PY
  )
  if [[ "$rows" == "0" ]]; then
    "$ADB" -s "$PHONE" shell am force-stop "$GMS"
    local owner
    owner=$("$ADB" -s "$PHONE" shell stat -c '%U:%G' "${GMS_DB}/connectionconfig.db" | tr -d '\r')
    "$ADB" -s "$PHONE" push "${work}/connectionconfig.db" "/data/local/tmp/cc.db" >>"$LOG" 2>&1
    "$ADB" -s "$PHONE" shell "cat /data/local/tmp/cc.db > ${GMS_DB}/connectionconfig.db && rm -f ${GMS_DB}/connectionconfig.db-wal ${GMS_DB}/connectionconfig.db-shm /data/local/tmp/cc.db && chown ${owner} ${GMS_DB}/connectionconfig.db && restorecon ${GMS_DB}/connectionconfig.db"
    say "pair: connection config row written"
  fi
  "$ADB" -s "$PHONE" shell am force-stop "$GMS"
  "$ADB" -s "$PHONE" forward tcp:5601 tcp:5601 >/dev/null
}
connected() { # serial → the WearableService dump says connected
  "$ADB" -s "$1" shell dumpsys activity service WearableService 2>/dev/null | grep -q "IsConnected=true"
}
wait_connected() {
  local t0
  t0=$(date +%s)
  for s in "$PHONE" "${WATCHES[@]}"; do
    until connected "$s"; do
      alive "$s" || emu_fail "$s" "pair: ${s} is gone (emulator process or adb device)"
      (($(date +%s) - t0 < 240)) || {
        "$ADB" -s "$s" shell dumpsys activity service WearableService >"${LOG_DIR}/${NAME}-wearable-${s}.log" 2>&1 || true
        fail "pair: ${s} not connected in 240 s (dump: ${LOG_DIR}/${NAME}-wearable-${s}.log)"
      }
      "$ADB" -s "$s" shell 'sleep 2'
    done
    say "ok: ${s} WearableService connected"
  done
}

# ── hosts ───────────────────────────────────────────────────────────────────────────────────
APK_PHONE="${ROOT}/tests/wear-e2e/phone/build/outputs/apk/debug/e2e-phone-debug.apk"
APK_WATCH="${ROOT}/tests/wear-e2e/watch/build/outputs/apk/debug/e2e-watch-debug.apk"
APK_FACE="${ROOT}/tests/wear-e2e/face/build/outputs/apk/debug/e2e-face-debug.apk"
build_hosts() {
  say "building the hosts (log ${LOG_DIR}/${NAME}-gradle.log)"
  {
    bash "${ROOT}/scripts/sh/android-gradle.sh" -PwearE2e :e2e-phone:assembleDebug &&
      bash "${ROOT}/scripts/sh/android-gradle.sh" -p wear -PwearE2e :e2e-watch:assembleDebug :e2e-face:assembleDebug
  } >"${LOG_DIR}/${NAME}-gradle.log" 2>&1 || fail "host build failed (${LOG_DIR}/${NAME}-gradle.log)"
  for a in "$APK_PHONE" "$APK_WATCH" "$APK_FACE"; do [[ -f "$a" ]] || fail "no ${a}"; done
}
install_hosts() {
  "$ADB" -s "$PHONE" install -r -g "$APK_PHONE" >>"$LOG" 2>&1 || fail "install on the phone"
  for w in "${WATCHES[@]}"; do
    "$ADB" -s "$w" install -r -g "$APK_WATCH" >>"$LOG" 2>&1 || fail "install on ${w}"
    "$ADB" -s "$w" install -r "$APK_FACE" >>"$LOG" 2>&1 || fail "install the face on ${w}"
  done
  say "ok: hosts installed"
}

# ── driving the hosts ───────────────────────────────────────────────────────────────────────
b64() { printf '%s' "$1" | base64 | tr -d '\n'; }
# phone op [extras…] → waits for "e2e done op=<op>", fails on "failed:"
phone() {
  local op="$1" m line
  shift
  m=$(mark phone)
  "$ADB" -s "$PHONE" shell am broadcast -n "${PKG}/.E2eWriter" --es op "$op" "$@" >>"$LOG" 2>&1
  line=$(wait_line phone "$m" "e2e done op=${op} ")
  [[ "$line" != *"failed:"* ]] || fail "phone ${op}: ${line}"
  echo "$line"
}
# hook serial label op [extras…]
hook() {
  local s="$1" label="$2" op="$3" m line
  shift 3
  m=$(mark "$label")
  "$ADB" -s "$s" shell am broadcast -n "${PKG}/.E2eHooks" --es op "$op" "$@" >>"$LOG" 2>&1
  line=$(wait_line "$label" "$m" "e2e done op=${op} ")
  [[ "$line" != *"failed:"* ]] || fail "${label} ${op}: ${line}"
  echo "$line"
}
write() { # group json
  phone write --es group "$1" --es json "$(b64 "$2")" >/dev/null
}
# store serial group → the prefs XML of that group (run-as: debug build)
store() { "$ADB" -s "$1" shell run-as "$PKG" cat "shared_prefs/$2.xml" 2>/dev/null | tr -d '\r'; }
# value serial group key [default] → the key's plain text (values are envelopes, ADR 0015)
value() {
  store "$1" "$2" | PYTHONPATH="${ROOT}/scripts/py" python3 -c '
import sys, re, html, widget_store
m = re.search(r"<string name=\"" + re.escape(sys.argv[1]) + r"\">(.*?)</string>", sys.stdin.read(), re.S)
print(widget_store.text(html.unescape(m.group(1))) if m else sys.argv[2])' "$3" "${4:-}"
}
# pending serial group → the pending_actions value, plain
pending() { value "$1" "$2" pending_actions '[]'; }
epoch_ms() { awk '{ printf "%d", $1 * 1000 }' <<<"$1"; }
# clock_off serial → device clock minus host clock, ms (logcat stamps are device time)
clock_off() {
  local a d b
  a=$(now_ms)
  d=$("$ADB" -s "$1" shell date +%s%N | tr -d '\r')
  b=$(now_ms)
  echo $((d / 1000000 - (a + b) / 2))
}
shot() { "$ADB" -s "$1" exec-out screencap -p >"${SHOT_DIR}/$2.png"; }

# try_line label from regex deadline → status only, no failure. grep reads all of its input:
# `grep -q` exits at the first match, `tail` then dies of SIGPIPE, and under pipefail the
# pipeline fails, so a match in a long log read as "no match".
try_line() {
  local t0
  t0=$(date +%s)
  until tail -n "+$(($2 + 1))" "$(logfile "$1")" | grep -E "$3" >/dev/null; do
    (($(date +%s) - t0 < $4)) || return 1
    sleep 0.2 # poll interval; bounded above
  done
}
# wait_count label from regex n → at least n matching lines
wait_count() {
  local t0
  t0=$(date +%s)
  until (($(count_lines "$1" "$2" "$3") >= $4)); do
    (($(date +%s) - t0 < DEADLINE)) || fail "$1: fewer than $4 lines /$3/ in ${DEADLINE} s"
    sleep 0.2 # poll interval; bounded above
  done
}
# ── UI (uiautomator: tiles and the face are drawn by sysui, the app by us) ──────────────────────
# ui serial → "text|desc|x|y" per node with text or a description (centre of its bounds)
ui() {
  "$ADB" -s "$1" shell uiautomator dump /data/local/tmp/ui.xml >/dev/null 2>&1 || true
  "$ADB" -s "$1" shell cat /data/local/tmp/ui.xml 2>/dev/null | python3 -c '
import sys, re
for m in re.finditer(r"<node ([^>]*)", sys.stdin.read()):
    a = dict(re.findall(r"(\S+)=\"([^\"]*)\"", m.group(1)))
    t, d = a.get("text", "").replace("|", "/"), a.get("content-desc", "").replace("|", "/")
    if not (t or d):
        continue
    x0, y0, x1, y1 = map(int, re.findall(r"\d+", a.get("bounds", "[0,0][0,0]")))
    print(f"{t}|{d}|{(x0 + x1) // 2}|{(y0 + y1) // 2}")'
}
# wait_ui serial regex [deadline] → the first node line matching (polls the hierarchy)
# ui_within serial regex seconds → whether a node matches within the seconds (no failure)
ui_within() {
  local t0
  t0=$(date +%s)
  until ui "$1" | grep -qE "$2"; do
    (($(date +%s) - t0 < $3)) || return 1
    sleep 0.5 # poll interval; bounded above
  done
}
wait_ui() {
  local t0 line
  t0=$(date +%s)
  while :; do
    line=$(ui "$1" | grep -m1 -E "$2" || true)
    [[ -n "$line" ]] && {
      echo "$line"
      return
    }
    (($(date +%s) - t0 < ${3:-30})) || {
      ui "$1" >"${SHOT_DIR}/ui-$1.txt"
      shot "$1" "ui-fail-$1"
      fail "$1: no UI node /$2/ in ${3:-30} s (hierarchy ${SHOT_DIR}/ui-$1.txt)"
    }
    sleep 0.5 # poll interval; the deadline above bounds the wait
  done
}
# scroll_to serial regex → scrolls a list down until a node matches (at most 12 swipes)
scroll_to() {
  local i
  for i in $(seq 1 12); do
    ui "$1" | grep -qE "$2" && return
    "$ADB" -s "$1" shell input swipe 227 360 227 140 300
  done
  wait_ui "$1" "$2" 1 >/dev/null
}
# tap_ui serial regex → taps the centre of the first matching node
# A tap injected while sysui still moves a tile or an activity in or out is dropped (seen in
# S1 and S8): every tap waits for the hierarchy to hold still first.
# settled serial → two hierarchy dumps in a row are the same (at most 20 s)
settled() {
  local t0 a b
  t0=$(date +%s)
  a=$(ui "$1")
  while :; do
    b=$(ui "$1")
    [[ "$a" == "$b" ]] && return
    (($(date +%s) - t0 < 20)) || fail "$1: the screen did not settle in 20 s"
    a="$b"
  done
}
tap_ui() {
  local line x y
  wait_ui "$1" "$2" >/dev/null
  settled "$1"
  line=$(wait_ui "$1" "$2")
  IFS='|' read -r _ _ x y <<<"$line"
  "$ADB" -s "$1" shell input tap "$x" "$y"
}
TILE="${PKG}/git.s00d.widgets.wear.TauriTileService"
TILE2="${PKG}/git.s00d.widgets.wear.TauriTileService2"
add_tile() { # serial [component] → the new tile's index
  "$ADB" -s "$1" shell am broadcast -a com.google.android.wearable.app.DEBUG_SURFACE --es operation add-tile \
    --ecn component "${2:-$TILE}" | sed -n 's/.*Index=\[\([0-9]*\)\].*/\1/p'
}
show_tile() { "$ADB" -s "$1" shell am broadcast -a com.google.android.wearable.app.DEBUG_SYSUI --es operation show-tile --ei index "$2" >/dev/null; }
remove_tiles() {
  for c in "$TILE" "$TILE2"; do
    "$ADB" -s "$1" shell am broadcast -a com.google.android.wearable.app.DEBUG_SURFACE --es operation remove-tile --ecn component "$c" >/dev/null 2>&1 || true
  done
}

# ── fixtures ────────────────────────────────────────────────────────────────────────────────
GA="group.e2e.a"
GB="group.e2e.b"
LAMP='{"version":1,"small":{"type":"vstack","children":[{"type":"text","content":"lamp {{state.on}}"},{"type":"toggle","label":"Lamp","isOn":"{{state.on}}","set":{"on":"$toggle"}}]},"state":{"on":false},"complication":{"text":"{{state.on}}","icon":{"systemName":"bolt"},"tap":{"set":{"on":"$toggle"}}}}'
TEMP='{"version":1,"small":{"type":"text","content":"temp {{data.t}}"},"complication":{"text":"{{data.t}}°","icon":{"systemName":"bolt"}}}'
kv() { # key value [key value…] → the JSON object of a phone write
  python3 -c 'import json, sys; a = sys.argv[1:]; print(json.dumps({a[i]: (None if a[i + 1] == "null" else a[i + 1]) for i in range(0, len(a), 2)}))' "$@"
}
LAMP_ON() { value "$1" "$GA" state:lamp | grep -c '"on":true' || true; }
WATCH_LABELS=(watch1 watch2)
W1="${WATCHES[0]}"
W2="${WATCHES[1]}"
# the watch1 tile showing the lamp (added in S1), and the phone's pending taps of the lamp
LAMP_TILE=""
TAP_LAMP() {
  show_tile "$W1" "$LAMP_TILE"
  tap_ui "$W1" '^(○|●) Lamp\|'
}
pending_count() { pending "$PHONE" "$GA" | python3 -c 'import json,sys; print(sum(1 for e in json.load(sys.stdin) if e.get("action") == "$tap" or "set" in e))'; }
# delay_ms label-from label-to regex-from regex-to (after marks mf mt)
# since_ms line-from serial-from line-to serial-to → ms between two logcat lines, host clock
since_ms() { echo $(($(epoch_ms "$3") - $(off "$4") - $(epoch_ms "$1") + $(off "$2"))); }
off() { cat "${LOG_DIR}/${NAME}-clock-$1"; }

# ── scenarios ───────────────────────────────────────────────────────────────────────────────
S1() {
  say "S1 mirror"
  local mp m1 m2 done l1 l2
  mp=$(mark phone) m1=$(mark watch1) m2=$(mark watch2)
  write "$GA" "$(kv config:lamp "$LAMP" data:lamp "{\"n\":$(now_ms)}")"
  done=$(wait_line phone "$mp" "e2e done op=write group=${GA}")
  l1=$(wait_line watch1 "$m1" "context applied group=${GA} mirrored=true")
  l2=$(wait_line watch2 "$m2" "context applied group=${GA} mirrored=true")
  say "ok: both watches mirrored ${GA}: $(since_ms "$done" "$PHONE" "$l1" "$W1") ms / $(since_ms "$done" "$PHONE" "$l2" "$W2") ms after the phone write (device clocks offset over adb, ±50 ms)"
  for w in "${WATCHES[@]}"; do store "$w" "$GA" | grep -q 'name="config:lamp"' || fail "S1: ${w} store has no config:lamp"; done
  # a tile on each watch: the picker, then the lamp
  for w in "${WATCHES[@]}"; do
    remove_tiles "$w"
    local idx
    idx=$(add_tile "$w")
    [[ -n "$idx" ]] || fail "S1: add-tile on ${w} gave no index"
    [[ "$w" != "$W1" ]] || LAMP_TILE="$idx"
    show_tile "$w" "$idx"
    tap_ui "$w" '^lamp\|'
    wait_ui "$w" '^lamp (true|false)\|' >/dev/null
  done
  shot "$W1" s1-tile
  say "ok: the tile picker listed the lamp and the tile draws it (${SHOT_DIR}/s1-tile.png)"
}

S7() {
  say "S7 tap with the phone app up: item and request, applied once"
  local mp m1 line before
  before=$(pending_count)
  mp=$(mark phone) m1=$(mark watch1)
  TAP_LAMP
  wait_line watch1 "$m1" "outbox sent pending=true via=request" >/dev/null
  line=$(wait_line phone "$mp" "outbox received group=${GA} .* applied=true via=(request|item)")
  try_line phone "$mp" "outbox received group=${GA} .* applied=false via=(request|item)" 30 ||
    fail "S7: the second channel's copy of the outbox never reached the phone"
  (($(count_lines phone "$mp" "applied=true") == 1)) || fail "S7: the outbox applied more than once"
  say "ok: the tile tap was applied once, first by ${line##*via=}; the other channel's copy applied nothing"
  [[ $(pending_count) -eq $((before + 1)) ]] || fail "S7: pending_actions grew by $(($(pending_count) - before)), not 1"
  say "ok: one \$tap in the phone's pending_actions"
}

S4() {
  say "S4 duplicate outbox: the same item put again by a new watch process"
  local mp before
  before=$(pending_count)
  "$ADB" -s "$W1" shell am kill "$PKG"
  mp=$(mark phone)
  hook "$W1" watch1 flush >/dev/null
  if try_line phone "$mp" "outbox received group=${GA} .* via=item" 15; then
    say "identical put: GMS delivered the event again"
  else
    say "identical put: GMS delivered no event (an unchanged item is not an event)"
  fi
  (($(count_lines phone "$mp" "applied=true") == 0)) || fail "S4: the same outbox applied again"
  [[ $(pending_count) -eq $before ]] || fail "S4: pending_actions changed"
  say "ok: the same outbox again applied nothing"
}

S9() {
  say "S9 two watches"
  local on m2 mp id1 id2
  # the new value flips the PHONE's state: watch2 may still draw its own earlier tap (this host
  # never applies taps), so a value taken from it can equal the phone's and change nothing
  on=$([[ $(LAMP_ON "$PHONE") == 0 ]] && echo true || echo false)
  m2=$(mark watch2) mp=$(mark phone)
  TAP_LAMP
  id1=$(wait_line phone "$mp" "outbox received group=${GA} .* applied=true" | sed 's/.* id=\([^ ]*\) .*/\1/')
  # the phone app takes the tap: the state it writes, the queue it drains (the Rust bridge's
  # part, which this host has no Tauri for)
  write "$GA" "$(kv state:lamp "{\"on\":${on}}" pending_actions '[]')"
  wait_line watch2 "$m2" "context applied group=${GA} mirrored=true" >/dev/null
  [[ $(LAMP_ON "$W2") == $([[ "$on" == true ]] && echo 1 || echo 0) ]] || fail "S9: watch2 does not draw the phone's lamp (on=${on})"
  say "ok: the watch1 tap, taken by the phone app, reached watch2"
  mp=$(mark phone)
  hook "$W2" watch2 tap --es placement "'${GA}|lamp'" --es json "$(b64 '{"set":{"on":"$toggle"}}')" >/dev/null
  id2=$(wait_line phone "$mp" "outbox received group=${GA} .* applied=true" | sed 's/.* id=\([^ ]*\) .*/\1/')
  [[ "$id1" != "$id2" ]] || fail "S9: both watches sent outbox ${id1}"
  say "ok: each watch has its own outbox (${id1}, ${id2})"
}

S3() {
  say "S3 phone app killed, tile tap"
  local mp line before
  before=$(pending_count)
  "$ADB" -s "$PHONE" shell am force-stop "$PKG"
  mp=$(mark phone)
  TAP_LAMP
  line=$(wait_line phone "$mp" "outbox received group=${GA} .* applied=true" 60)
  say "ok: the tap reached the stopped phone app: ${line##*TauriWear: }"
  [[ $(pending_count) -eq $((before + 1)) ]] || fail "S3: pending_actions grew by $(($(pending_count) - before)), not 1"
}

S2() {
  say "S2 watch app process not running"
  local m1
  "$ADB" -s "$W1" shell am kill "$PKG"
  m1=$(mark watch1)
  write "$GA" "$(kv data:lamp "{\"n\":$(now_ms)}")"
  wait_line watch1 "$m1" "context applied group=${GA} mirrored=true" >/dev/null
  say "ok: killed: the listener woke the watch app and it applied the write"
  "$ADB" -s "$W1" shell am force-stop "$PKG"
  m1=$(mark watch1)
  write "$GA" "$(kv data:lamp "{\"n\":$(now_ms)}")"
  if try_line watch1 "$m1" "context applied group=${GA} mirrored=true" 15; then
    say "force-stopped: the listener still woke it"
  else
    say "force-stopped: no wake (Android's stopped state), as expected"
    m1=$(mark watch1)
    hook "$W1" watch1 start >/dev/null
    wait_line watch1 "$m1" "context applied group=${GA} mirrored=true" >/dev/null
    say "ok: start() caught up"
  fi
}

S5() {
  say "S5 offline: two taps, link back"
  local mp before
  before=$(pending_count)
  offline "$W1"
  for _ in 1 2; do hook "$W1" watch1 tap --es placement "'${GA}|lamp'" --es json "$(b64 '{"set":{"on":"$toggle"}}')" >/dev/null; done
  mp=$(mark phone)
  online "$W1"
  wait_line phone "$mp" "outbox received group=${GA} .* count=2 applied=true" 180 >/dev/null
  [[ $(pending_count) -eq $((before + 2)) ]] || fail "S5: pending_actions grew by $(($(pending_count) - before)), not 2"
  say "ok: both offline taps applied once after the link came back"
}
# offline / online serial: airplane mode on a watch drops its Data Layer link at once (removing
# the phone's adb forward does not: the open connection stays) and brings it back in seconds
offline() {
  local t0
  "$ADB" -s "$1" shell cmd connectivity airplane-mode enable
  t0=$(date +%s)
  while connected "$1"; do
    (($(date +%s) - t0 < 60)) || fail "$1 still connected 60 s after airplane mode"
    sleep 1 # poll interval; bounded above
  done
}
online() { "$ADB" -s "$1" shell cmd connectivity airplane-mode disable; }

S6() {
  say "S6 phone store reset with an unacked tap"
  local mp m1
  offline "$W1"
  hook "$W1" watch1 tap --es placement "'${GA}|lamp'" --es json "$(b64 '{"set":{"on":"$toggle"}}')" >/dev/null
  "$ADB" -s "$PHONE" shell pm clear "$PKG" >/dev/null
  write "$GA" "$(kv config:lamp "$LAMP")" # the app writes again after its reset
  mp=$(mark phone) m1=$(mark watch1)
  online "$W1"
  wait_line phone "$mp" "outbox received group=${GA} .* applied=false" 180 >/dev/null
  wait_line watch1 "$m1" "context applied group=${GA} .*epochChanged=true" 120 >/dev/null
  [[ $(pending_count) -eq 0 ]] || fail "S6: the new store applied a tap of the old one"
  local st
  st=$(hook "$W1" watch1 status)
  [[ "$st" == *'"dropped":'[1-9]* ]] || fail "S6: the watch dropped nothing: ${st}"
  say "ok: the new phone store applied nothing from the old epoch; the watch dropped the tap"
}

# pick_slot complication-id row-regex text-regex → the slot's picker picks the row; waits for
# the face to log the slot's new text
pick_slot() {
  local t0
  "$ADB" -s "$W1" logcat -c
  # a task of its own (as the face editor starts it): finishing it shows the face, not the
  # watch app an earlier scenario left in the package's task
  "$ADB" -s "$W1" shell am start --activity-clear-task -a git.s00d.widgets.wear.PICK_PLACEMENT -n "${PKG}/git.s00d.widgets.wear.PlacementPickerActivity" \
    --ei android.support.wearable.complications.EXTRA_CONFIG_COMPLICATION_ID "$1" >>"$LOG"
  scroll_to "$W1" "$2"
  tap_ui "$W1" "$2" # the picker finishes: the face is in front again
  t0=$(date +%s)
  until "$ADB" -s "$W1" logcat -d | grep -E "\[${1}:TEXT\] ${3}" >/dev/null; do
    (($(date +%s) - t0 < 30)) || fail "S8: slot ${1} does not show /${3}/ after the picker"
    sleep 1 # poll interval; bounded above
  done
}

S8() {
  say "S8 complications"
  local face
  "$ADB" -s "$W1" logcat -c
  "$ADB" -s "$W1" shell am broadcast -a com.google.android.wearable.app.DEBUG_SURFACE --es operation set-watchface \
    --es watchFaceId "$FACE_PKG" >>"$LOG"
  "$ADB" -s "$W1" shell input keyevent KEYCODE_HOME
  # a store change asks every slot for new data (the face may have been set by an earlier run)
  write "$GA" "$(kv data:lamp "{\"n\":$(now_ms)}")"
  face="${LOG_DIR}/${NAME}-face.log"
  local t0
  t0=$(date +%s)
  until "$ADB" -s "$W1" logcat -d 2>&1 | grep "DWF:WearComplicationProvider" >"$face" &&
    grep -q "\[1[0-9]:SHORT_TEXT\] ${PKG}" "$face" && grep -q "\[1[0-9]:SMALL_IMAGE\] ${PKG}" "$face"; do
    (($(date +%s) - t0 < 60)) || fail "S8: the face's slots got no data from ${PKG} (${face})"
    sleep 1 # poll interval; bounded above
  done
  shot "$W1" s8-face
  say "ok: both slots get the app's data (SHORT_TEXT, SMALL_IMAGE) (${SHOT_DIR}/s8-face.png)"
  local id
  id=$(grep -o "\[1[0-9]:SHORT_TEXT\] ${PKG}" "$face" | head -n1 | sed 's/\[\([0-9]*\):.*/\1/')
  # an earlier run's picker moved slot 1 to the temp widget (selections persist): the lamp first
  pick_slot "$id" '^lamp\|' '"(true|false)"'
  local mp before
  before=$(pending_count)
  mp=$(mark phone)
  wait_ui "$W1" '^[|]Watch face' >/dev/null # the picker is gone: the face is in front
  settled "$W1"
  "$ADB" -s "$W1" shell input tap 130 225 # slot 1
  wait_line phone "$mp" "outbox received group=${GA} .* applied=true" >/dev/null
  [[ $(pending_count) -eq $((before + 1)) ]] || fail "S8: the slot tap queued $(($(pending_count) - before)) taps"
  say "ok: a slot tap reached the phone once"
  # picker for the SHORT_TEXT slot: the temp widget of the second group
  pick_slot "$id" '^temp\|' '"21°"'
  shot "$W1" s8-face-picked
  say "ok: the picker moved slot ${id} to ${GB}|temp (${SHOT_DIR}/s8-face-picked.png)"
}

S10() {
  say "S10 groups, instances, two tiles"
  local m1
  m1=$(mark watch1)
  write "$GB" "$(kv config:temp "$TEMP" data:temp "{\"t\":21,\"n\":$(now_ms)}")"
  write "$GA" "$(kv instances:lamp '[{"id":"den","title":"Den"}]')"
  wait_line watch1 "$m1" "context applied group=${GB} mirrored=true" >/dev/null
  "$ADB" -s "$W1" shell am start -n "${PKG}/git.s00d.widgets.wear.TauriWatchActivity" >>"$LOG"
  wait_ui "$W1" '^lamp (true|false)\|' >/dev/null
  scroll_to "$W1" '^Den\|'
  scroll_to "$W1" '^temp 21\|'
  shot "$W1" s10-app
  "$ADB" -s "$W1" shell input keyevent KEYCODE_HOME
  say "ok: the watch app lists both groups and the lamp's instance (${SHOT_DIR}/s10-app.png)"
  # The carousel offers a tile service once (the real editor lists an added tile no more, and
  # the debug add-tile replaces it), so a second tile is the second service, TauriTileService2
  # (init-android --wear --tiles 2). It picks the other group; the first still draws the lamp.
  local idx i
  m1=$(mark watch1)
  idx=$(add_tile "$W1" "$TILE2")
  show_tile "$W1" "$idx"
  # the tile picker shows the rows that fit and "More…" (the picker activity, scrolling)
  wait_ui "$W1" '^lamp\|' >/dev/null
  if ! ui "$W1" | grep -qE '^temp\|'; then
    tap_ui "$W1" '^More…\|'
    scroll_to "$W1" '^temp\|'
  fi
  tap_ui "$W1" '^temp\|'
  show_tile "$W1" "$idx"
  wait_ui "$W1" '^temp 21\|' >/dev/null
  wait_line watch1 "$m1" "tile [0-9]+ selected ${GB}[|]temp" >/dev/null
  shot "$W1" s10-tile2
  ! grep -qE "tile [0-9]+ removed" <(tail -n "+$((m1 + 1))" "$(logfile watch1)") || fail "S10: adding the second service removed a tile"
  # the carousel order moved: the lamp tile is the other index that draws a tile
  LAMP_TILE=""
  for i in 0 1 2 3; do
    [[ "$i" != "$idx" ]] || continue
    show_tile "$W1" "$i"
    if ui_within "$W1" '^lamp (true|false)\|' 5; then
      LAMP_TILE="$i"
      break
    fi
  done
  [[ -n "$LAMP_TILE" ]] || fail "S10: no tile draws the lamp next to the temp tile"
  shot "$W1" s10-tile1
  say "ok: a second tile (TauriTileService2) picked ${GB}|temp while the first still draws the lamp"
}

S11() {
  say "S11 images and activities"
  local mp m1 sha1 sha2 c1 c2 c3 url
  # colours new to this run: every image is new bytes, so each must travel
  c1=$(printf '%06x' $((RANDOM * 512 + RANDOM % 512))) c2=$(printf '%06x' $((RANDOM * 512 + RANDOM % 512)))
  c3=$(printf '%06x' $((RANDOM * 512 + RANDOM % 512)))
  url="http://localhost:${HTTP_PORT}/img/${c2}.png"
  mp=$(mark phone) m1=$(mark watch1)
  phone image --es group "$GA" --es key logo --es color "$c1" >/dev/null
  write "$GA" "$(kv config:pic '{"version":1,"small":{"type":"vstack","children":[{"type":"image","asset":"logo","width":40,"height":40},{"type":"image","url":"'"$url"'","width":40,"height":40}]}}')"
  phone urlimage --es group "$GA" --es url "$url" --es color "$c2" >/dev/null
  sha1=$(wait_line watch1 "$m1" "blob stored sha=" | sed 's/.*sha=\([^ ]*\).*/\1/')
  wait_count watch1 "$m1" "blob stored sha=" 2
  say "ok: the store image and the url image reached the watch as blobs"
  mp=$(mark phone) m1=$(mark watch1)
  phone image --es group "$GA" --es key logo --es color "$c3" >/dev/null
  sha2=$(wait_line watch1 "$m1" "blob stored sha=" | sed 's/.*sha=\([^ ]*\).*/\1/')
  [[ "$sha2" != "$sha1" ]] || fail "S11: the changed image kept its sha"
  wait_line phone "$mp" "blob deleted sha=" >/dev/null
  say "ok: a changed image travels again under a new sha, the old one is deleted"
  m1=$(mark watch1)
  phone activity --es id e2e --es group "$GA" --es json "$(b64 '{"title":"Delivery","body":"2 stops","actions":[{"id":"skip","label":"Skip"}]}')" >/dev/null
  local t0
  t0=$(date +%s)
  until "$ADB" -s "$W1" shell dumpsys notification --noredact | grep "pkg=${PKG}.*ongoing\|Delivery" >/dev/null; do
    (($(date +%s) - t0 < 60)) || fail "S11: no activity notification on watch1"
    sleep 1 # poll interval; bounded above
  done
  say "ok: the phone activity shows as an ongoing notification on the watch"
  mp=$(mark phone)
  hook "$W1" watch1 activitytap --es group "$GA" --es id e2e --es action skip >/dev/null
  wait_line phone "$mp" "outbox received group=${GA} .* applied=true" >/dev/null
  pending "$PHONE" "$GA" | grep -q '"activity.e2e"' || fail "S11: no activity.e2e action in the phone queue"
  say "ok: the activity action reached the phone queue as activity.e2e"
  phone endactivity --es id e2e >/dev/null
}

S12() {
  say "S12 source and secrets"
  local m1 http key
  http="${LOG_DIR}/${NAME}-http.log"
  # a value new to this run: the watch stores a changed secret, so the source naming it refetches
  key="e2e-secret-${RANDOM}${RANDOM}"
  # marked first: with config:src left by an earlier run, the opt-in alone already pulls
  m1=$(mark watch1)
  phone hosts --es json "$(b64 '["localhost"]')" >/dev/null
  phone secret --es group "$GA" --es name key --es value "$key" >/dev/null
  phone watchsecrets --ez on true >/dev/null
  write "$GA" "$(kv config:src '{"version":1,"source":{"url":"http://localhost:'"$HTTP_PORT"'/json/s12","headers":{"X-Key":"{{secret.key}}"}},"small":{"type":"text","content":"src {{data.n}}"},"complication":{"text":"{{data.n}}"}}' \
    config:other '{"version":1,"source":{"url":"http://127.0.0.1:'"$HTTP_PORT"'/json/other","headers":{"X-Key":"{{secret.key}}"}},"small":{"type":"text","content":"other {{data.n}}"}}')"
  wait_line watch1 "$m1" "secrets stored group=${GA} rev=.* names=1" >/dev/null
  say "ok: the watch pulled the secrets revision"
  "$ADB" -s "$W1" shell am start -n "${PKG}/git.s00d.widgets.wear.TauriWatchActivity" >>"$LOG"
  local t0
  t0=$(date +%s)
  until grep -q 'GET /json/s12 .*"x-key":"'"$key"'"' "$http"; do
    (($(date +%s) - t0 < 60)) || fail "S12: the watch did not fetch /json/s12 with the secret header (${http})"
    sleep 1 # poll interval; bounded above
  done
  scroll_to "$W1" '^src [0-9]' # the app list scrolls
  ! grep -q 'GET /json/other' "$http" || fail "S12: a host not in secretHosts got a request with a secret"
  say "ok: the watch fetched the listed host with the header and drew it; the unlisted host got nothing"
  "$ADB" -s "$W1" shell input keyevent KEYCODE_HOME

  # Standalone: with the phone link cut (forward gone, watch1's open connection dropped by an
  # airplane on / off, its network back), the watch still fetches on its own. A source-due stamp
  # a minute ahead, mirrored before the cut, keeps the source due; a tile request queues it.
  m1=$(mark watch1)
  write "$GA" "$(kv "source-due:src" "$(($(now_ms) + 60000))")"
  wait_line watch1 "$m1" "context applied group=${GA} mirrored=true" >/dev/null
  "$ADB" -s "$PHONE" forward --remove tcp:5601
  offline "$W1"
  online "$W1"
  local before
  before=$(grep -c 'GET /json/s12 ' "$http" || true)
  show_tile "$W1" "$LAMP_TILE"
  t0=$(date +%s)
  until (($(grep -c 'GET /json/s12 .*"x-key":"'"$key"'"' "$http" || true) > before)); do
    (($(date +%s) - t0 < 60)) || fail "S12: no watch fetch with the phone link cut (${http})"
    sleep 1 # poll interval; bounded above
  done
  ! connected "$W1" || fail "S12: watch1 was connected to the phone during the standalone fetch"
  "$ADB" -s "$PHONE" forward tcp:5601 tcp:5601 >/dev/null
  t0=$(date +%s)
  until connected "$W1"; do
    (($(date +%s) - t0 < 240)) || fail "S12: watch1 did not reconnect in 240 s"
    sleep 1 # poll interval; bounded above
  done
  say "ok: with the phone link cut the watch fetched the source itself"

  # A link: the app is handed a url (as a tapped link) and hands it to RemoteActivityHelper. That
  # needs the phone's `handle_remote_intent` capability, which only the Wear OS companion app
  # provides, and route B has none (it needs a Google sign-in): the watch logs the refusal and
  # shows the url to open by hand. The phone side is not verified here.
  local host="e2e${RANDOM}.example.com"
  "$ADB" -s "$W1" logcat -c
  "$ADB" -s "$W1" shell am start -n "${PKG}/git.s00d.widgets.wear.TauriWatchActivity" --activity-clear-task --es url "https://${host}/x" >>"$LOG"
  t0=$(date +%s)
  until "$ADB" -s "$W1" logcat -d | grep "RemoteIntentSender.*Failed to start remote activity" >/dev/null; do
    (($(date +%s) - t0 < 60)) || fail "S12: the watch handed no link to the phone"
    sleep 1 # poll interval; bounded above
  done
  # The status row with the url is drawn at the top (screenshot below; StoryWatchApp
  # failedLinkShowsTheUrl / linkStatusScrollsIntoView). uiautomator is not asked: after the
  # list's programmatic scroll its dump kept the old rows (seen in S12).
  shot "$W1" s12-link
  "$ADB" -s "$W1" shell input keyevent KEYCODE_BACK
  say "ok: the watch handed the link over; without a companion app it shows the url (${SHOT_DIR}/s12-link.png)"
  m1=$(mark watch1)
  phone watchsecrets --ez on false >/dev/null
  write "$GA" "$(kv data:lamp "{\"n\":$(now_ms)}")"
  wait_line watch1 "$m1" "secrets deleted group=${GA}" >/dev/null
  say "ok: watchSecrets off deleted the watch's secrets"
}

# ── run ─────────────────────────────────────────────────────────────────────────────────────
ALL=(S1 S7 S4 S9 S10 S8 S3 S2 S11 S12 S5 S6)
RUN=("${ALL[@]}")
[[ $# -eq 0 ]] || RUN=("$@")
[[ "${RUN[0]}" == S1 ]] || RUN=(S1 "${RUN[@]}") # S1 writes the lamp and adds the tiles the others use
boot "$PHONE_AVD" "$PHONE"
for i in "${!WATCHES[@]}"; do boot "${WATCH_AVDS[$i]}" "${WATCHES[$i]}"; done
build_hosts
for s in "$PHONE" "${WATCHES[@]}"; do wait_boot "$s"; done
pair_phone
wait_connected
install_hosts
for w in "${WATCHES[@]}"; do "$ADB" -s "$w" reverse "tcp:${HTTP_PORT}" "tcp:${HTTP_PORT}" >/dev/null; done
: >"${LOG_DIR}/${NAME}-http.log"
node "${ROOT}/scripts/sh/wear-http.mjs" "$HTTP_PORT" "${LOG_DIR}/${NAME}-http.log" 2>>"$LOG" &
HTTP_PID=$!
PIDS+=("$HTTP_PID")
t0=$(date +%s)
until grep -q "^listening ${HTTP_PORT}" "${LOG_DIR}/${NAME}-http.log"; do
  kill -0 "$HTTP_PID" 2>/dev/null || fail "the fixture server did not start on ${HTTP_PORT} (in use? set WEAR_E2E_HTTP_PORT; ${LOG})"
  (($(date +%s) - t0 < 10)) || fail "the fixture server did not start in 10 s"
  sleep 0.2 # poll interval; bounded above
done
start_logcat "$PHONE" phone
start_logcat "$W1" watch1
start_logcat "$W2" watch2
for s in "$PHONE" "${WATCHES[@]}"; do clock_off "$s" >"${LOG_DIR}/${NAME}-clock-${s}"; done
say "device clocks vs host: phone $(off "$PHONE") ms, watch1 $(off "$W1") ms, watch2 $(off "$W2") ms"
# each watch app reads what the Data Layer already holds before the scenarios start
hook "$W1" watch1 start >/dev/null
hook "$W2" watch2 start >/dev/null
for s in "${RUN[@]}"; do
  [[ " ${ALL[*]} " == *" ${s} "* ]] || fail "unknown scenario ${s}"
  "$s"
done
say "PASS (${RUN[*]})"
