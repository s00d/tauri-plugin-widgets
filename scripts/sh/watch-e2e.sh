#!/usr/bin/env bash
# Apple Watch transport e2e on a paired iPhone + Apple Watch simulator (watch design §2,
# ADR 0013): the plugin's real WatchConnectivity code on both ends, no fakes.
#   - iPhone: tests/ios-ui WatchPhoneHost (ios/Sources/WatchBridge.swift + an App Group writer)
#   - watch:  tests/ios-ui WatchHost (TauriWatchAppDelegate from TauriWidgets)
# Stories, each waited for on the store files / log lines it must produce (with a deadline):
#   1. phone write → the watch store has the mirrored keys and the timelines are reloaded
#   2. the watch app not running → a phone write still reaches it at its next launch
#   3. a store write the phone app did not make (widget extension) → mirrored at its next launch
#   4. watch tap (forwardTap) → the outbox reaches the iPhone app, which dies before its write
#   5. the watch offline (shut down): the iPhone app applies the last watch context at launch,
#      the $tap lands in pending_actions once; a relaunch (the same context again) is a no-op
#      and resends the ack
#   6. the iPhone store wiped before the watch got the ack: the new store (new epoch) applies
#      nothing from the old one
#   7. the watch back: it syncs with the new epoch and drops the envelopes the old store applied
#   8. watch tap with the iPhone app up → applied once, acked, the outbox empties
#   9. the last iPhone context delivered again (watch app relaunch) → no write on the watch
#  10. taps in the watch app's widget list (TauriWatchWidgetList, the init-ios --watch screen),
#      made by WatchHostUITests through the real UI: the toggle flips on the watch at once and
#      the toggle and button taps land in the iPhone's pending_actions; the iPhone's ack (its
#      app has not applied the toggle yet) does not flip it back, its applied state then does;
#      a deep-link "Open" button is inert in the app (no dead link); the taps arrive as a
#      watch message (fast channel; its delay is measured and logged)
#  11. a second App Group: written once by the iPhone app, it is mirrored into the watch's own
#      second group store; a later write to it the app did not make reaches the watch at the
#      app's next launch with no new write (the iPhone group registry)
#  12. images: a store image (`asset`) and a url image the Rust prefetch filled (`data`) are
#      pulled by the watch in chunks and drawn; the url image's `data` stays off the watch
#      config; a screenshot of the watch app is kept (target/logs/watch-e2e-image.png)
#  13. a source with a secret (watchSecrets on): the watch pulls the secrets revision with only
#      the name sent to a listed host, and the iPhone's cached response arrives as a `fetched:`
#      blob with its time; opt-in off → the watch deletes what it stored
#  14. a write made in the companion app's widget extension (started by a Live Activity) while
#      the app runs reaches the watch: the extension posts the store-written Darwin
#      notification and the app mirrors (ADR 0014 A6). The extension's own WCSession
#      activation outcome is logged as the A6 evidence (target/logs/watch-e2e-extension.log)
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
# widget_store: the store values are envelopes (ADR 0015); it reads and writes them.
export PYTHONPATH="${ROOT}/scripts/py"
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
# Millisecond stamps: `log show --start` takes whole seconds, so a stamp taken in the same
# second as an earlier line would include it (a launch's write seen as the next launch's).
# `log_since` asks from the whole second and keeps the lines at or after the stamp.
now() { python3 -c 'import datetime; print(datetime.datetime.now().strftime("%Y-%m-%d %H:%M:%S.%f")[:-3])'; }
log_since() {
  local dev="$1" t="$2"
  shift 2
  xcrun simctl spawn "$dev" log show --start "${t%.*}" "$@" | awk -v t="$t" 'substr($0, 1, 23) >= t'
}
T0="$(date '+%Y-%m-%d %H:%M:%S')"

