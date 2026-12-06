#!/usr/bin/env bash
# Apple Watch transport e2e on a paired iPhone + Apple Watch simulator (watch design §2,
# ADR 0013): the plugin's real WatchConnectivity code on both ends, no fakes.
#   - iPhone: tests/ios-ui WatchPhoneHost (ios/Sources/WatchBridge.swift + an App Group writer)
#   - watch:  tests/ios-ui WatchHost (TauriWatchAppDelegate from TauriWidgets)
# Stories, each waited for on the store files / log lines it must produce (with a deadline):
#   1. phone write → the watch store has the mirrored keys and the timelines are reloaded
#   2. the watch app not running → a phone write still reaches it at its next launch
#   3. watch tap (forwardTap) → the outbox reaches the iPhone app, which dies before its write
#   4. the watch offline (shut down): the iPhone app applies the last watch context at launch,
#      the $tap lands in pending_actions once; a relaunch (the same context again) is a no-op
#      and resends the ack
#   5. the watch back: the queued ack empties its outbox
#   6. the last iPhone context delivered again (watch app relaunch) → no write on the watch
#
#   scripts/sh/watch-e2e.sh                     # first active pair (xcrun simctl list pairs)
#   WATCH_PAIR=<pair udid> scripts/sh/watch-e2e.sh
#
# Simulator setup that works on 27.2 (target/research): boot the WATCH first, then the phone;
# wait for "(active, connected)"; build without -sdk; install the phone app and wait for the
# phone's appconduitd (launched on demand: after a fresh boot it may not run for minutes, an app
# install starts it); install the
# watch app directly on the watch (auto-install from the phone fails: the watch reports 0 bytes
# free); launch the watch app first. When the phone's wcd logged "initial set up failed" it
# waits for a trigger: installing a phone app is one, so the phone app is installed again.
# Needs Xcode and xcodegen. Full log: target/logs/watch-e2e.log (+ -phone / -watch / -wcd).
set -euo pipefail

ROOT="$(cd "$(dirname "$0")/../.." && pwd)"
PROJECT_DIR="${ROOT}/tests/ios-ui"
LOG_DIR="${ROOT}/target/logs"
NAME="watch-e2e"
LOG="${LOG_DIR}/${NAME}.log"
DERIVED="${ROOT}/target/ios-ui/DerivedData"
APP="${DERIVED}/Build/Products/Debug-iphonesimulator/WatchPhoneHost.app"
PHONE_APP_ID="git.s00d.widgets.uitest.watchphone"
WATCH_APP_ID="${PHONE_APP_ID}.watchkitapp"
DEADLINE="${WATCH_E2E_DEADLINE:-60}"

mkdir -p "$LOG_DIR"
: >"$LOG"
say() { echo "${NAME}: $*" | tee -a "$LOG"; }
fail() {
  say "FAIL: $*"
  exit 1
}
for tool in xcodegen xcodebuild xcrun python3; do
  command -v "$tool" >/dev/null 2>&1 || fail "$tool not found (xcodegen: brew install xcodegen)"
done

# ── the pair ────────────────────────────────────────────────────────────────────────────────
read -r PAIR WATCH PHONE < <(
  xcrun simctl list pairs -j | WANT="${WATCH_PAIR:-}" python3 -c '
import json, os, sys
want = os.environ["WANT"]
pairs = json.load(sys.stdin)["pairs"]
pick = [(k, p) for k, p in pairs.items() if (k == want if want else "active" in p["state"])]
pick.sort(key=lambda kp: kp[1]["state"] != "(active, connected)")  # prefer one that is up
k, p = pick[0] if pick else ("", {"watch": {"udid": ""}, "phone": {"udid": ""}})
print(k, p["watch"]["udid"], p["phone"]["udid"])
'
)
[[ -n "$PAIR" ]] || fail "no paired watch simulator (xcrun simctl pair <watch> <phone>)"
say "pair ${PAIR}: watch ${WATCH}, phone ${PHONE}, log ${LOG}"

booted() { xcrun simctl list devices booted | grep -q "$1"; }
BOOTED_HERE=()
for dev in "$WATCH" "$PHONE"; do # watch first
  if ! booted "$dev"; then
    xcrun simctl boot "$dev" >>"$LOG" 2>&1
    BOOTED_HERE+=("$dev")
  fi
  xcrun simctl bootstatus "$dev" -b >>"$LOG" 2>&1
done
T0="$(date '+%Y-%m-%d %H:%M:%S')"

