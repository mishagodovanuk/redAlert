# 0011. The library remembers recent requests

- **Status:** accepted
- **Date:** 2026-12-29

## Why a decision is needed

Hourly and daily limits were counted only while the program ran (ADR 0006). Closing the app, or running one command after another in the command line, started every count again. A provider that asked us to wait an hour was asked again at once.

## Decision

- The library file keeps, for each source, when recent requests left and until when the source wants to be left alone. It does not say what was looked up.
- All limits use the same list, not only the daily one. No more times are kept than the largest limit of the source needs, and none older than 24 hours.
- A request is saved before it leaves. Ending the program at a bad moment can count one request too many, never one too few.
- While the program runs, time is measured with a clock that cannot be changed. The time of day is used only across a restart. A saved time in the future comes from a wrong clock and is corrected once, so a source is never blocked for longer than a day.
- If the library cannot be written, lookups go on, and the limits hold until the program ends.

## Options considered

- **The cache file:** it may be deleted at any time, and the counts with it.
- **Counters per day:** smaller, but our limits are "in any 24 hours", which a counter cannot tell.

## Evidence

`limits_and_pauses_hold_after_a_restart` in `apps/cli/tests/sources.rs`, and tests for wrong clocks and old times in `crates/engine/src/run/gate.rs` and `crates/library/src/lib.rs`.

## Consequences

- The library has version 3. An older one is upgraded when opened, after a copy is made.
- Each request costs one small write to the library.
- Two programs that use one library at the same moment do not see each other's new requests until they start again.
- Setting the clock forward by a day makes the app forget the counts.
- Deleting a source for good deletes its counts.