dump_logs() {
  local pred='subsystem == "git.s00d.tauri-widgets"'
  log_since "$PHONE" "$T0" --style compact --predicate "$pred" >"${LOG_DIR}/${NAME}-phone.log" 2>&1 || true
  log_since "$WATCH" "$T0" --style compact --predicate "$pred" >"${LOG_DIR}/${NAME}-watch.log" 2>&1 || true
  log_since "$PHONE" "$T0" --style compact --predicate 'process == "wcd"' >"${LOG_DIR}/${NAME}-wcd-phone.log" 2>&1 || true
  log_since "$WATCH" "$T0" --style compact --predicate 'process == "wcd"' >"${LOG_DIR}/${NAME}-wcd-watch.log" 2>&1 || true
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
say "building WatchHostUITests (step 10)"
xcodebuild build-for-testing -project "${PROJECT_DIR}/ActivityUITest.xcodeproj" -scheme WatchHostUITests \
  -destination "id=${WATCH}" -derivedDataPath "$DERIVED" >>"$LOG" 2>&1 || fail "build WatchHostUITests (see ${LOG})"

# The phone app is updated in place, never uninstalled: uninstalling it makes the phone's
# appconduitd send the watch a deletion list a few seconds later, which removes the watch app
# installed meanwhile. Its store stays too (the applied seq is the iPhone's memory of the
# watch outbox), so every run checks its own tap, not a count from zero.
xcrun simctl terminate "$WATCH" "$WATCH_APP_ID" >>"$LOG" 2>&1 || true
xcrun simctl terminate "$PHONE" "$PHONE_APP_ID" >>"$LOG" 2>&1 || true
xcrun simctl install "$PHONE" "$APP" >>"$LOG" 2>&1 || fail "install on the phone"
# After a fresh headless boot the install alone may not start it (seen: still down after 2 min);
# a WCSession in the phone app does: wcd asks appconduitd at once, and on a cold-booted pair
# appconduitd came up 160 s later (25 s on a warm one), so this one wait gets
# WATCH_E2E_CONDUIT_DEADLINE (300 s): it is the simulator's own start-up, not a delivery.
if ! conduit_up; then
  xcrun simctl launch "$PHONE" "$PHONE_APP_ID" >>"$LOG" 2>&1 || true
fi
DEADLINE="${WATCH_E2E_CONDUIT_DEADLINE:-300}" wait_for "appconduitd on the phone (started by the install or the phone app's WCSession)" conduit_up
xcrun simctl terminate "$PHONE" "$PHONE_APP_ID" >>"$LOG" 2>&1 || true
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
  log_since "$WATCH" "$T_INSTALL" --style compact \
    --predicate 'process == "wcd" AND eventMessage CONTAINS "systemObserverInstalledApplicationsChanged"' 2>/dev/null |
    grep -q systemObserverInstalledApplicationsChanged
}
if [[ "$WAS_INSTALLED" == 0 ]]; then wait_for "watch wcd read the new app" watch_wcd_knows_app; fi

GROUP="group.git.s00d.widgets.uitest"
GROUP2="${GROUP}2"
# group_dir <device> <app> <group>: one line per group of the app ("<group>\t<path>").
group_dir() { xcrun simctl get_app_container "$1" "$2" groups | awk -F'\t' -v g="$3" '$1 == g { print $2 }'; }
WATCH_STORE="$(group_dir "$WATCH" "$WATCH_APP_ID" "$GROUP")/widget_data.json"
PHONE_STORE="$(group_dir "$PHONE" "$PHONE_APP_ID" "$GROUP")/widget_data.json"
WATCH_STORE2="$(group_dir "$WATCH" "$WATCH_APP_ID" "$GROUP2")/widget_data.json"
PHONE_STORE2="$(group_dir "$PHONE" "$PHONE_APP_ID" "$GROUP2")/widget_data.json"
[[ "$WATCH_STORE2" != /widget_data.json && "$PHONE_STORE2" != /widget_data.json ]] || fail "no ${GROUP2} container (entitlements)"
rm -f "$WATCH_STORE" "${WATCH_STORE}.lock" "$WATCH_STORE2" "${WATCH_STORE2}.lock" # fresh replica files (the outbox may survive in the defaults copy)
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
import json, sys, widget_store
m = widget_store.load(sys.argv[1])
j = lambda k: json.loads(m[k]) if k in m else None
ok = eval(sys.argv[2])
print(sys.argv[2], "->", ok)
sys.exit(0 if ok else 1)
EOF
}
store_value() { python3 -c 'import sys,widget_store; print(widget_store.load(sys.argv[1]).get(sys.argv[2], ""))' "$1" "$2"; }
# log_has <device> <since> <text>
log_has() {
  log_since "$1" "$2" --style compact \
    --predicate "subsystem == \"git.s00d.tauri-widgets\" AND eventMessage CONTAINS \"$3\"" 2>/dev/null | grep -q "$3"
}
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

