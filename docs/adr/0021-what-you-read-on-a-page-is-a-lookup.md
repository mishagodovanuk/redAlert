# 0021. What you read on a page is a lookup of its own

- **Status:** accepted
- **Date:** 2026-12-30

## Why a decision is needed

Most sources in the library only open a page in the browser. What the user reads there has to get into the case, with a trace of where it came from. The app did not see the page, so it must not look as if it had.

## Decision

**"Add result" saves one finished lookup**
- It belongs to the source the page came from and to the entity it was opened for, and holds the address of the page. A copied passage takes the place of the reply.
- So everything that works for lookups works here: evidence, one step to undo, "take back", export, and "nothing found" as a result of its own.
- Evidence says "Read by you on …" and never that the source answered.
- What it can hold: entities, all linked with the one that was looked up in the same way, one property of that entity, and how sure the user is ("likely" unless they choose otherwise).
- The address can be changed, because people click on. Only `http` and `https` addresses are accepted.
- Within one result the same name is the same person or company, between two results it is not. The same rule holds for tables (ADR 0020).

**The app offers it after a page was opened**
- A bar above the graph names the last page, until the user adds a result, says "nothing found" or closes the bar. Copying the address counts as opening it, for people who use another browser.
- The last five pages are remembered while the case is open. They are not saved.

**A favourite is a mark on a source, not a part of it**
- It can be set on every source, in the library or in the menu on the graph. Favourites come first in that menu.
- It is not in the record. So it makes no new revision, does not count as an edit when updates arrive, and does not leave the computer when a source is shared.

## Options considered

- **Save it as statements of the user, like facts entered by hand:** the page and the source would be lost, and "nothing found" could not be noted.
- **Fetch the page and keep it as proof:** the app would contact a site that the user meant to visit themselves, and would often get a different page than they saw. Web capture in M6 saves what the browser shows.
- **Keep the list of opened pages in the case:** it would record where the user went without their asking for it.
- **A field for favourites in the record:** simple, but updates and shared files would carry it.

## Evidence

Tests in `crates/store/tests/case.rs` and `crates/store/tests/exchange.rs`, cases in `crates/api/contract-cases.json`, `packages/ui/src/app/actions.test.ts`, and one step in `tools/check-desktop.mjs`.

## Consequences

- **A result from a page is what the user says they read.** Nothing proves that the page said it, or still does.
- The address can hold more than its owner thinks, such as a session number. It stays in the case and goes into every export of it.
- Case files get a new version (4), so an older version of the app cannot open them.
- One result has one kind of link and one property. More need a second result.
