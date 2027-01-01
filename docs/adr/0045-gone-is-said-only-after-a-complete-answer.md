# 0045. "No longer named" is said only after a complete answer

- **Status:** accepted
- **Date:** 2026-12-31

## Why a decision is needed

Looking something up again should show what changed. The danger is a false change: a source that is down, or an answer that was cut off, looks as if everything had been removed.

## Decision

**Two lookups of the same source on the same thing are compared, statement by statement.** Every lookup keeps its own statements already, so nothing new is stored and old cases can be compared too.

| Earlier lookup | Later lookup | What is said |
|---|---|---|
| complete | complete | new, no longer named, different |
| incomplete | any answer | "Not seen before": it may have been there already |
| any answer | incomplete | "Not seen this time": it may still be there |
| no answer, or | no answer | nothing is compared |

- "Nothing found" is a complete answer.
- By default the last two lookups with an answer are compared. If the very last one failed, that is said above the comparison. An earlier one can be picked.
- It says **"no longer named"**, never "removed": the app knows what the source says, not what is true.
- What is said about a new or lost entity is not listed again. The end of a link, such as a director who left, is a difference.
- Two warnings: the saved reply was used both times, or the source was edited in between.
- What the user typed from a page or picked from a list is left out. Picking fewer than last time is no change at the source.
- Merged things count as one, and deleted ones are not mentioned.

## Options considered

- **Comparing the raw replies:** shows every changed counter and time stamp, and cannot say what it means for the graph.
- **Marking lost things in the graph:** a claim stays what a source once said. Fading it would be a judgement that the app cannot make.
- **Checking by itself on a schedule:** later (plan, "after 1.0"). It would contact others without a click.

## How we know it works

`crates/store/tests/changes.rs`, with a property test that both directions agree and nothing is left out, and a step in `tools/check-desktop.mjs` with a register that changes and then goes down.

## What follows from it

- The case file marks which lookups hold a whole answer, since version 7 of its format ([0046](0046-a-capture-is-kept-in-the-case-with-a-hash-anyone-can-check.md)). In older cases, what was picked by hand is recognised by beginning and ending in the same moment.
- How sure a source is can change without being shown.
- A lookup with other parameters or another limit is not told apart.