dump_logs() {
  local pred='subsystem == "git.s00d.tauri-widgets"'
  xcrun simctl spawn "$PHONE" log show --start "$T0" --style compact --predicate "$pred" >"${LOG_DIR}/${NAME}-phone.log" 2>&1 || true
  xcrun simctl spawn "$WATCH" log show --start "$T0" --style compact --predicate "$pred" >"${LOG_DIR}/${NAME}-watch.log" 2>&1 || true
  xcrun simctl spawn "$PHONE" log show --start "$T0" --style compact --predicate 'process == "wcd"' >"${LOG_DIR}/${NAME}-wcd-phone.log" 2>&1 || true
  xcrun simctl spawn "$WATCH" log show --start "$T0" --style compact --predicate 'process == "wcd"' >"${LOG_DIR}/${NAME}-wcd-watch.log" 2>&1 || true
}
WATCH_DOWN=0 # step 4 shuts the watch down; a failure there must not leave it off
cleanup() {
  dump_logs
  if [[ "$WATCH_DOWN" == 1 ]] && ! booted "$WATCH"; then xcrun simctl boot "$WATCH" >>"$LOG" 2>&1 || true; fi
  for dev in "${BOOTED_HERE[@]+"${BOOTED_HERE[@]}"}"; do xcrun simctl shutdown "$dev" >>"$LOG" 2>&1 || true; done
}
trap cleanup EXIT

# wait_for <what> <command…>: poll the observable (a store file, a log line) until it holds,
# at most DEADLINE seconds.
wait_for() {
  local what="$1"
  shift
  local end=$((SECONDS + DEADLINE))
  until "$@" >>"$LOG" 2>&1; do
    ((SECONDS < end)) || fail "timed out (${DEADLINE}s) waiting for: ${what}"
    sleep 1
  done
  say "ok: ${what}"
}

pair_connected() { xcrun simctl list pairs | grep -q "${PAIR} (active, connected)"; }
conduit_up() { xcrun simctl spawn "$PHONE" launchctl list | grep -q com.apple.appconduitd; }
wait_for "pair (active, connected)" pair_connected

# ── build and install ──────────────────────────────────────────────────────────────────────
(cd "$PROJECT_DIR" && xcodegen generate --spec project.yml) >>"$LOG" 2>&1
say "building WatchPhoneHost (+ WatchHost under Watch/)"
xcodebuild build -project "${PROJECT_DIR}/ActivityUITest.xcodeproj" -scheme WatchPhoneHost \
  -destination "id=${PHONE}" -derivedDataPath "$DERIVED" >>"$LOG" 2>&1 || fail "build (see ${LOG})"

# The phone app is updated in place, never uninstalled: uninstalling it makes the phone's
# appconduitd send the watch a deletion list a few seconds later, which removes the watch app
# installed meanwhile. Its store stays too (the applied seq is the iPhone's memory of the
# watch outbox), so every run checks its own tap, not a count from zero.
xcrun simctl terminate "$WATCH" "$WATCH_APP_ID" >>"$LOG" 2>&1 || true
xcrun simctl terminate "$PHONE" "$PHONE_APP_ID" >>"$LOG" 2>&1 || true
xcrun simctl install "$PHONE" "$APP" >>"$LOG" 2>&1 || fail "install on the phone"
wait_for "appconduitd on the phone (started by the install)" conduit_up
# The watch app is updated in place too. A WatchHost launched before the watch's wcd has
# re-read the installed apps gets "Failed to get applicationInfo" and its session never
# activates. A first install therefore waits for wcd's InstalledApplicationsChanged; an update
# in place logs none (wcd already knows the app).
watch_app_installed() { xcrun simctl listapps "$WATCH" | grep -q "\"${WATCH_APP_ID}\""; }
WAS_INSTALLED=0
if watch_app_installed; then WAS_INSTALLED=1; fi
T_INSTALL="$(date '+%Y-%m-%d %H:%M:%S')"
xcrun simctl install "$WATCH" "${APP}/Watch/WatchHost.app" >>"$LOG" 2>&1 || fail "install on the watch"
watch_app_installed || fail "the watch app is not installed after simctl install"
watch_wcd_knows_app() {
  xcrun simctl spawn "$WATCH" log show --start "$T_INSTALL" --style compact \
    --predicate 'process == "wcd" AND eventMessage CONTAINS "systemObserverInstalledApplicationsChanged"' 2>/dev/null |
    grep -q systemObserverInstalledApplicationsChanged
}
if [[ "$WAS_INSTALLED" == 0 ]]; then wait_for "watch wcd read the new app" watch_wcd_knows_app; fi

