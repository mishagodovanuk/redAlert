# 0004. Generate TypeScript types with ts-rs

- **Status:** accepted
- **Date:** 2026-12-29

## Why a decision is needed

The UI and the engine must not drift apart. TypeScript types are therefore generated from the Rust types in `crates/api`.

## Decision

Use `ts-rs` 12. `cargo test` writes the types to `packages/client/src/generated`; they are committed, and CI fails if they are out of date.

All operations go through one call that takes `{ op, ... }` and returns `{ op, data }` or an error code. The desktop app exposes exactly one command, and the CLI takes the same JSON.

## Options considered

- **ts-rs:** stable release, types only, does not know Tauri. Chosen.
- **specta with tauri-specta:** also generates the calling code, and Spacedrive uses specta. Its version 2 is still a release candidate, and generated Tauri calls would tie the contract to one shell.
- **Types written by hand:** they drift.

## Evidence

The same cases in `crates/api/contract-cases.json` pass directly, through the CLI and inside the real desktop window.

## Consequences

- A new shell needs only a transport function.
- One command means Tauri's permissions cannot separate our operations from each other. If a second, less trusted window appears, it needs its own command.
- Progress events are not covered yet. M1 adds them to the same contract.
