# 0017. A property marks what many use

- **Status:** accepted
- **Date:** 2026-12-30

## Why a decision is needed

An address of a content network or of shared hosting serves thousands of sites. Two sites on it are not connected, but in the graph they look as if they were. The app has to know such nodes, to warn now and to leave them out when it looks for connections later (M3). Sources of the user must be able to say it too, and no provider may be named in the code.

## Decision

**The property `used_by_many` marks an entity of any type.** Its value says what it is, such as `CDN`. A source states it with an ordinary mapping rule, the user with a button.

- One source is enough. The value `no` says that it is not so.
- **The user has the last word:** their latest statement counts more than every source.
- The mark follows from claims, so it has evidence and a date, and withdrawing a lookup or undoing a step takes it back. The engine reports it with every entity (`EntityRow.shared`).
- **The app warns and hides nothing:** a badge in the graph, a word in the table, a note in the details of the node and of its links.
- **Counting is only a hint.** If ten or more separately registered names lead to an address in the case, the details say that it may be shared hosting and offer to mark it. The app does not mark it by itself.

## Options considered

- **A mark on the mapping rule**, as for verdicts: a new field in the record and in the case file, for something a property already says.
- **A list of address ranges of known networks in the app:** gets old, and it would put provider names into the code.
- **Marking by the count of names:** one owner can have many names on one server. That is a real connection, and the app would hide it.
- **Tags:** they belong to the user and have no source or date.

## Evidence

`what_many_use_is_marked_and_the_user_has_the_last_word` in `crates/store`; `namesAt` and `setShared` in the tests of `packages/ui`; the step about an address of many in `tools/check-desktop.mjs`.

## Consequences

- The name `used_by_many` has a meaning now. A source that uses it for something else marks its entities.
- **An address without the mark can still be shared.** The mark needs a lookup at a source that knows, or the user. Of the default sources, only InternetDB (`cdn`) and AbuseIPDB (content delivery) say it, and neither names ordinary shared hosting.
- The hint knows only common second-level endings such as `com.ua` and `co.uk`. For others it can count too few names or, rarely, too many.
