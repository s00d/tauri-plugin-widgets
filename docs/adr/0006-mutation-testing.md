# ADR 0006: Mutation testing for every language

Status: Accepted

## Context

The plugin is Rust, TypeScript, Swift and Kotlin. Line coverage said little about whether
tests check results.

## Decision

- Rust: cargo-mutants (`.cargo/mutants.toml`), excluding code that only runs inside a
  Tauri app or on another OS.
- TypeScript: Stryker with vitest on logic with unit tests (`widget-src/resolve.ts`).
- Kotlin: PIT, applied only with `-Ppitest=true` so apps that include the Android module
  never resolve the plugin.
- Swift: Muter on the package (`swift/muter.conf.yml`).
- Local only: no CI job runs a mutator. A mutation run is done by hand after the feature
  work and its model / story tests are finished (`pnpm mutants:rust|js|kotlin|swift`), not
  per PR.
- One mutator at a time, and each one serial: cargo-mutants without `-j` (parallel jobs
  share one target dir and the machine; a timeout under load reads as a caught mutant).
  Test speed is fixed first (dependencies optimized in the dev profile, a debug-info-free
  `mutants` profile).

## Consequences

Surviving mutants are fixed by better tests (a new model case or story step), not by
excluding code. Rendering code is
covered by golden images, not by mutation runs.

A survivor can reach `main` between runs: CI does not gate on mutation scores. The runs are
slow (hundreds of rebuilds) and their timeouts depend on machine load, which a shared CI
runner cannot keep stable.
