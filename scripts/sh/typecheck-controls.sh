#!/usr/bin/env bash
# Type-check what `tauri-widgets controls` generates (the CLI goldens in
# tests/cli/fixtures/controls) against the TauriWidgets module, at the package's deployment
# targets: iOS 17 (Simulator SDK, with TauriOpenAppIntent.swift) and macOS 14.
#
#   scripts/sh/typecheck-controls.sh [generated.swift…]
#
# Extra arguments (e.g. an app's own TauriControls.generated.swift) are type-checked the same way,
# one file per run, on both platforms. `ios=a.swift,b.swift` / `macos=…` type-checks those files
# together on that platform only (an extension's @main WidgetBundle with its generated file).
#
# Needs Xcode. Modules and the full log: target/typecheck-controls, target/logs/typecheck-controls.log.
set -euo pipefail

ROOT="$(cd "$(dirname "$0")/../.." && pwd)"
OUT="${ROOT}/target/typecheck-controls"
LOG_DIR="${ROOT}/target/logs"
LOG="${LOG_DIR}/typecheck-controls.log"
GOLDEN="${ROOT}/tests/cli/fixtures/controls"
mkdir -p "$OUT" "$LOG_DIR"
: >"$LOG"

SOURCES=()
while IFS= read -r f; do SOURCES+=("$f"); done < <(find "${ROOT}/swift/Sources/TauriWidgets" -name '*.swift' | sort)

# Each step ends the check on failure: it runs under `check … || status=1`, where `set -e` is off.
check() { # <name> <sdk> <target triple> <generated files…>
  local name="$1" sdk="$2" triple="$3"
  shift 3
  local sdk_path mod="${OUT}/${name}"
  sdk_path="$(xcrun --sdk "$sdk" --show-sdk-path)" || return 1
  # A module left by an earlier run must not stand in for one that failed to build.
  rm -rf "$mod" && mkdir -p "$mod" || return 1
  echo "== ${name}: TauriWidgets module (${triple})" | tee -a "$LOG"
  xcrun --sdk "$sdk" swiftc -emit-module -module-name TauriWidgets -parse-as-library \
    -target "$triple" -sdk "$sdk_path" -emit-module-path "${mod}/TauriWidgets.swiftmodule" \
    "${SOURCES[@]}" >>"$LOG" 2>&1 || return 1
  echo "== ${name}: typecheck $*" | tee -a "$LOG"
  xcrun --sdk "$sdk" swiftc -typecheck -parse-as-library -target "$triple" -sdk "$sdk_path" -I "$mod" "$@" >>"$LOG" 2>&1 || return 1
}

status=0
check ios iphonesimulator arm64-apple-ios17.0-simulator \
  "${GOLDEN}/TauriControls.generated.swift" "${GOLDEN}/TauriOpenAppIntent.swift" || status=1
check macos macosx arm64-apple-macos14.0 "${GOLDEN}/TauriControls.generated.swift" || status=1
for f in "$@"; do
  case "$f" in
    ios=* | macos=*)
      IFS=, read -r -a files <<<"${f#*=}"
      if [[ "$f" == ios=* ]]; then
        check ios iphonesimulator arm64-apple-ios17.0-simulator "${files[@]}" || status=1
      else
        check macos macosx arm64-apple-macos14.0 "${files[@]}" || status=1
      fi
      ;;
    *)
      check ios iphonesimulator arm64-apple-ios17.0-simulator "$f" || status=1
      check macos macosx arm64-apple-macos14.0 "$f" || status=1
      ;;
  esac
done

if [[ $status -ne 0 ]]; then
  echo "typecheck-controls: FAILED, see ${LOG}" >&2
  exit 1
fi
echo "typecheck-controls: ok (${LOG})"
