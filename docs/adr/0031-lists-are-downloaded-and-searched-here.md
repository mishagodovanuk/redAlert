# 0031. Lists are downloaded whole and searched on this computer

- **Status:** accepted
- **Date:** 2026-12-30

## Why a decision is needed

Sanctions lists are published as files. Search pages for them exist, but each search tells somebody whom you are looking into. The files are large, up to about 33 MB today, and change at any time. A list that is broken, empty or old must never look like "this person is on no list".

## Decision

- **A new kind of source, "Downloaded list".** Address, format, where the entries are, which fields hold names, birth dates and countries, limits and refresh time are all in the record. Defaults and the user's own lists are the same.
- **The address is fixed.** A record with a placeholder in it is refused, so what you look up cannot leave the computer.
- **One file apart from cases and sources** (`lists.sqlite`) holds the entries. It can be deleted at any time. It does not hold what was looked up.
- **All or nothing.** A new list takes the place of the old one in one step, after it was read to the end. A file that breaks off, has no entries or has no names is an error, and the old list stays.
- **The refresh time is "keep replies for".** A lookup downloads a new list if the saved one is older. If that fails, the old list is searched and the lookup ends as "partly done", or as "could not check" if nothing was found. The app shows the day of the old list.
- **A match is mapped like a reply.** The app builds a small reply from the entries that fit, and the mapping rules read it. Only that reply is kept as evidence, not the rest of the list.
- **A saved list belongs to its address and reading rules.** If those change, it is read again, from the kept file if that is less than an hour old. A test never throws out the saved list.

## Options considered

- **Ask a search service:** less work and always new, but it learns every name.
- **Ship the lists with the app:** they would be old on the first day.
- **Keep lists in the library or the case:** cases would grow by many megabytes and hold data that has nothing to do with them.
- **Use the old list silently, or refuse to use it:** the first hides a risk, the second throws away what is known.

## Evidence

Tests in `apps/cli/tests/sources/lists.rs`, `crates/store/src/lists.rs` and `crates/kinds/src/list.rs`. The real files of the four lists were read once on this computer: the number of entries is the same as in the files (17,736 people and companies, 1,008, 8,009 and 1,882). Reading and searching for the first time took under 2 seconds, each further name about 30 milliseconds, and the program needed at most 120 MB of memory.

## Consequences

- The provider of a list sees that you downloaded it, not why.
- The whole file is in memory while it is read. Entries are then taken from it one at a time. The largest accepted file is 200 MB.
- Ships, aircraft and other things that the app has no type for are left out.