group_dir() { xcrun simctl get_app_container "$1" "$2" groups | cut -f2; }
WATCH_STORE="$(group_dir "$WATCH" "$WATCH_APP_ID")/widget_data.json"
PHONE_STORE="$(group_dir "$PHONE" "$PHONE_APP_ID")/widget_data.json"
rm -f "$WATCH_STORE" "${WATCH_STORE}.lock" # a fresh replica file (the outbox may survive in the defaults copy)
say "watch store ${WATCH_STORE}"
say "phone store ${PHONE_STORE}"

# The phone's wcd: the last of its set-up lines decides. A failed set-up waits for a trigger.
wcd_state() {
  xcrun simctl spawn "$PHONE" log show --last 4h --style compact --predicate 'process == "wcd"' 2>/dev/null |
    grep -E "initial set up failed|InitialSetUpComplete" | tail -n 1
}
wcd_ready() { wcd_state | grep -q InitialSetUpComplete; }
if wcd_state | grep -q "initial set up failed"; then
  say "phone wcd: initial set up failed; installing the phone app again to trigger it"
  xcrun simctl install "$PHONE" "$APP" >>"$LOG" 2>&1 || fail "reinstall on the phone"
  wait_for "phone wcd initial set up complete" wcd_ready
fi

# ── helpers over the store files and the logs ──────────────────────────────────────────────
# store_has <file> <python expr over m (the map) and j (json.loads)>
store_has() {
  [[ -f "$1" ]] && python3 - "$1" "$2" <<'EOF'
import json, sys
m = json.load(open(sys.argv[1]))
j = lambda k: json.loads(m[k]) if k in m else None
ok = eval(sys.argv[2])
print(sys.argv[2], "->", ok)
sys.exit(0 if ok else 1)
EOF
}
store_value() { python3 -c 'import json,sys; print(json.load(open(sys.argv[1])).get(sys.argv[2], ""))' "$1" "$2"; }
# log_has <device> <since> <text>
log_has() {
  xcrun simctl spawn "$1" log show --start "$2" --style compact \
    --predicate "subsystem == \"git.s00d.tauri-widgets\" AND eventMessage CONTAINS \"$3\"" 2>/dev/null | grep -q "$3"
}
now() { date '+%Y-%m-%d %H:%M:%S'; }
launch_watch() { xcrun simctl launch --terminate-running-process "$WATCH" "$WATCH_APP_ID" >>"$LOG" 2>&1; }
launch_phone() { xcrun simctl launch --terminate-running-process "$PHONE" "$PHONE_APP_ID" >>"$LOG" 2>&1; }
# The hosts read E2E_WRITE / E2E_TAP / E2E_OUTBOX from SIMCTL_CHILD_<NAME>.

# ── 1. phone write → watch mirror ──────────────────────────────────────────────────────────
T="$(now)"
launch_watch
wait_for "watch session activated" log_has "$WATCH" "$T" "session activated state=2"
T="$(now)"
SIMCTL_CHILD_E2E_WRITE='{"config:default":"{\"version\":1,\"accessory\":{\"type\":\"text\",\"content\":\"{{data.n}}\"}}","data:default":"{\"n\":1}","push-token-endpoint":"https://example.com","pending_actions":"[]"}' launch_phone
wait_for "phone context sent" log_has "$PHONE" "$T" "context sent"
wait_for "watch store mirrored (data n=1)" store_has "$WATCH_STORE" 'j("data:default") == {"n": 1} and "config:default" in m and "push-token-endpoint" not in m and "__mirror_nonce__" in m'
wait_for "watch timelines reloaded" log_has "$WATCH" "$T" "timelines reloaded"

# ── 2. watch app not running → the context waits for its next launch ───────────────────────
xcrun simctl terminate "$WATCH" "$WATCH_APP_ID" >>"$LOG" 2>&1 || true
T="$(now)"
SIMCTL_CHILD_E2E_WRITE='{"data:default":"{\"n\":2}"}' launch_phone
wait_for "phone context sent (n=2)" log_has "$PHONE" "$T" "context sent"
launch_watch
wait_for "watch store mirrored at launch (n=2)" store_has "$WATCH_STORE" 'j("data:default") == {"n": 2}'

