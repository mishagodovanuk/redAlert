# 0024. A chosen time hides only what is dated elsewhere

- **Status:** accepted
- **Date:** 2026-12-30

## Why a decision is needed

The timeline lets the user look at a part of time. Most statements in a case have no date, and a date can mean several things: a period in which a link held, the day of a registration, the day something was last seen. A filter that guesses would hide evidence without saying so.

## Decision

**What counts as a date**
- The period a source or the user stated for a link or property.
- Otherwise a property value that is a whole date, such as the day of a registration, which most sources give as a value and not as a period. It means "since then". For "expires", "last seen" and "last reported" it means "until then".
- The day we looked something up is never a date of the thing itself.
- A number that merely looks like a year is no date: it can be a port. Months and years alone are read since [0054](0054-a-date-is-only-as-exact-as-it-is-known.md).

**What a chosen time shows**
- A link shows if any of its periods touches the time, and it brings both its ends along.
- An entity shows if a date of its own or one of its links does.
- What has no date is never hidden for that. It is drawn faded and counted.
- What is dated, but only elsewhere, is hidden everywhere at once: graph, table and selection. The status bar says how many.
- By default this is "what was true then". The user can switch to "only what began then".

**What it never does**
- It changes nothing in the case, and is forgotten when the timeline or the case is closed.
- Something hidden is never selected, so nothing happens to it by accident. Going to something hidden, by search or from a connection, shows all dates again and says so.
- Nodes keep their places, and collections their names, however much of them is left.

**Days are the same for everybody**
- Dates of the world are kept, chosen and shown in UTC, as sources write them. Only what the app itself did, such as a lookup, is shown in local time.

**Where it is worked out**
- The engine reads the dates (`crates/engine/src/timeline.rs`, `case.timeline`). What is hidden is a question of the screen, so the window works it out (`packages/ui/src/work/time.ts`).

## Options considered

- **Hiding what has no date:** a tidy picture, but silent about most of the evidence.
- **Hiding only links, never entities:** simple, but leaves a field of lonely nodes.
- **Writing the period into the sources' mapping instead of reading it from values:** cleaner, but does nothing for cases that exist, for imports or for facts typed by hand.
- **Playing time forward:** after v1, as planned.

## Evidence

`crates/store/tests/exchange.rs` checks merged, deleted and withdrawn statements and pages of every size. `packages/ui/src/work/time.test.ts` checks the filter, the scale and the counts. One step in `tools/check-desktop.mjs` uses the sample case in both languages, and `--load` measures 10,000 entities.

## Consequences

- An entity whose only date is far away can vanish although it surely existed. The count in the status bar and one click bring it back.
- A source that names its end dates differently has them read as beginnings, unless its mapping gives a period.
- The interface now holds the rule of what is hidden. Another shell that wants the same filter has to bring its own.
