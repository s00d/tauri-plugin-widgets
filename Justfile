# Reproducible visual stand — local hosts + case-driven goldens.

repo := justfile_directory()

android-up:
    bash {{repo}}/scripts/sh/android-up.sh

ios-up:
    bash {{repo}}/scripts/sh/ios-up.sh

# Level-1 geometry (Robolectric / Playwright tree) — unchanged bulk update OK.
test-geometry:
    pnpm test:geometry

test-desktop-geometry:
    pnpm test:desktop

# Level-2 visual (declarative cases → golden PNG).
test-desktop-visual:
    pnpm test:visual:desktop

test-android-visual:
    cd {{repo}}/android && ./gradlew :connectedDebugAndroidTest \
      -Pandroid.testInstrumentationRunnerArguments.class=git.s00d.widgets.WidgetRenderTest

# One case: AppWidgetHost → out/android/<case>.actual.png (+ assert vs golden).
# GOLDEN_RECORD=1 to rewrite tests/golden/android/<case>.png
shot-android case:
    bash {{repo}}/scripts/sh/android-shot.sh {{case}}

test-ios-visual:
    cd {{repo}}/swift && bash {{repo}}/scripts/sh/require-tests.sh swift test --filter CorpusRender/testIosCases

# One case: SwiftUI ImageRenderer → out/ios/<case>.actual.png (+ assert vs golden).
# GOLDEN_RECORD=1 to rewrite tests/golden/ios/<case>.png. No Simulator required.
shot-ios case:
    bash {{repo}}/scripts/sh/ios-shot.sh {{case}}

# Level A — macOS AppKit DynamicElementView (no sim, seconds).
test-macos-visual:
    cd {{repo}}/swift && bash {{repo}}/scripts/sh/require-tests.sh swift test --filter CorpusRender/testMacCases

# One case: AppKit NSHostingView → out/macos/<case>.actual.png (+ assert vs golden).
# GOLDEN_RECORD=1 to rewrite tests/golden/macos/<case>.png
shot-macos case:
    bash {{repo}}/scripts/sh/macos-shot.sh {{case}}

# Watch accessory families on a watchOS Simulator (tests/ios-ui WatchRenderTests) vs
# tests/golden/watchos/accessory.<kind>.png; actuals in out/watchos/.
test-watch-visual:
    bash {{repo}}/scripts/sh/watch-render.sh

# Level C1 — Rust + Swift transports (config driver + file IO).
test-macos-transports:
    bash {{repo}}/scripts/sh/require-tests.sh cargo test --all-features --test it story_transports:: -- --nocapture
    bash {{repo}}/scripts/sh/require-tests.sh cargo test --all-features --test it story_plugin_config:: -- --nocapture
    cd {{repo}}/swift && bash {{repo}}/scripts/sh/require-tests.sh swift test --filter StoryTransport

# Level C2 — init-macos → build .appex → entitlements → embed into stub .app.
test-macos-pipeline:
    bash {{repo}}/tests/macos/pipeline.sh

audit-sheets:
    pnpm audit:sheets

# Record exactly one case (required).
record-desktop case:
    CASE={{case}} GOLDEN_RECORD=1 pnpm test:visual:desktop

record-android case:
    GOLDEN_RECORD=1 bash {{repo}}/scripts/sh/android-shot.sh {{case}}

record-ios case:
    GOLDEN_RECORD=1 bash {{repo}}/scripts/sh/ios-shot.sh {{case}}

record-macos case:
    GOLDEN_RECORD=1 bash {{repo}}/scripts/sh/macos-shot.sh {{case}}

record-watch case:
    CASE={{case}} GOLDEN_RECORD=1 bash {{repo}}/scripts/sh/watch-render.sh

# ─── Windows / UTM (optional remote node) ───────────────────────────────────

# Build the UTM Windows 11 Arm64 VM unattended (msdl ISO, SSH, .NET 8) / delete it with its ISOs.
win-vm-create:
    bash {{repo}}/scripts/sh/win-vm.sh create

win-vm-destroy:
    bash {{repo}}/scripts/sh/win-vm.sh destroy

# UTM macOS guest for native widget / Notification Centre checks: create, setup, install, destroy.
mac-vm action *args:
    bash {{repo}}/scripts/sh/mac-vm.sh {{action}} {{args}}

# Interactive device pass in the macOS guest (VNC + ssh): presets | tasks-tap | calc-closed | ticking | controls | island | dock | lifecycle | all
mac-device check:
    bash {{repo}}/scripts/sh/mac-device-pass.sh {{check}}

