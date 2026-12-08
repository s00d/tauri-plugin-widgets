# ADR 0016: Mutation testing runs locally, one serial mutator at a time

Status: Accepted (2026-12-08). Supersedes [0006](0006-mutation-testing.md).

## Context

ADR 0006 chose a mutator per language and had CI run cargo-mutants on the lines a PR
changes. The runs are slow (hundreds of rebuilds), and their timeouts depend on machine
load: on a shared CI runner, or with parallel jobs sharing one target dir, a timeout under
load reads as a caught mutant, so the score was not stable.

## Decision

- The tools of 0006 stay: cargo-mutants (`.cargo/mutants.toml`, code that only runs inside a
  Tauri app or on another OS excluded), Stryker with vitest (`widget-src/resolve.ts`), PIT
  (only with `-Ppitest=true`, so apps that include the Android module never resolve the
  plugin), Muter (`swift/muter.conf.yml`).
- Local only: no CI job runs a mutator. A mutation run is done by hand after the feature
  work and its model / story tests are finished (`pnpm mutants:rust|js|kotlin|swift`), not
  per PR.
- One mutator at a time, and each one serial: cargo-mutants without `-j`. Test speed is
  fixed first (dependencies optimized in the dev profile, a debug-info-free `mutants`
  profile).

## Consequences

Surviving mutants are fixed by better tests (a new model case or story step), not by
excluding code. Rendering code is covered by golden images, not by mutation runs.

A survivor can reach `main` between runs: CI does not gate on mutation scores.