# ── 3. a write the app did not make (widget extension) → mirrored at the app's next launch ──
xcrun simctl terminate "$PHONE" "$PHONE_APP_ID" >>"$LOG" 2>&1 || true
python3 - "$PHONE_STORE" <<'EOF'
import json, sys, widget_store
m = widget_store.load(sys.argv[1])
m["data:default"] = '{"n":3}'
m["__meta_nonce__"] = str(int(m.get("__meta_nonce__", "0")) + 1)
widget_store.save(sys.argv[1], m)
EOF
launch_phone
wait_for "watch store mirrored after the phone app launch (n=3)" store_has "$WATCH_STORE" 'j("data:default") == {"n": 3}'

# ── 4. watch tap → it reaches the iPhone; the iPhone app dies before its write ──────────────
T="$(now)"
SIMCTL_CHILD_E2E_HOLD=1 launch_phone
wait_for "phone session activated (holding writes)" log_has "$PHONE" "$T" "session activated"
T="$(now)"
RUN="$(date +%s)" # this run's tap, told apart from any earlier one
SIMCTL_CHILD_E2E_TAP="{\"set\":{\"run\":${RUN}}}" launch_watch
TAP="{\"action\":null,\"instance\":null,\"payload\":null,\"set\":{\"run\":${RUN}}}"
wait_for "iPhone got the watch outbox (write dropped)" log_has "$PHONE" "$T" "hold: write dropped"
outbox() { python3 -c 'import json,sys,widget_store; m=widget_store.load(sys.argv[1]); print(json.loads(m["__watch_outbox__"]).get(sys.argv[2], ""))' "$WATCH_STORE" "$1"; }
OUT_ID="$(outbox id)"
OUT_START="$(outbox seqStart)"
OUT_COUNT="$(python3 -c 'import json,sys,widget_store; m=widget_store.load(sys.argv[1]); print(len(json.loads(m["__watch_outbox__"])["envelopes"]))' "$WATCH_STORE")"
SEQ=$((OUT_START + OUT_COUNT - 1)) # the tap is the last envelope
EPOCH1="$(store_value "$PHONE_STORE" __watch_epoch__)"
[[ -n "$EPOCH1" && "$(outbox peer)" == "$EPOCH1" ]] || fail "the watch outbox is not synced with the phone store epoch ${EPOCH1}"
say "watch outbox ${OUT_ID}: seq ${SEQ} (seqStart ${OUT_START}, ${OUT_COUNT} envelopes), phone epoch ${EPOCH1}"
tap_count() {
  python3 - "$PHONE_STORE" "$1" <<'EOF'
import json, sys, widget_store
m = widget_store.load(sys.argv[1])
q = json.loads(m.get("pending_actions", "[]"))
print(sum(1 for e in q if e.get("action") == "$tap" and e.get("payload") == sys.argv[2] and e.get("group") == "group.git.s00d.widgets.uitest"))
EOF
}
applied_seq() { python3 -c 'import json,sys,widget_store; m=widget_store.load(sys.argv[1]); print(json.loads(m.get("__watch_applied__", "{}")).get(sys.argv[2], ""))' "$PHONE_STORE" "$1"; }
[[ "$(tap_count "$TAP")" == 0 ]] || fail "a held write reached the iPhone store"

# ── 5. the watch goes offline; the iPhone applies its last context once, a replay is a no-op ─
# With the watch off the phone's WCSession may report the watch app as not installed (seen
# right after a first install), and then it sends nothing: what the watch must learn reaches it
# when it is back (step 7), so no send is awaited here.
WATCH_DOWN=1
xcrun simctl shutdown "$WATCH" >>"$LOG" 2>&1
T="$(now)"
launch_phone
one_tap() { [[ "$(tap_count "$TAP")" == 1 ]]; }
wait_for "iPhone pending_actions holds the \$tap once" one_tap
[[ "$(applied_seq "$OUT_ID")" == "$SEQ" ]] || fail "applied seq of ${OUT_ID} is not the watch seq ${SEQ}"
PHONE_NONCE="$(store_value "$PHONE_STORE" __meta_nonce__)"
T="$(now)"
launch_phone
wait_for "iPhone got the same outbox again and applied nothing" log_has "$PHONE" "$T" "seqStart=${OUT_START} count=${OUT_COUNT} applied=false"
if log_has "$PHONE" "$T" "installed=true"; then
  wait_for "iPhone resent its ack" log_has "$PHONE" "$T" "force=true"
