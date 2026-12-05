#!/usr/bin/env bash
# The example app on a real iPhone: tests/ios-ui/DeviceUITests (XCUITest through SpringBoard).
# Each step keeps the device state (app installed, widgets placed), so one check can be rerun
# alone:
#
#   IOS_DEVICE=<udid> scripts/sh/ios-device-uitest.sh build          # xcodegen + build-for-testing
#   IOS_DEVICE=<udid> scripts/sh/ios-device-uitest.sh install        # the example .ipa
#   IOS_DEVICE=<udid> scripts/sh/ios-device-uitest.sh run test1Launch [testX ...]
#   IOS_DEVICE=<udid> scripts/sh/ios-device-uitest.sh pull-log       # js-log.txt of the app
#   IOS_DEVICE=<udid> scripts/sh/ios-device-uitest.sh uninstall      # app + test runner
#   IOS_DEVICE=<udid> scripts/sh/ios-device-uitest.sh                # all of it, in order
#
# `run` exports the iphone-* screenshots to target/device/apple and deletes the result bundle
# (XCTest's own full-screen captures hold the owner's Home Screen). Build the app first:
# (cd examples/tauri-plugin-widgets-example && pnpm tauri ios build --export-method debugging).
# Signing: the example project's team (IOS_DEVICE_TEAM overrides), automatic; the device must
# already be in the team's profiles. Log: target/logs/ios-device-uitest.log.
set -euo pipefail

ROOT="$(cd "$(dirname "$0")/../.." && pwd)"
: "${IOS_DEVICE:?IOS_DEVICE=<udid of a paired iPhone>}"
PROJECT_DIR="${ROOT}/tests/ios-ui"
EXAMPLE="${ROOT}/examples/tauri-plugin-widgets-example/src-tauri/gen/apple"
LOG="${ROOT}/target/logs/ios-device-uitest.log"
DERIVED="${ROOT}/target/ios-ui/DerivedData"
RESULT="${ROOT}/target/ios-ui/ExampleDeviceUITests.xcresult"
SHOTS="${ROOT}/target/device/apple"
EXPORT="${ROOT}/target/ios-ui/attachments"
BUNDLE="com.s00d.tauri-plugin-widgets-example"
RUNNER="${BUNDLE}.deviceuitests.xctrunner"
mkdir -p "$(dirname "$LOG")" "$SHOTS"

IOS_DEVICE_TEAM="${IOS_DEVICE_TEAM:-$(sed -n 's/.*DEVELOPMENT_TEAM = "*\([A-Z0-9]*\)"*;.*/\1/p' "${EXAMPLE}/tauri-plugin-widgets-example.xcodeproj/project.pbxproj" | head -1)}"
export IOS_DEVICE_TEAM
XCB=(-project "${PROJECT_DIR}/ActivityUITest.xcodeproj" -scheme ExampleDeviceUITests
  -destination "id=${IOS_DEVICE}" -derivedDataPath "$DERIVED")

build() {
  (cd "$PROJECT_DIR" && xcodegen generate --spec project.yml) >>"$LOG" 2>&1
  xcodebuild build-for-testing "${XCB[@]}" >>"$LOG" 2>&1
  echo "ios-device-uitest: built (team $IOS_DEVICE_TEAM)"
}

install() {
  local ipa
  ipa="$(find "${EXAMPLE}/build" -name '*.ipa' -print -quit)"
  [[ -n "$ipa" ]] || { echo "ios-device-uitest: no .ipa under ${EXAMPLE}/build (build it first)" >&2; exit 1; }
  xcrun devicectl device install app --device "$IOS_DEVICE" "$ipa" >>"$LOG" 2>&1
  echo "ios-device-uitest: installed $ipa"
}

# One xcodebuild for the named test methods, then the screenshots out and the bundle gone.
run() {
  local only=() t code
  for t in "$@"; do only+=("-only-testing:ExampleDeviceUITests/ExampleDeviceUITests/${t}"); done
  rm -rf "$RESULT" "$EXPORT"
  set +e
  xcodebuild test-without-building "${XCB[@]}" -resultBundlePath "$RESULT" "${only[@]}" >>"$LOG" 2>&1
  code=$?
  set -e
  if [[ -d "$RESULT" ]]; then
    xcrun xcresulttool export attachments --path "$RESULT" --output-path "$EXPORT" >>"$LOG" 2>&1
    # manifest.json: per test, exported file name + the attachment's given name.
    python3 -I -c '
import json, shutil, sys, pathlib
src, dst = map(pathlib.Path, sys.argv[1:])
for test in json.loads((src / "manifest.json").read_text()):
    for a in test.get("attachments", []):
        stem = a.get("suggestedHumanReadableName", "").split("_")[0]
        if stem.startswith("iphone-"):
            shutil.copy(src / a["exportedFileName"], dst / f"{stem}.png")
            print("ios-device-uitest:", dst / f"{stem}.png")
' "$EXPORT" "$SHOTS"
    rm -rf "$RESULT" "$EXPORT" "${DERIVED}/Logs"
  fi
  echo "ios-device-uitest: run $* -> exit $code"
  return "$code"
}

pull_log() {
  xcrun devicectl device copy from --device "$IOS_DEVICE" --domain-type appDataContainer \
    --domain-identifier "$BUNDLE" --source "Library/Application Support/${BUNDLE}/js-log.txt" \
    --destination "${SHOTS}/iphone-js-log.txt" >>"$LOG" 2>&1
  echo "ios-device-uitest: ${SHOTS}/iphone-js-log.txt"
}

uninstall() {
  for id in "$BUNDLE" "$RUNNER"; do
    xcrun devicectl device uninstall app --device "$IOS_DEVICE" "$id" >>"$LOG" 2>&1 || true
  done
  echo "ios-device-uitest: uninstalled"
}

case "${1:-all}" in
  build) build ;;
  install) install ;;
  run) shift; run "$@" ;;
  pull-log) pull_log ;;
  uninstall) uninstall ;;
  all)
    trap uninstall EXIT
    build
    install
    code=0
    run test1Launch test3LiveActivityStartUpdateEnd test4ActivityButtonReachesJs || code=$?
    pull_log || true
    exit "$code"
    ;;
  *) echo "usage: $0 [build|install|run <test>...|pull-log|uninstall]" >&2; exit 2 ;;
esac
