# 0005. Claims decide what a case shows

- **Status:** accepted
- **Date:** 2026-12-29

## Why a decision is needed

Several sources can say the same thing, sources can disagree, and every step must be reversible. Undoing one lookup must not remove what another lookup also found.

## Decision

- Store statements (claims), each with its source, time and confidence. Whether an entity or link is visible is worked out from them when reading, never stored.
- Undoing a lookup marks its run as withdrawn. Its claims stop counting and nothing is deleted. Redo removes the mark.
- A deletion by the user is a separate mark and wins over every claim, so a new lookup does not bring the entity back.
- A merge is a note that is followed only when reading. Neither record changes.
- User actions are recorded as data steps on a fixed list of tables and columns, never as SQL, because a case file can come from a stranger.

## Options considered

- **Delete and restore rows:** simple until two lookups share a result, then undo must guess who owned it.
- **Store a visible flag:** faster to read, but it can disagree with the claims.
- **Full event sourcing:** exact history, but every read needs a rebuilt copy. Too much for a desktop app.

## Evidence

Random sequences of actions, undone and redone completely, always give back the same case (`crates/store/tests/case.rs`). With 10,000 entities and 20,000 links on one Windows PC, release build: open and check 90 ms, read everything 64 ms, one entity 1 ms, search 12 ms, slowest batch of 50 while saving 50 ms, undo the whole lookup 80 ms.

## Consequences

- Reading a list goes through the claims of all of it. If cases far above 10,000 entities become common, a stored summary may be needed.
- A withdrawn lookup still takes space in the file, and its data is still in there. Complete deletion needs its own operation (M2).
- What follows from a statement, such as the domain of an email address, never counts as a second source.