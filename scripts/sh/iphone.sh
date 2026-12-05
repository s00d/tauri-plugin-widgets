#!/usr/bin/env bash
# One manual step on a real iPhone through the prebuilt RemoteControl.testStep XCUITest:
#
#   IOS_DEVICE=<udid> scripts/sh/iphone.sh tap 120 540
#   IOS_DEVICE=<udid> scripts/sh/iphone.sh longpress 220 400 1.5 | swipe 10 500 400 500
#   IOS_DEVICE=<udid> scripts/sh/iphone.sh press home | type hello | screenshot
#   IOS_DEVICE=<udid> scripts/sh/iphone.sh launch app | activate app | terminate app
#   IOS_DEVICE=<udid> scripts/sh/iphone.sh "tap 87 637; tap 87 740; press home"   # one run
#
# Prints the screenshot path (target/device/apple/iphone-NNN.png) and the app's new
# `Action:` / `Quick action:` log lines (js-log.txt in its container). Build the runner first:
# scripts/sh/ios-device-uitest.sh build. IPHONE_SETTLE=<sec> before the screenshot (default 1).
set -euo pipefail

ROOT="$(cd "$(dirname "$0")/../.." && pwd)"
: "${IOS_DEVICE:?IOS_DEVICE=<udid of a paired iPhone>}"
[[ $# -gt 0 ]] || { echo "usage: $0 <command> [args]" >&2; exit 2; }
LOG="${ROOT}/target/logs/iphone-steps.log"
DERIVED="${ROOT}/target/ios-ui/DerivedData"
RESULT="${ROOT}/target/ios-ui/RemoteControl.xcresult"
EXPORT="${ROOT}/target/ios-ui/step-attachments"
SHOTS="${ROOT}/target/device/apple"
BUNDLE="com.s00d.tauri-plugin-widgets-example"
mkdir -p "$(dirname "$LOG")" "$SHOTS"

COUNTER="${SHOTS}/.iphone-step"
N=$(cat "$COUNTER" 2>/dev/null || echo 99)

rm -rf "$RESULT" "$EXPORT"
echo "== after step $N: $*" >>"$LOG"
set +e
# Hard limit (IPHONE_TIMEOUT, default 120 s): a stuck run is killed, not waited on.
TEST_RUNNER_IPHONE_CMD="$*" TEST_RUNNER_IPHONE_SETTLE="${IPHONE_SETTLE:-1}" \
  perl -e 'alarm shift; exec @ARGV or die' "${IPHONE_TIMEOUT:-120}" xcodebuild test-without-building \
  -project "${ROOT}/tests/ios-ui/ActivityUITest.xcodeproj" -scheme ExampleDeviceUITests \
  -destination "id=${IOS_DEVICE}" -derivedDataPath "$DERIVED" -resultBundlePath "$RESULT" \
  -only-testing:ExampleDeviceUITests/RemoteControl/testStep >>"$LOG" 2>&1
CODE=$?
set -e
if [[ -d "$RESULT" ]]; then
  xcrun xcresulttool export attachments --path "$RESULT" --output-path "$EXPORT" >>"$LOG" 2>&1
  # One screenshot per command, in command order, numbered on from the last step.
  for F in $(python3 -I -c '
import json, sys, pathlib
shots = []
for t in json.loads((pathlib.Path(sys.argv[1]) / "manifest.json").read_text()):
    for a in t.get("attachments", []):
        name = a.get("suggestedHumanReadableName", "")
        if name.startswith("iphone-step"):
            shots.append((name, a["exportedFileName"]))
print("\n".join(f for _, f in sorted(shots)))
' "$EXPORT"); do
    N=$(( N + 1 ))
    SHOT="${SHOTS}/iphone-$(printf '%03d' "$N").png"
    cp "${EXPORT}/${F}" "$SHOT" && echo "shot: $SHOT"
  done
  echo "$N" >"$COUNTER"
  rm -rf "$RESULT" "$EXPORT" "${DERIVED}/Logs"
fi
[[ $CODE -eq 0 ]] || echo "xcodebuild exit $CODE (log $LOG)"

# The app's JS log: only the lines that are new since the last step.
JS="${SHOTS}/iphone-js-log.txt"
if xcrun devicectl device copy from --device "$IOS_DEVICE" --domain-type appDataContainer \
  --domain-identifier "$BUNDLE" --source "Library/Application Support/${BUNDLE}/js-log.txt" \
  --destination "${JS}.new" >>"$LOG" 2>&1; then
  OLD=0
  [[ -f "$JS" ]] && OLD=$(wc -l <"$JS")
  tail -n +"$(( OLD + 1 ))" "${JS}.new" | grep -E "Action:|Quick action:|Refresh|Reload|\[ERR\]|\] \[" || true
  mv "${JS}.new" "$JS"
fi