# UTM Ubuntu 24.04 guest (GNOME Wayland / Xorg, KDE Plasma): create | setup | session <s> | install | ssh | vnc | destroy
linux-vm action *args:
    bash {{repo}}/scripts/sh/linux-vm.sh {{action}} {{args}}

# Device pass in the Linux guest (VNC + ssh), one log per check: session gnome-wayland|gnome-xorg|kde, check (see the script)
linux-device session check:
    bash {{repo}}/scripts/sh/linux-device.sh {{session}} {{check}}

win-up:
    bash {{repo}}/scripts/sh/win-up.sh

win-sync:
    bash {{repo}}/scripts/win/sync.sh

win-bootstrap:
    bash {{repo}}/scripts/sh/win-bootstrap.sh

# Interactive device pass in the Windows VM: build | install | pass | ui <x.ps1> [args] | fetch | clean | down
win-device action *args:
    bash {{repo}}/scripts/sh/win-device.sh {{action}} {{args}}

# Adaptive Card transpile tests on the Mac host (no VM required).
test-windows-adaptive:
    bash {{repo}}/scripts/sh/require-tests.sh cargo test --all-features --test it corpus_adaptive_card:: -- --nocapture

# Remote smoke via ssh utm-win (after win-up + win-sync).
test-windows-remote:
    bash {{repo}}/scripts/sh/win-up.sh
    bash {{repo}}/scripts/win/sync.sh
    ssh utm-win 'powershell -NoProfile -ExecutionPolicy Bypass -File C:\work\shot.ps1'

check-windows-xwin:
    rustup target add x86_64-pc-windows-msvc
    cargo xwin check --target x86_64-pc-windows-msvc --lib

build-windows-example-xwin:
    rustup target add x86_64-pc-windows-msvc
    cd {{repo}}/examples/tauri-plugin-widgets-example/src-tauri && cargo xwin build --target x86_64-pc-windows-msvc

record-windows case:
    bash {{repo}}/scripts/sh/win-up.sh
    ADAPTIVE_OUT=out/adaptive FEATURES=rasterize bash {{repo}}/scripts/sh/gen-adaptive-snapshots.sh
    bash {{repo}}/scripts/win/sync.sh
    ssh utm-win "powershell -NoProfile -ExecutionPolicy Bypass -File C:\\work\\shot.ps1 -Mode visual -Case {{case}} -Record"
    mkdir -p {{repo}}/tests/golden/windows
    scp "utm-win:C:/work/tauri-plugin-widgets/out/windows/{{case}}.png" "{{repo}}/tests/golden/windows/{{case}}.png" || \
      scp "utm-win:C:/work/tauri-plugin-widgets/tests/golden/windows/{{case}}.png" "{{repo}}/tests/golden/windows/{{case}}.png"

# Dump Adaptive Card JSON snapshots (transpile). PNG goldens: record-windows via PreviewHost.
record-adaptive-snapshots:
    pnpm -C {{repo}}/scripts cli gen-adaptive-snapshots

# Alias kept for muscle memory — dumps AC JSON only (no fake Mac SVG PNGs).
record-windows-all:
    @echo "PNG goldens come from PreviewHost (just record-windows <case>). Dumping AC JSON…"
    pnpm -C {{repo}}/scripts cli gen-adaptive-snapshots

test-windows-visual:
    bash {{repo}}/scripts/sh/win-up.sh
    ADAPTIVE_OUT=out/adaptive FEATURES=rasterize bash {{repo}}/scripts/sh/gen-adaptive-snapshots.sh
    bash {{repo}}/scripts/win/sync.sh
    ssh utm-win 'powershell -NoProfile -ExecutionPolicy Bypass -File C:\work\shot.ps1 -Mode visual'

win-pack:
    bash {{repo}}/scripts/sh/win-pack.sh

win-sideload:
    bash {{repo}}/scripts/sh/win-sideload.sh

# ─── Linux / Docker (native arm64; X11 xprop + optional Wayland layer-shell) ─

linux-up:
    bash {{repo}}/scripts/sh/linux-up.sh

linux-up-wl:
    bash {{repo}}/scripts/sh/linux-up-wl.sh

linux-down:
    -docker rm -f wshot wshot-wl