else
  say "phone sees no watch app while the watch is off: forced resend not checked this run"
fi
one_tap || fail "the replay changed the iPhone queue"
[[ "$(store_value "$PHONE_STORE" __meta_nonce__)" == "$PHONE_NONCE" ]] || fail "the replay wrote the iPhone store"
[[ "$(applied_seq "$OUT_ID")" == "$SEQ" ]] || fail "the replay moved the applied seq"
say "ok: replayed watch context is idempotent"

# ── 6. the iPhone store is wiped (app reinstalled) before the watch got the ack ─────────────
# The watch still holds the tap the old store applied: the new store must not apply it again.
xcrun simctl terminate "$PHONE" "$PHONE_APP_ID" >>"$LOG" 2>&1 || true
rm -f "$PHONE_STORE" "${PHONE_STORE}.lock"
T="$(now)"
launch_phone
wait_for "iPhone (new store) got the old outbox and applied nothing" log_has "$PHONE" "$T" "peer=${EPOCH1} seqStart=${OUT_START} count=${OUT_COUNT} applied=false"
EPOCH2="$(store_value "$PHONE_STORE" __watch_epoch__)"
[[ -n "$EPOCH2" && "$EPOCH2" != "$EPOCH1" ]] || fail "the new phone store has no new epoch (${EPOCH2})"
[[ "$(tap_count "$TAP")" == 0 ]] || fail "the new store applied a tap the old one had applied"
say "ok: new phone store ${EPOCH2} applied nothing from epoch ${EPOCH1}"

# ── 7. the watch comes back: it learns the new store and drops what the old one applied ─────
# No wcd wait here: after a boot the watch's wcd starts on demand and reads the installed apps
# before it answers (InitialSetUpComplete), so the stale-list race of a first install is absent.
DROPPED="$(outbox dropped)"
xcrun simctl boot "$WATCH" >>"$LOG" 2>&1
xcrun simctl bootstatus "$WATCH" -b >>"$LOG" 2>&1
WATCH_DOWN=0
wait_for "pair (active, connected) again" pair_connected
T="$(now)"
launch_watch
NEXT=$((SEQ + 1))
# The old store's last context (its ack, sent while the watch was off) may arrive first: then
# the envelope leaves acked, else the new epoch drops it. Either way it was applied once.
wait_for "watch outbox synced with ${EPOCH2} (empty, seqStart ${NEXT})" store_has "$WATCH_STORE" \
  "{k: v for k, v in j('__watch_outbox__').items() if k != 'dropped'} == {'id': '${OUT_ID}', 'peer': '${EPOCH2}', 'seqStart': ${NEXT}, 'envelopes': []} and j('__watch_outbox__')['dropped'] in (${DROPPED}, ${DROPPED} + ${OUT_COUNT})"
DROPPED_NOW="$(outbox dropped)"
if [[ "$DROPPED_NOW" == "$DROPPED" ]]; then say "the old store's ack arrived first: acked"; else say "dropped by the new epoch: ${OUT_COUNT}"; fi
wait_for "iPhone got the synced empty outbox" log_has "$PHONE" "$T" "peer=${EPOCH2} seqStart=${NEXT} count=0"
[[ "$(tap_count "$TAP")" == 0 ]] || fail "the new store applied a tap the old one had applied"

# ── 8. watch tap with the iPhone app up → applied once, acked, the outbox empties ───────────
T="$(now)"
RUN2="$((RUN + 1))"
SIMCTL_CHILD_E2E_TAP="{\"set\":{\"run\":${RUN2}}}" launch_watch
TAP2="{\"action\":null,\"instance\":null,\"payload\":null,\"set\":{\"run\":${RUN2}}}"
one_tap2() { [[ "$(tap_count "$TAP2")" == 1 ]]; }
wait_for "iPhone pending_actions holds the second \$tap once" one_tap2
wait_for "watch outbox acked (empty, seqStart $((NEXT + 1)))" store_has "$WATCH_STORE" \
  "j('__watch_outbox__')['envelopes'] == [] and j('__watch_outbox__')['seqStart'] == $((NEXT + 1)) and j('__watch_outbox__')['dropped'] == ${DROPPED_NOW}"
