#!/usr/bin/env bash
# Watch render tests on a watchOS Simulator: tests/ios-ui WatchRenderTests (hosted by
# WatchHost, next to the WatchExtension widget) — the four watch accessory families resolved
# and rendered on real watchOS WidgetKit types, compared with tests/golden/watchos/*.png.
#
#   scripts/sh/watch-render.sh                                   # first available Apple Watch simulator
#   WATCH_DEVICE="Apple Watch Ultra 4 (49mm)" scripts/sh/watch-render.sh   # name or UDID
#   GOLDEN_RECORD=1 [CASE=accessory.corner] scripts/sh/watch-render.sh     # (re)write goldens
#
# Needs Xcode and xcodegen (brew install xcodegen). Boots the simulator headless with
# `xcrun simctl` when it is not booted and shuts it down again afterwards; a simulator that
# was already booted is left running. Full log: target/logs/watch-render.log.
set -euo pipefail

ROOT="$(cd "$(dirname "$0")/../.." && pwd)"
PROJECT_DIR="${ROOT}/tests/ios-ui"
LOG_DIR="${ROOT}/target/logs"
NAME="watch-render"
SCHEME="WatchRenderTests"
LOG="${LOG_DIR}/${NAME}.log"
DERIVED="${ROOT}/target/ios-ui/DerivedData"
RESULT="${ROOT}/target/ios-ui/${SCHEME}.xcresult"

for tool in xcodegen xcodebuild xcrun; do
  command -v "$tool" >/dev/null 2>&1 || { echo "${NAME}: $tool not found (xcodegen: brew install xcodegen)" >&2; exit 1; }
done

WANT="${WATCH_DEVICE:-}"
UDID="$(
  xcrun simctl list devices available -j | WANT="$WANT" python3 -c '
import json, os, sys
want = os.environ["WANT"]
devs = [d for rt, ds in json.load(sys.stdin)["devices"].items() if "watchOS" in rt for d in ds]
pick = [d for d in devs if want in (d["udid"], d["name"])] if want else [d for d in devs if d["name"].startswith("Apple Watch")]
pick.sort(key=lambda d: d["state"] != "Booted")  # prefer one that is already up
print(pick[0]["udid"] if pick else "")
'
)"
if [[ -z "$UDID" ]]; then
  echo "${NAME}: no watchOS simulator matches '${WANT:-Apple Watch*}' (xcrun simctl list devices available)" >&2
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

# xcodebuild hands TEST_RUNNER_<X> to the test process as <X>.
if [[ -n "${GOLDEN_RECORD:-}" ]]; then export TEST_RUNNER_GOLDEN_RECORD="$GOLDEN_RECORD"; fi
if [[ -n "${CASE:-}" ]]; then export TEST_RUNNER_CASE="$CASE"; fi

mkdir -p "$LOG_DIR" "$(dirname "$RESULT")"
rm -rf "$RESULT"
(cd "$PROJECT_DIR" && xcodegen generate --spec project.yml) >"$LOG" 2>&1

echo "${NAME}: simulator $UDID, log $LOG"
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
echo "${NAME}: exit $CODE (result bundle $RESULT)"
exit "$CODE"
