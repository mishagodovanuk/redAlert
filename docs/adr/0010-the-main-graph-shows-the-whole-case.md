# 0010. The main graph shows the whole case, other graphs what is put into them

- **Status:** accepted
- **Date:** 2026-12-29

## Why a decision is needed

A case can have several graphs, each with its own positions. It has to be clear what belongs to which, and nothing found may get lost between them.

## Decision

- Every case has one main graph. It always shows all visible entities, also those without a position yet. It cannot be renamed, deleted or emptied.
- Any other graph holds exactly the entities that have a position in it. The user puts them in or takes them out, which never changes the case itself.
- What is added in such a graph, and what a lookup started there finds, goes into it too. It is in the main graph anyway.
- Adding, renaming, deleting and filling a graph can be undone. Places chosen by the app are no user action, as before, so undo and redo accept that some of them came or went since.
- A merged entity appears where the one it is shown as was placed, or else where it was placed itself. Taking the merge back brings back both.
- In such a graph the Delete key only takes entities out of it. Deleting from the case has its own menu entry and button.

## Options considered

- **All graphs equal, each with chosen entities:** an entity could then be in no graph and be forgotten.
- **Graphs as saved filters:** they would change by themselves, so a picture made for a report would not stay as it was.

## Consequences

- The case file already had the tables, so its version stays the same.
- The link between a lookup and the graph it was started from is kept by the window only. After a restart, results of an interrupted lookup are in the main graph.