[[ "$(applied_seq "$OUT_ID")" == "$NEXT" ]] || fail "applied seq of ${OUT_ID} is not ${NEXT}"

# ── 9. the last iPhone context delivered again (watch relaunch) → no write on the watch ─────
# WCSession redelivers the latest context at activation (a context equal to the last sent one
# is not sent again at all: a fresh phone bridge resending it reaches no one).
WATCH_NONCE="$(store_value "$WATCH_STORE" __meta_nonce__)"
T="$(now)"
launch_watch
wait_for "watch re-applied the last iPhone context and changed nothing" log_has "$WATCH" "$T" "mirrored=false ack=${NEXT} outboxChanged=false"
[[ "$(store_value "$WATCH_STORE" __meta_nonce__)" == "$WATCH_NONCE" ]] || fail "the replayed context wrote the watch store"
say "ok: replayed iPhone context is idempotent"

# ── 10. taps in the watch app's widget list, through the real UI ───────────────────────────
LIST_CONFIG='{"version":1,"state":{"done":false},"accessory":{"type":"vstack","children":[{"type":"button","label":"Bump","action":"bump"},{"type":"button","label":"Open","url":"watche2e://open"},{"type":"toggle","label":"Done","isOn":false,"bind":{"isOn":"state.done"},"set":{"done":"$toggle"}},{"type":"text","content":"done={{state.done}}"}]}}'
T="$(now)"
SIMCTL_CHILD_E2E_WRITE="$(python3 -c 'import json,sys; print(json.dumps({"config:default": sys.argv[1], "state:default": "{}"}))' "$LIST_CONFIG")" launch_phone
wait_for "watch store mirrored the list widget" store_has "$WATCH_STORE" '"Bump" in m.get("config:default", "")'
list_taps() {
  python3 - "$PHONE_STORE" <<'EOF'
import json, sys, widget_store
m = widget_store.load(sys.argv[1])
taps = [json.loads(e["payload"]) for e in json.loads(m.get("pending_actions", "[]")) if e.get("action") == "$tap"]
print(sum(1 for t in taps if t.get("set") == {"done": "$toggle"}), sum(1 for t in taps if t.get("action") == "bump"))
EOF
}
read -r TOGGLES0 BUMPS0 < <(list_taps)
xcodebuild test-without-building -project "${PROJECT_DIR}/ActivityUITest.xcodeproj" -scheme WatchHostUITests \
  -destination "id=${WATCH}" -derivedDataPath "$DERIVED" >"${LOG_DIR}/${NAME}-uitest.log" 2>&1 ||
  fail "WatchHostUITests (see ${LOG_DIR}/${NAME}-uitest.log)"
say "ok: WatchHostUITests tapped Done (done=true shown on the watch) and Bump"
both_taps() { [[ "$(list_taps)" == "$((TOGGLES0 + 1)) $((BUMPS0 + 1))" ]]; }
wait_for "iPhone pending_actions holds the toggle and the button tap from the app" both_taps
# The fast channel: the watch app sends its outbox as a message too (the context arrives when
# the system chooses: 39 s on a device). The line the iPhone logs when a message applied taps
# is the event; `age` (ms since the newest tap) is the measured delivery delay.
wait_for "iPhone applied the list taps from a watch message" log_has "$PHONE" "$T" "applied=true via=message"
AGE="$(log_since "$PHONE" "$T" --style compact \
  --predicate 'subsystem == "git.s00d.tauri-widgets" AND eventMessage CONTAINS "applied=true via=message"' 2>/dev/null |
  grep -o 'age=[0-9-]*' | tail -1)"
say "ok: watch tap to iPhone queue over sendMessage: ${AGE#age=} ms"
watch_acked() { store_has "$WATCH_STORE" "j('__watch_outbox__')['envelopes'] == []"; }
wait_for "watch outbox acked (the iPhone queued both taps)" watch_acked
store_has "$WATCH_STORE" 'j("state:default") == {"done": True} and "state:default" in j("__watch_local__")' >>"$LOG" 2>&1 ||
  fail "the iPhone's ack (tap queued, not applied) flipped the watch toggle back"
