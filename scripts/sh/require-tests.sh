#!/usr/bin/env bash
# Runs a test command that selects tests by name and fails when the filter matched none.
# A renamed or moved test must not turn a step into a silent "0 tests, ok".
#   bash scripts/sh/require-tests.sh cargo test --all-features --test it corpus_capabilities::
#   bash scripts/sh/require-tests.sh swift test --filter StoryTransport   (from swift/)
# Counts: cargo / libtest "running N tests", XCTest "Executed N tests". At least one N > 0.
set -euo pipefail
out="$("$@" 2>&1 | tee /dev/stderr)"
if ! grep -Eq '^running [1-9][0-9]* tests?$|Executed [1-9][0-9]* tests?' <<<"$out"; then
  echo "::error::no test matched: $*" >&2
  exit 1
fi
