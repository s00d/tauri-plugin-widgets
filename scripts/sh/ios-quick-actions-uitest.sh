#!/usr/bin/env bash
# Home Screen quick-action UI test on an iOS Simulator: tests/ios-ui QuickHost (a tao-shaped
# scene delegate + ios/Sources/QuickActions.swift hooks) and an XCUITest that long-presses its
# icon in SpringBoard, cold then warm. Same runner and options as ios-activity-uitest.sh
# (IOS_UITEST_DEVICE). Full log: target/logs/ios-quick-actions-uitest.log.
set -euo pipefail
IOS_UITEST_SCHEME=QuickHostUITests IOS_UITEST_NAME=ios-quick-actions-uitest \
  exec "$(dirname "$0")/ios-activity-uitest.sh"
