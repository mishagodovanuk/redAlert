# 0020. JSON holds a whole case, CSV holds a table

- **Status:** accepted
- **Date:** 2026-12-30

## Why a decision is needed

Nobody should be locked in: a case has to leave the app and come back without loss, and lists from other programs have to get in. Both kinds of file can come from a stranger, and both can carry more out than their owner thinks.

## Decision

**JSON is the whole case, and always becomes a new one**
- It has a format name and a version. A newer version is refused with a clear message.
- It holds what the case shows, with all evidence, lookups, merges, graphs, tags and notes. Deleted things, lookups that were taken back and the steps to undo stay behind. What was merged into something visible belongs to it and is included.
- Numbers start at 1 in the old order, so the same case always gives the same text. Export, import and export again are equal.
- Notes with the case details, and raw replies, can be left out. Replies can hold more than the case shows, and the app says so. Together they may have 64 MB.
- On import every part is checked again by the rules of the app, in one transaction. If anything is wrong, nothing is kept. A text that is displayed for a value it does not belong to is replaced by the value.
- The file is not encrypted. The new case can get a password at once.

**CSV is a table: entities, links or facts**
- Column names are English and stay the same, so that other programs can rely on them. Times are in UTC.
- Every cell is quoted. A cell that a spreadsheet could take for a formula gets a `'` in front, and the import removes it again.

**CSV import goes into the open case, after a preview**
- The app guesses the separator, the header and the meaning of columns, and the user corrects the guess. Names of types from Maltego are understood.
- Rows that cannot be used are listed with line and reason, and are left out.
- One import is one step to undo. What it adds counts as said by the user, "possible" unless they choose otherwise.
- Within one table, the same name is the same person or company. Between two tables it is not, because a name alone does not prove that two people are the same.
- At most 20,000 rows, 200 columns and 32 MB.

## Options considered

- **Merge a JSON file into the open case:** needs rules for conflicting merges, graphs and deleted things. Nobody asked for it yet, and a new case can never harm an old one.
- **Hand over the case file itself:** already possible, since a case is one file. But it holds deleted things and all steps to undo, and only this app reads it.
- **Mark imported evidence as unproven:** a copy of one's own case would come back changed. The dialog says instead that the evidence is only as reliable as the sender.
- **Refuse a table with bad rows:** real tables always have some.

## Evidence

`crates/store/tests/exchange.rs`, the round trip of 256 random cases in `crates/store/tests/case.rs`, the unit tests in `crates/engine/src/table.rs`, the fuzz targets `case` and `table`, and two steps in `tools/check-desktop.mjs`.

## Consequences

- **An exported file proves nothing.** Whoever sends it can have changed it, including what a source is said to have answered.
- The format is a promise from the first release on. New fields are allowed, other changes need a new version and code that reads the old one.
- A case with more than 64 MB of replies can only be exported without them.
- Without a type column, a word that fits nothing else is taken for a username, as when adding by hand. The preview shows it.
- Graph files (GraphML, Maltego) follow in M6.
