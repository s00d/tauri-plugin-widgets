#!/usr/bin/env bash
# Live Activity UI test on an iOS Simulator: tests/ios-ui (host app + TauriLiveActivity
# extension + XCUITest that reads the Lock Screen through SpringBoard).
#
#   scripts/sh/ios-activity-uitest.sh                 # first available iPhone simulator
#   IOS_UITEST_DEVICE="iPhone 17" scripts/sh/ios-activity-uitest.sh   # name or UDID
#
# Needs Xcode and xcodegen (brew install xcodegen). Boots the simulator headless with
# `xcrun simctl` when it is not booted and shuts it down again afterwards; a simulator that
# was already booted is left running. Full log: target/logs/ios-activity-uitest.log.
# IOS_UITEST_SCHEME / IOS_UITEST_NAME pick another scheme of tests/ios-ui (ios-quick-actions-uitest.sh).
set -euo pipefail

ROOT="$(cd "$(dirname "$0")/../.." && pwd)"
PROJECT_DIR="${ROOT}/tests/ios-ui"
LOG_DIR="${ROOT}/target/logs"
NAME="${IOS_UITEST_NAME:-ios-activity-uitest}"
SCHEME="${IOS_UITEST_SCHEME:-ActivityHostUITests}"
LOG="${LOG_DIR}/${NAME}.log"
DERIVED="${ROOT}/target/ios-ui/DerivedData"
RESULT="${ROOT}/target/ios-ui/${SCHEME}.xcresult"

for tool in xcodegen xcodebuild xcrun; do
  command -v "$tool" >/dev/null 2>&1 || { echo "${NAME}: $tool not found (xcodegen: brew install xcodegen)" >&2; exit 1; }
done

WANT="${IOS_UITEST_DEVICE:-}"
UDID="$(
  xcrun simctl list devices available -j | WANT="$WANT" python3 -c '
import json, os, sys
want = os.environ["WANT"]
devs = [d for rt, ds in json.load(sys.stdin)["devices"].items() if "iOS" in rt for d in ds]
pick = [d for d in devs if want in (d["udid"], d["name"])] if want else [d for d in devs if d["name"].startswith("iPhone")]
pick.sort(key=lambda d: d["state"] != "Booted")  # prefer one that is already up
print(pick[0]["udid"] if pick else "")
'
)"
if [[ -z "$UDID" ]]; then
  echo "${NAME}: no iOS simulator matches '${WANT:-iPhone*}' (xcrun simctl list devices available)" >&2
  exit 1
fi

BOOTED_HERE=0
if ! xcrun simctl list devices booted | grep -q "$UDID"; then
  xcrun simctl boot "$UDID"
  BOOTED_HERE=1
fi
cleanup() {
  if [[ "$BOOTED_HERE" == 1 ]]; then xcrun simctl shutdown "$UDID" || true; fi
}
trap cleanup EXIT
xcrun simctl bootstatus "$UDID" -b >/dev/null

mkdir -p "$LOG_DIR" "$(dirname "$RESULT")"
rm -rf "$RESULT"
(cd "$PROJECT_DIR" && xcodegen generate --spec project.yml) >"$LOG" 2>&1

echo "${NAME}: simulator $UDID, log $LOG"
START="$(date '+%Y-%m-%d %H:%M:%S')"
set +e
xcodebuild test \
  -project "${PROJECT_DIR}/ActivityUITest.xcodeproj" \
  -scheme "$SCHEME" \
  -destination "id=${UDID}" \
  -derivedDataPath "$DERIVED" \
  -resultBundlePath "$RESULT" \
  >>"$LOG" 2>&1
CODE=$?
set -e

grep -E "Test Case .*(passed|failed)|error:|\*\* TEST" "$LOG" || true
if [[ "$SCHEME" == ActivityHostUITests ]]; then
  # ADR 0014 A6: the extension logs whether WatchConnectivity runs in it (run this on the
  # iPhone of a watch pair for the evidence: IOS_UITEST_DEVICE=<paired phone udid>).
  PROBE="$(xcrun simctl spawn "$UDID" log show --start "$START" --style compact \
    --predicate 'subsystem == "git.s00d.tauri-widgets" AND eventMessage CONTAINS "extension WCSession.isSupported="' 2>/dev/null |
    grep -o 'extension WCSession.isSupported=[a-z]*' | sort -u || true)"
  echo "${PROBE:-extension WCSession probe: no log line}" | tee -a "$LOG"
  [[ -n "$PROBE" ]] || CODE=1
fi
echo "${NAME}: exit $CODE (result bundle $RESULT)"
exit "$CODE"