say "ok: the ack did not undo the toggle on the watch"
# The iPhone app applies the queued toggle (as apply_widget_tap writes it): its state wins.
xcrun simctl terminate "$PHONE" "$PHONE_APP_ID" >>"$LOG" 2>&1 || true
python3 - "$PHONE_STORE" <<'EOF'
import json, sys, widget_store
m = widget_store.load(sys.argv[1])
m["state:default"] = '{"done":true,"applied":1}'
m["__meta_nonce__"] = str(int(m.get("__meta_nonce__", "0")) + 1)
widget_store.save(sys.argv[1], m)
EOF
launch_phone
launch_watch # the UI test ended it: the context waits for its next launch
wait_for "watch shows the iPhone's applied state, nothing kept locally" store_has "$WATCH_STORE" \
  'j("state:default") == {"done": True, "applied": 1} and "__watch_local__" not in m'

# ── 11. a second App Group: mirrored into the watch's own store; registered across launches ─
RUN3="$(date +%s)"
T="$(now)"
SIMCTL_CHILD_E2E_GROUP="$GROUP2" SIMCTL_CHILD_E2E_WRITE="{\"data:default\":\"{\\\"g\\\":${RUN3}}\"}" launch_phone
wait_for "watch ${GROUP2} store mirrored (g=${RUN3})" store_has "$WATCH_STORE2" "j('data:default') == {'g': ${RUN3}}"
store_has "$WATCH_STORE" "j('data:default') != {'g': ${RUN3}}" >>"$LOG" 2>&1 || fail "the ${GROUP2} write reached the ${GROUP} store"
say "ok: the second group is its own store on the watch"
# A write the app did not make, to the second group only: the next launch writes nothing and
# still mirrors it (the group was registered by the earlier launch).
xcrun simctl terminate "$PHONE" "$PHONE_APP_ID" >>"$LOG" 2>&1 || true
python3 - "$PHONE_STORE2" "$RUN3" <<'EOF'
import json, sys, widget_store
m = widget_store.load(sys.argv[1])
m["data:default"] = json.dumps({"g": int(sys.argv[2]) + 1}, separators=(",", ":"))
m["__meta_nonce__"] = str(int(m.get("__meta_nonce__", "0")) + 1)
widget_store.save(sys.argv[1], m)
EOF
T="$(now)"
launch_phone
wait_for "watch ${GROUP2} store mirrored at the app's next launch (g=$((RUN3 + 1)))" store_has "$WATCH_STORE2" "j('data:default') == {'g': $((RUN3 + 1))}"
log_has "$PHONE" "$T" "store written" && fail "the launch wrote a store (the mirror must need no write)"
say "ok: a group written in an earlier launch is mirrored at launch"

