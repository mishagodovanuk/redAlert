# 0025. An insight is a rule over shared neighbours, and stays dismissed

- **Status:** accepted
- **Date:** 2026-12-30

## Why a decision is needed

The app should point out patterns such as "several domains share one certificate". Patterns look like proof, the useful ones differ between investigations, and a false alarm that keeps coming back trains people to ignore the list.

## Decision

**A rule is a record, like a source**
- Rules live in the library. The defaults come from `rules/*.yaml` and behave exactly like the user's own: all of them can be changed, deleted and brought back.
- A rule asks for things of some types that share a neighbour, optionally by certain links, how many at least, and optionally that dates lie close together. Without a shared neighbour it compares two dates of the same thing.
- That is all it can say. There is no formula language.
- Its name and reason can be written once per language, because they are the headline of what it finds. Names of sources and recipes stay as they are.

**How things are counted**
- Names under one another count once, as the topmost name that is in the case. `www.a.example` and `mail.a.example` on one address are no pattern.
- A neighbour that many use, as marked in [0017](0017-a-property-marks-what-many-use.md), is skipped unless the rule asks for it.
- The confidence shown is that of the weakest link, as in [0023](0023-a-connection-is-the-shortest-or-a-firmer-way.md).

**What the user sees**
- Every insight names its rule, the conditions and the things it rests on. The panel says "worth checking" and that a pattern proves nothing.
- Insights are worked out when the panel opens and are not stored, so they follow every change of the case or a rule.
- At most 50 open ones per rule are listed, and the rest are counted. One insight names at most 500 things.

**Dismissing**
- It needs a reason, is kept in the case, and can be undone like any other change.
- It belongs to a rule and the shared neighbour, not to the exact set of things. If more things join later it stays dismissed, but says that it grew.
- An export holds it only together with the notes, because a reason is a note.

## Options considered

- **A query language:** can say more, but few could write or check a rule.
- **One score for the whole case:** rejected as false certainty.
- **Bringing a dismissed insight back when it grows:** hides nothing, but breaks the promise that it stays dismissed.
- **Storing insights:** faster to show, but they could disagree with the case.

## Evidence

`crates/engine/src/insights.rs` compares the search with a plain, slow one on random cases. `crates/store/tests/insights.rs` covers dismissing, undo and export. One step in `tools/check-desktop.mjs` uses the sample case in both languages, and `--load` measures 10,000 entities.

## Consequences

- A rule cannot follow a chain of several links. The connection finder does that for two chosen things.
- Rules are on this computer and not in the case. Somebody who receives a case sees what their own rules find.
- A dismissal is tied to a rule's id. In an imported case, one that belongs to a rule this library does not have shows nothing.
- Insights look at the whole case, also while the timeline shows only a part of it.
