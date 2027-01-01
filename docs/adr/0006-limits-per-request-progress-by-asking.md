# 0006. Limits apply to requests, and shells ask for progress

- **Status:** accepted
- **Date:** 2026-12-29

## Why a decision is needed

One lookup can need several requests, and providers count requests, not lookups. Progress must reach the desktop window, the command line and a later server in the same way.

## Decision

- A source runner makes every request through one function of the engine, `Context::fetch`. Rate limits, the limit of 16 requests at once, the time limit, retries, kept replies and cancelling live only there.
- A request is counted when it leaves, not when it is planned. Editing a source keeps the count.
- If a source would need more than two minutes of waiting, the lookup ends as "rate limited" instead of sitting in the queue.
- A shell follows jobs with the ordinary operation `job.list`: it names the last version it saw and may wait up to 30 seconds for a change. The answer holds the whole state of each changed job.

## Options considered

- **Limits per lookup:** simpler, but a source with five chained requests would send five times its limit.
- **Events pushed to the window:** needs a second channel with its own permissions, and each shell would need its own version. A slow window would also make a queue grow. With whole states, missing one loses nothing.
- **Retrying the whole lookup:** repeats requests that worked.

## Evidence

`crates/store/tests/runs.rs`: 17 tests with simulated time and real case files, among them requests over an edited limit, a wait asked for by the source, a stand-in source, and closing a case while lookups run on several threads.

## Consequences

- Every new kind of source gets this behaviour without its own code, and must not open connections any other way.
- Daily limits are counted only while the program runs, until M2 saves them. Since [0011](0011-the-library-remembers-recent-requests.md) they are saved.
- Results are saved per reply in groups of 50. The planned timer of 100 ms is not needed, because nothing is held back.