# ── 12. images: pulled in chunks from the iPhone, drawn on the watch ───────────────────────
# A 300×300 PNG (noisy, so the watch copy takes a few chunks) in the phone's image store, and
# the same bytes as the `data:` the Rust prefetch puts on a url image.
PNG_B64="$(python3 - "$(group_dir "$PHONE" "$PHONE_APP_ID" "$GROUP")/widget-images" <<'EOF'
import base64, os, random, struct, sys, zlib
w = h = 300
rnd = random.Random(7)
rows = b"".join(b"\x00" + bytes(rnd.randrange(256) for _ in range(w * 3)) for _ in range(h))
chunk = lambda t, d: struct.pack(">I", len(d)) + t + d + struct.pack(">I", zlib.crc32(t + d) & 0xffffffff)
png = b"\x89PNG\r\n\x1a\n" + chunk(b"IHDR", struct.pack(">IIBBBBB", w, h, 8, 2, 0, 0, 0)) + chunk(b"IDAT", zlib.compress(rows)) + chunk(b"IEND", b"")
os.makedirs(sys.argv[1], exist_ok=True)
open(os.path.join(sys.argv[1], "logo"), "wb").write(png)
print(base64.b64encode(png).decode())
EOF
)"
IMAGE_CONFIG="$(python3 -c 'import json,sys; print(json.dumps({"config:default": json.dumps({"version": 1, "accessory": {"type": "hstack", "children": [{"type": "image", "asset": "logo", "size": 40}, {"type": "image", "url": "https://img.example.test/sun.png", "data": "data:image/png;base64," + sys.argv[1], "size": 40}]}})}))' "$PNG_B64")"
T="$(now)"
SIMCTL_CHILD_E2E_WRITE="$IMAGE_CONFIG" launch_phone
launch_watch
WATCH_IMAGES="$(dirname "$WATCH_STORE")/widget-images"
URL_FILE="u-$(python3 -c 'import hashlib,sys; print(hashlib.sha256(sys.argv[1].encode()).hexdigest()[:62])' "https://img.example.test/sun.png")"
images_drawn() {
  python3 - "$WATCH_IMAGES" "$URL_FILE" <<'EOF'
import hashlib, json, os, sys
d, url_file = sys.argv[1], sys.argv[2]
refs = json.load(open(os.path.join(d, "blobs", "index.json")))["refs"]
ok = True
for ref, path in (("image:asset:logo", "logo"), ("image:url:https://img.example.test/sun.png", url_file)):
    p = os.path.join(d, path)
    got = hashlib.sha256(open(p, "rb").read()).hexdigest() if os.path.exists(p) else None
    print(ref, refs.get(ref), got)
    ok = ok and ref in refs and got == refs[ref]
sys.exit(0 if ok else 1)
EOF
}
wait_for "watch pulled and placed both images (the placed files hash to the iPhone's blobs)" images_drawn
log_has "$PHONE" "$T" "pull answered" || fail "the iPhone answered no pull"
REPLIES="$(log_since "$PHONE" "$T" --style compact \
  --predicate 'subsystem == "git.s00d.tauri-widgets" AND eventMessage CONTAINS "pull answered"' 2>/dev/null | grep -c "pull answered" || true)"
say "ok: images pulled in ${REPLIES} pull replies"
store_has "$WATCH_STORE" '"data" not in json.dumps(j("config:default")["accessory"]["children"][1])' >>"$LOG" 2>&1 ||
  fail "the url image's prefetched data reached the watch config"
say "ok: the url image's data stayed on the iPhone"
xcrun simctl io "$WATCH" screenshot "${LOG_DIR}/${NAME}-image.png" >>"$LOG" 2>&1 || fail "watch screenshot"
say "ok: watch app screenshot ${LOG_DIR}/${NAME}-image.png"

# ── 13. a source with a secret: secrets revision pulled, the iPhone's response mirrored ──────
SECRET_CONFIG='{"config:default":"{\"version\":1,\"accessory\":{\"type\":\"text\",\"content\":\"{{data.temp}}\"},\"source\":{\"url\":\"https://api.example.com/w\",\"headers\":{\"Authorization\":\"Bearer {{secret.API_KEY}}\",\"X-Other\":\"{{secret.OTHER}}\"}}}","config:other":"{\"version\":1,\"accessory\":{\"type\":\"text\",\"content\":\"x\"},\"source\":{\"url\":\"https://elsewhere.example.net/t\",\"headers\":{\"X-Key\":\"{{secret.FAR}}\"}}}"}'
FETCHED_TS="$(python3 -c 'import time; print(int(time.time() * 1000))')"
FETCHED_RAW='{"temp":5}'
T="$(now)"
SIMCTL_CHILD_E2E_WRITE="$SECRET_CONFIG" \
  SIMCTL_CHILD_E2E_SECRETS='{"rev":"r-1","hosts":["api.example.com"],"values":{"API_KEY":"e2e-key","OTHER":"e2e-other","FAR":"e2e-far"}}' \
  SIMCTL_CHILD_E2E_FETCHED="{\"default\":{\"raw\":$(python3 -c 'import json,sys; print(json.dumps(sys.argv[1]))' "$FETCHED_RAW"),\"ts\":${FETCHED_TS}}}" \
  launch_phone
