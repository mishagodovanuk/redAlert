# 0044. GraphML says what a graph shows, PNG how it looks

- **Status:** accepted
- **Date:** 2026-12-31

## Why a decision is needed

People want to measure a graph in other programs, such as Gephi, and to put a picture of it into a document. JSON and CSV ([0020](0020-json-is-a-whole-case-csv-is-a-table.md)) do neither.

## Decision

**GraphML is written by the engine,** so the command line has it too (`graph.export`).
- It holds the open graph: the main one is the whole case, any other only what is in it. Collections are not in it, but all their members are.
- Each entity has its type, value, official number, confidence, sources, tags and place. Each link has its relation, share, confidence and sources. Whoever opens the file elsewhere still sees how sure something is.
- **Notes, facts and replies are not in it.** They are in the JSON and CSV exports. The dialog says that notes stay behind.
- The ids of the keys are the names that Gephi takes for its own: `label`, `x`, `y`, and `edgelabel` for the relation. Other programs go by the names of the keys.
- y is turned around, because it grows upwards in such programs.
- Characters that XML cannot hold are left out.

**PNG is drawn by the interface, anew,** not copied from the screen.
- It shows the whole graph at two points for each unit, however far the view is zoomed, with the colours, sizes, collections and time that are chosen. What is selected is not marked.
- At most 8,000 points a side and 40 million in all. A larger graph gets smaller, and labels that nobody could read are left out.
- What full, dashed and dotted lines mean is written below, in the language of the app. The names of the links can be left out. A name moves along its line if a label is in the way, and is left out where only a part of it would show.

## Options considered

- **A copy of the screen:** small, and only what is in view.
- **The image package of the drawing library:** one more dependency, and tied to a version of the library that still changes.
- **GEXF, the own format of Gephi:** can hold colours, but fewer programs read it.
- **SVG:** sharp at any size, but slow to open with thousands of nodes. It can follow if somebody asks.

## How we know it works

- `crates/store/tests/exchange.rs` reads the GraphML back with a real XML parser, also with any text as a name.
- `packages/ui/src/graph/picture.test.ts` checks that every node is inside and the size stays within the limits.
- `tools/check-desktop.mjs` saves both from the real window.
- The names of the keys were read in the source of Gephi's importer on 31 December 2026. **Not known:** how a file looks in a real Gephi. It is not installed here (F66 in [gaps.md](../gaps.md)).

## What follows from it

- This app cannot read its own GraphML. To move a case, use JSON.
