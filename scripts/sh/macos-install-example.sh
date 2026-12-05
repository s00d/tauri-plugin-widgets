#!/usr/bin/env bash
# Install a built macOS app into /Applications so WidgetKit and linkd see it.
#
#   scripts/sh/macos-install-example.sh [path/to/widget-example.app]
#
# Default source: the bundle `pnpm build:example macos` leaves in the example's target dir.
# Replaces the installed copy in place (no Trash, no `lsregister -u`: unregistering any copy
# with the same bundle id makes linkd drop the app's App Intents, and every widget / control
# tap then fails with "There is no metadata for WidgetActionIntent"), registers it with
# LaunchServices and waits until linkd has indexed the extension's intents.
set -euo pipefail

ROOT="$(cd "$(dirname "$0")/../.." && pwd)"
SRC="${1:-${ROOT}/examples/tauri-plugin-widgets-example/src-tauri/target/release/bundle/macos/widget-example.app}"
LSREGISTER=/System/Library/Frameworks/CoreServices.framework/Frameworks/LaunchServices.framework/Support/lsregister

[[ -d "$SRC" ]] || { echo "macos-install: no app at $SRC" >&2; exit 1; }
DEST="/Applications/$(basename "$SRC")"
BUNDLE_ID="$(/usr/libexec/PlistBuddy -c 'Print :CFBundleIdentifier' "$SRC/Contents/Info.plist")"

rm -rf "$DEST"
ditto "$SRC" "$DEST"
START="$(date '+%Y-%m-%d %H:%M:%S')"
"$LSREGISTER" -f "$DEST"

for _ in $(seq 1 30); do
  if /usr/bin/log show --start "$START" --style compact \
      --predicate "process == \"linkd\" AND eventMessage CONTAINS \"Found static metadata file\" AND eventMessage CONTAINS \"$DEST\"" \
      2>/dev/null | grep -q "extract.actionsdata"; then
    echo "macos-install: $DEST installed, linkd indexed $BUNDLE_ID"
    exit 0
  fi
  sleep 1
done
echo "macos-install: linkd has not indexed $BUNDLE_ID yet; check: log show --last 2m --predicate 'process == \"linkd\"' | grep $BUNDLE_ID" >&2
exit 1
