# 0023. A connection is the shortest way, or a longer one that is firmer

- **Status:** accepted
- **Date:** 2026-12-30

## Why a decision is needed

"How are these two connected, and since when?" is the question an investigation often comes down to. A plain search for the shortest path answers it badly: it prefers a short chain of guesses to a longer chain of proof, and it finds a "connection" between any two sites behind the same content network.

## Decision

**What counts as a connection**
- Links count in both directions. All links between the same two entities are one step, as sure as the surest of them.
- A connection is as sure as its weakest step. That is the only confidence shown, never an average.
- The app shows the shortest connections, and longer ones only if they are firmer than everything shorter. At most six for each confidence, and it says when there are more.
- Chains of more than 12 links are not followed.

**What does not count unless the user asks for it**
- Things marked as used by many are not passed through ([0017](0017-a-property-marks-what-many-use.md)). The two ends may be such things themselves.
- An unmarked thing with ten or more neighbours is passed through, with a warning beside it. Among equal connections, those over things with few neighbours come first.
- If nothing is found, the app says what would find something: weaker links first, then things that many use. It does not show it by itself.

**Since when**
- The app names the first moment at which all dated steps were true, and how many steps have no date.
- If the dates never overlap, it says so. A statement without a date could be true at any time, so it is no contradiction.
- The day we looked something up is never used in place of a date.

**The whole case**
- The overview names the separate groups and the entities without which a group would fall apart. Those are ranked by how many pairs of entities are connected only through them. A part has at least two entities, because nearly everything has some neighbour of its own.
- It says that the most examined entity tends to look the most important.

**Where it is worked out**
- In the engine (`crates/engine/src/paths.rs`), so the command line has it too: `path.find` and `case.structure`. Both only read.

## Options considered

- **One number for each path, such as the product of its confidences:** our three levels are not probabilities, so the number would be invented.
- **Betweenness centrality and clusters inside a group:** established measures, but nobody can check their result by looking. "Without this one, the group falls into parts of 8 and 2" can be checked. They can be added if groups turn out too large to read.
- **Working it out in the window, where the graph already is:** quicker to build, but the command line would not have it, and a shell would hold logic.

## Evidence

The search and the overview are compared with trying everything on thousands of small made-up cases (`crates/engine/src/paths.rs`). `crates/store/tests/exchange.rs` checks the dates and the answers for the sample case, `crates/api/contract-cases.json` the contract, and one step in `tools/check-desktop.mjs` the window in both languages. `--load` measures both on 10,000 entities.

## Consequences

- No connection found means none in this case. The app says that this is no proof that there is none.
- The result is only as good as the marks. Unmarked shared hosting still looks like a connection, with the warning about its many neighbours.
- Each answer reads the whole case. Should that become too slow, the net can be kept between questions.
