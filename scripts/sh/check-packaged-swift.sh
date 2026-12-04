#!/usr/bin/env bash
# The Swift packages as users get them: ios/ from the crates.io package (`cargo package
# --list`), swift/ from the npm tarball (`npm pack --dry-run`). Each is copied alone into
# target/packaged-swift and must load in SwiftPM (`swift package describe`), so a manifest
# that names a folder the package excludes (Tests/) fails here, not in a user's build.
set -euo pipefail

root="$(cd "$(dirname "$0")/../.." && pwd)"
out="$root/target/packaged-swift"
rm -rf "$out"
mkdir -p "$out/crate" "$out/npm"
cd "$root"

copy_list() { # <dest> : copy the newline-separated paths on stdin from the checkout
  while IFS= read -r f; do
    [[ -n "$f" ]] || continue
    mkdir -p "$1/$(dirname "$f")"
    cp "$f" "$1/$f"
  done
}

cargo package --list --allow-dirty | grep -E '^(ios|\.tauri)/' | copy_list "$out/crate"
npm pack --dry-run --json --ignore-scripts \
  | node -e 'for (const f of Object.values(JSON.parse(require("fs").readFileSync(0, "utf8")))[0].files) if (f.path.startsWith("swift/")) console.log(f.path)' \
  | copy_list "$out/npm"

for pkg in "$out/crate/ios" "$out/npm/swift"; do
  [[ -f "$pkg/Package.swift" ]] || { echo "::error::$pkg/Package.swift is not in the package"; exit 1; }
  echo "== swift package describe: ${pkg#"$out"/}"
  (cd "$pkg" && swift package describe >/dev/null)
done
echo "packaged Swift packages load"
