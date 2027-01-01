# 0033. The app points out who may be the same, and the user merges

- **Status:** accepted
- **Date:** 2026-12-30

## Why a decision is needed

The same person or company comes into a case from several registers and lists, each time as its own entity. Left apart, the graph hides what connects them. Joined by mistake, it invents a connection that looks like strong evidence. That is the worse error, so the app may point pairs out but never join them.

## Decision

- **Suggestions are worked out when somebody looks,** from what the case says now. Nothing is stored about them, so they can never be out of date.
- **Only people and companies.** Everything else has one written form and is the same if its value is.
- **Names are compared as in [0032](0032-a-name-on-a-list-is-only-a-possible-match.md),** with every other name of both. People need 80 percent. Companies need 85, because those of one group share most of a name.
- **A number in the same register is the strongest reason (99 percent).** The same number without a known register counts less, and not at all if the countries differ. Phone numbers do not count.
- **Something both are linked with raises the score a little.** It does not if many use it, if it is a location, or if it is a list that knows both by name.
- **Some pairs are never suggested:** companies with two numbers in one register, and two that are linked as owner, director or parent, because nobody owns themselves. People are only marked down for two numbers, since some registers count a person again for each post.
- **The user compares side by side** and sees what both have in common and what speaks against it. The reasons are filled in as the note of the merge and can be changed.
- **"Not the same" is kept in the case** (table `apart`, version 6 of the file), with an optional reason. It can be undone, shown again, and goes out with an export that includes notes. It also covers what is merged into one of the two. It does not forbid a later merge.
- **A merge stays what it was:** a note that two are the same. What was merged keeps its names and numbers, and they count for further suggestions.

## Options considered

- **Merge automatically above some score:** quick, but one wrong merge changes what the graph says about a person, and hardly anybody would notice.
- **Store suggestions while results come in:** they would have to be renewed with every edit, merge and undo.
- **Keep "not the same" as a dismissed insight:** insights are about one entity and belong to a rule. A pair is neither.
- **Compare each name with every other:** exact, but slow with thousands of names.

## Evidence

`crates/store/tests/same.rs` has the rules above, and that merging and separating, or undoing it, gives back the exact case. A property test checks that the quick way finds the same pairs with the same scores as searching for each name by itself. The names of 5,000 people were compared in 0.2 seconds in an optimised build, and in 4 seconds before most words were turned away by a look at their letters.

## Consequences

- At most 200 pairs are shown, the best first, and the rest is counted.
- A word that more than 400 names in the case have is not followed, so pairs that share nothing else are missed.
- Pairs that share only first letters, such as "O. J." and "John O.", are not suggested.
- Older versions of the app cannot open a case of version 6. They say so.