# Property gate (xprop) — one-shot container (does not use wshot watch probe).
test-linux-x11:
    #!/usr/bin/env bash
    set -euo pipefail
    ROOT="{{repo}}"
    IMAGE="${WSHOT_IMAGE:-widgets-linux}"
    if ! docker image inspect "$IMAGE" >/dev/null 2>&1; then
      docker build -t "$IMAGE" "$ROOT/tests/linux"
    fi
    docker volume create widgets-cargo >/dev/null 2>&1 || true
    docker run --rm \
      -v "$ROOT:/work" \
      -v widgets-cargo:/root/.cargo/registry \
      -v widgets-cargo-git:/root/.cargo/git \
      "$IMAGE" bash tests/linux/run-x11.sh

test-linux-wayland:
    #!/usr/bin/env bash
    set -euo pipefail
    ROOT="{{repo}}"
    IMAGE="${WSHOT_IMAGE:-widgets-linux}"
    if ! docker image inspect "$IMAGE" >/dev/null 2>&1; then
      docker build -t "$IMAGE" "$ROOT/tests/linux"
    fi
    docker volume create widgets-cargo >/dev/null 2>&1 || true
    docker run --rm \
      -v "$ROOT:/work" \
      -v widgets-cargo:/root/.cargo/registry \
      -v widgets-cargo-git:/root/.cargo/git \
      "$IMAGE" bash tests/linux/run-wayland.sh

test-linux-fallback:
    #!/usr/bin/env bash
    set -euo pipefail
    ROOT="{{repo}}"
    IMAGE="${WSHOT_IMAGE:-widgets-linux}"
    if ! docker image inspect "$IMAGE" >/dev/null 2>&1; then
      docker build -t "$IMAGE" "$ROOT/tests/linux"
    fi
    docker volume create widgets-cargo >/dev/null 2>&1 || true
    docker run --rm \
      -v "$ROOT:/work" \
      -v widgets-cargo:/root/.cargo/registry \
      -v widgets-cargo-git:/root/.cargo/git \
      "$IMAGE" bash tests/linux/run-wayland-fallback.sh

shot-linux FX SIZE="small":
    bash {{repo}}/scripts/sh/shot-linux.sh {{FX}} {{SIZE}}

# Copy triage capture into golden corpus (explicit).
record-linux case:
    #!/usr/bin/env bash
    set -euo pipefail
    CASE={{case}}
    SIZE="$(jq -r '.size // "small"' "{{repo}}/tests/cases/${CASE}.json" 2>/dev/null || echo small)"
    FX="$(jq -r '.fixture // empty' "{{repo}}/tests/cases/${CASE}.json" 2>/dev/null || true)"
    bash {{repo}}/scripts/sh/linux-up.sh
    if [[ -n "$FX" ]]; then
      bash {{repo}}/scripts/sh/shot-linux.sh "$CASE" "$SIZE"
    else
      bash {{repo}}/scripts/sh/shot-linux.sh "$CASE" "$SIZE"
    fi
    mkdir -p "{{repo}}/tests/golden/linux"
    SRC="{{repo}}/out/linux/${CASE}-${SIZE}.png"
    [[ -f "$SRC" ]] || { echo "record-linux: expected PNG missing: $SRC"; exit 1; }
    cp "$SRC" "{{repo}}/tests/golden/linux/${CASE}.png"
    echo "record-linux: tests/golden/linux/${CASE}.png"

hosts:
    #!/usr/bin/env bash
    set -euo pipefail
    xcrun simctl list devices booted 2>/dev/null | grep -q Booted && echo "ios     ok" || echo "ios     DOWN"
    adb devices 2>/dev/null | grep -q emulator && echo "android ok" || echo "android DOWN"
    docker ps -q -f name=^/wshot$ | grep -q . && echo "linux   ok" || echo "linux   DOWN"
    docker ps -q -f name=^/wshot-wl$ | grep -q . && echo "linux-wl ok" || echo "linux-wl DOWN"
    ssh -o ConnectTimeout=2 -o BatchMode=yes utm-win exit 2>/dev/null && echo "windows ok" || echo "windows DOWN"
    pgrep -f widget-probe >/dev/null 2>&1 && echo "desktop ok" || echo "desktop DOWN"


# ─── Mutation testing (run one at a time; see docs/content/5.contributing/7.mutation-testing.md) ──

mutants-rust:
    cargo mutants

mutants-js:
    pnpm mutants:js

mutants-kotlin:
    pnpm mutants:kotlin

mutants-swift:
    pnpm mutants:swift