launch_watch
watch_index_has() {
  python3 - "$WATCH_IMAGES" "$1" "$FETCHED_RAW" "$FETCHED_TS" <<'EOF'
import hashlib, json, os, sys
d, cond, raw, ts = sys.argv[1], sys.argv[2], sys.argv[3], int(sys.argv[4])
i = json.load(open(os.path.join(d, "blobs", "index.json")))
sha = i["refs"].get("fetched:default")
p = os.path.join(d, "blobs", sha) if sha else None
body = open(p).read() if p and os.path.exists(p) else None
ok = eval(cond)
print(cond, "->", ok, {k: v for k, v in i.items() if k != "refs"})
sys.exit(0 if ok else 1)
EOF
}
# the wire revision: the app's r-1, the names a reply holds, an empty line, the listed hosts
# (WatchExtras.secretsRev: a delisted host moves it)
WIRE_REV="$(python3 -c 'import hashlib; print(hashlib.sha256(b"r-1\nAPI_KEY\nOTHER\n\napi.example.com").hexdigest()[:16])')"
wait_for "watch stored secrets revision ${WIRE_REV} with the listed-host names only" \
  watch_index_has 'i.get("secretsHave") == "'"$WIRE_REV"'" and i.get("secretNames") == ["API_KEY", "OTHER"]'
log_has "$PHONE" "$T" "secrets answered" || fail "the iPhone answered no secrets request"
log_has "$WATCH" "$T" "secrets pulled" || fail "the watch logged no secrets pull"
say "ok: secrets pulled (names of the listed host only, FAR left out)"
wait_for "watch pulled the iPhone's cached response" \
  watch_index_has 'i.get("fetchedTs", {}).get("default") == ts and body == raw'
say "ok: the iPhone's source response is on the watch with its time"
if log_since "$PHONE" "$T" --style compact \
  --predicate 'subsystem == "git.s00d.tauri-widgets"' 2>/dev/null | grep -q "e2e-key"; then
  fail "a secret value reached the iPhone log"
fi
if log_since "$WATCH" "$T" --style compact \
  --predicate 'subsystem == "git.s00d.tauri-widgets"' 2>/dev/null | grep -q "e2e-key"; then
  fail "a secret value reached the watch log"
fi
store_has "$WATCH_STORE" '"e2e-key" not in json.dumps(m)' >>"$LOG" 2>&1 || fail "a secret value reached the watch store"
say "ok: no secret value in a log or the store"

T="$(now)"
SIMCTL_CHILD_E2E_WRITE='{"data:default":"{\"temp\":6}"}' launch_phone
launch_watch
wait_for "opt-in off: the watch deleted its secrets" watch_index_has '"secretsHave" not in i and "secretNames" not in i and "secretsRev" not in i'
say "ok: opt-in off deletes the watch secrets"

# ── 14. a widget extension write reaches the watch through the extension's WCSession ────────
T="$(now)"
launch_watch
SIMCTL_CHILD_E2E_ACTIVITY=1 launch_phone
wait_for "the companion's widget extension wrote data:ext" log_has "$PHONE" "$T" "extension wrote data:ext"
EXT_N="$(log_since "$PHONE" "$T" --style compact \
  --predicate 'subsystem == "git.s00d.tauri-widgets" AND eventMessage CONTAINS "extension wrote data:ext"' 2>/dev/null |
  grep -o 'n=[0-9]*' | tail -1 | cut -d= -f2)"
log_since "$PHONE" "$T" --style compact \
  --predicate 'subsystem == "git.s00d.tauri-widgets" AND process == "WatchPhoneExtension"' >>"$LOG" 2>&1 || true
log_since "$PHONE" "$T" --style compact --info --debug \
  --predicate 'process == "WatchPhoneExtension"' >"${LOG_DIR}/${NAME}-extension.log" 2>&1 || true
say "evidence: $(grep -o 'extension activation.*' "${LOG_DIR}/${NAME}-extension.log" | head -1)"
wait_for "the app heard the extension's store-written notification" log_has "$PHONE" "$T" "store-written notification"
wait_for "watch store mirrored the extension's write (n=${EXT_N})" store_has "$WATCH_STORE" "j('data:ext') == {'n': ${EXT_N}}"
say "ok: a widget extension write reached the watch through the running app"
T="$(now)"
SIMCTL_CHILD_E2E_ACTIVITY=end launch_phone
wait_for "the activity ended (no later run redraws it)" log_has "$PHONE" "$T" "activity ended"

say "PASS"