# ── 3. watch tap → it reaches the iPhone; the iPhone app dies before its write ──────────────
T="$(now)"
SIMCTL_CHILD_E2E_HOLD=1 launch_phone
wait_for "phone session activated (holding writes)" log_has "$PHONE" "$T" "session activated"
T="$(now)"
RUN="$(date +%s)" # this run's tap, told apart from any earlier one
SIMCTL_CHILD_E2E_TAP="{\"set\":{\"run\":${RUN}}}" launch_watch
TAP="{\"action\":null,\"instance\":null,\"payload\":null,\"set\":{\"run\":${RUN}}}"
wait_for "iPhone got the watch outbox (write dropped)" log_has "$PHONE" "$T" "hold: write dropped"
SEQ="$(python3 -c 'import json,sys; m=json.load(open(sys.argv[1])); print(json.loads(m["__watch_outbox__"])["seqStart"])' "$WATCH_STORE")"
say "watch outbox seq ${SEQ}"
tap_count() {
  python3 - "$PHONE_STORE" "$TAP" <<'EOF'
import json, sys
m = json.load(open(sys.argv[1]))
q = json.loads(m.get("pending_actions", "[]"))
print(sum(1 for e in q if e.get("action") == "$tap" and e.get("payload") == sys.argv[2] and e.get("group") == "group.git.s00d.widgets.uitest"))
EOF
}
[[ "$(tap_count)" == 0 ]] || fail "a held write reached the iPhone store"

# ── 4. the watch goes offline; the iPhone applies its last context once, a replay is a no-op ─
# With the watch off the phone's WCSession may report the watch app as not installed (seen
# right after a first install), and then it sends nothing: the ack goes when the watch is back
# (step 5), so no send is awaited here.
WATCH_DOWN=1
xcrun simctl shutdown "$WATCH" >>"$LOG" 2>&1
T="$(now)"
launch_phone
one_tap() { [[ "$(tap_count)" == 1 ]]; }
wait_for "iPhone pending_actions holds the \$tap once" one_tap
[[ "$(store_value "$PHONE_STORE" __watch_applied_seq__)" == "$SEQ" ]] || fail "applied seq is not the watch seq ${SEQ}"
PHONE_NONCE="$(store_value "$PHONE_STORE" __meta_nonce__)"
T="$(now)"
launch_phone
wait_for "iPhone got the same outbox again and applied nothing" log_has "$PHONE" "$T" "seqStart=${SEQ} count=1 applied=false"
if log_has "$PHONE" "$T" "installed=true"; then
  wait_for "iPhone resent its ack" log_has "$PHONE" "$T" "force=true"
else
  say "phone sees no watch app while the watch is off: forced resend not checked this run"
fi
one_tap || fail "the replay changed the iPhone queue"
[[ "$(store_value "$PHONE_STORE" __meta_nonce__)" == "$PHONE_NONCE" ]] || fail "the replay wrote the iPhone store"
[[ "$(store_value "$PHONE_STORE" __watch_applied_seq__)" == "$SEQ" ]] || fail "the replay moved the applied seq"
say "ok: replayed watch context is idempotent"

# ── 5. the watch comes back: the queued ack empties its outbox ──────────────────────────────
# No wcd wait here: after a boot the watch's wcd starts on demand and reads the installed apps
# before it answers (InitialSetUpComplete), so the stale-list race of a first install is absent.
xcrun simctl boot "$WATCH" >>"$LOG" 2>&1
xcrun simctl bootstatus "$WATCH" -b >>"$LOG" 2>&1
WATCH_DOWN=0
wait_for "pair (active, connected) again" pair_connected
T="$(now)"
launch_watch
wait_for "watch outbox acked (empty, seqStart $((SEQ + 1)))" store_has "$WATCH_STORE" "j('__watch_outbox__') == {'seqStart': $((SEQ + 1)), 'envelopes': []}"
wait_for "iPhone got the empty outbox" log_has "$PHONE" "$T" "seqStart=$((SEQ + 1)) count=0"

# ── 6. the last iPhone context delivered again (watch relaunch) → no write on the watch ─────
# WCSession redelivers the latest context at activation (a context equal to the last sent one
# is not sent again at all: a fresh phone bridge resending it reaches no one).
WATCH_NONCE="$(store_value "$WATCH_STORE" __meta_nonce__)"
T="$(now)"
launch_watch
wait_for "watch re-applied the last iPhone context and changed nothing" log_has "$WATCH" "$T" "mirrored=false ack=${SEQ} acked=false"
[[ "$(store_value "$WATCH_STORE" __meta_nonce__)" == "$WATCH_NONCE" ]] || fail "the replayed context wrote the watch store"
say "ok: replayed iPhone context is idempotent"

say "PASS"
