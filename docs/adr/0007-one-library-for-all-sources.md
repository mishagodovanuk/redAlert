# 0007. One library for all sources, defaults included

- **Status:** accepted
- **Date:** 2026-12-29

## Why a decision is needed

Default sources and the user's own must be equal: same fields, same editor, same actions. Defaults must also be able to come back after they were deleted, without returning by themselves.

## Decision

- Sources live in one SQLite file, apart from cases. A default is copied into it on the first start and is an ordinary row from then on. No column in the source tells it apart.
- The defaults are YAML files in `sources/`, built into the program. A separate list remembers which ones were handed out, so a deleted one stays deleted until the user asks for it.
- Every save is a new revision of the whole record. An edit names the revision it started from and is refused if there is a newer one.
- A record is checked as a whole. The answer lists every flaw with its field, not only the first one.
- The library is checked again before each run, because the file can be edited by hand.

## Options considered

- **Defaults as read-only files with the user's changes on top:** easier to update, but defaults would behave differently and could not really be deleted.
- **YAML files as the storage:** easy to read, but no revisions, no safe parallel writes and slow with thousands of sources. YAML stays the format for sharing.

## Evidence

`apps/cli/tests/sources.rs` runs a default and its copy through every action and compares the results. `crates/library` checks with random records that writing and reading YAML loses nothing.

## Consequences

- Updating defaults (M2) must compare revisions to leave edited ones alone.
- A revision that a case refers to is gone after the source is deleted for good. The case keeps the name and the raw replies.
