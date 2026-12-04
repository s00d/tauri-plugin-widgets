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
set -euo pipefail

ROOT="$(cd "$(dirname "$0")/../.." && pwd)"
PROJECT_DIR="${ROOT}/tests/ios-ui"
LOG_DIR="${ROOT}/target/logs"
LOG="${LOG_DIR}/ios-activity-uitest.log"
DERIVED="${ROOT}/target/ios-ui/DerivedData"
RESULT="${ROOT}/target/ios-ui/ActivityUITest.xcresult"

for tool in xcodegen xcodebuild xcrun; do
  command -v "$tool" >/dev/null 2>&1 || { echo "ios-activity-uitest: $tool not found (xcodegen: brew install xcodegen)" >&2; exit 1; }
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
  echo "ios-activity-uitest: no iOS simulator matches '${WANT:-iPhone*}' (xcrun simctl list devices available)" >&2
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

echo "ios-activity-uitest: simulator $UDID, log $LOG"
set +e
xcodebuild test \
  -project "${PROJECT_DIR}/ActivityUITest.xcodeproj" \
  -scheme ActivityHostUITests \
  -destination "id=${UDID}" \
  -derivedDataPath "$DERIVED" \
  -resultBundlePath "$RESULT" \
  >>"$LOG" 2>&1
CODE=$?
set -e

grep -E "Test Case .*(passed|failed)|error:|\*\* TEST" "$LOG" || true
echo "ios-activity-uitest: exit $CODE (result bundle $RESULT)"
exit "$CODE"
