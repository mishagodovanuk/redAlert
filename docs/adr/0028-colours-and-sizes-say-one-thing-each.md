# 0028. Colours and sizes say one thing each, and the legend says what

- **Status:** accepted
- **Date:** 2026-12-30

## Why a decision is needed

Node size and colour are the strongest signs in a graph, so they mislead just as strongly. A case can have dozens of sources and tags, but only a few colours can be told apart. Many people see less red or green. And one thing often comes from several sources, so any single colour would hide the others.

## Decision

**Colour** (type, tag, source or confidence)
- Type is the default and looks as before: the icon has the colour, not the node.
- Tags and sources get six colours. They were computed so that any two can be told apart, also by people who see less red or green, and so that each stands out from the ground and from the red of a selection. Light and dark have their own set.
- Groups after the sixth share one grey. No seventh colour is invented. The legend still lists each group.
- What belongs to several groups has a colour of its own, "Several sources" or "Several tags". What belongs to none stays plain.
- Groups are ordered by when they first appeared in the case, so a group keeps its colour when others grow.
- Confidence is an order, so it is one blue in three strengths: the surer, the stronger.
- A withdrawn statement does not count. "Source" means the same here as in the details panel.

**Size** (all the same, links in, links out, all links)
- The area grows with the links that are on the screen, not the width. In a small case a few links stay small.
- Size says how much was collected about something, not how important it is.

**The legend**
- It stays visible while colours or sizes say something, also when its panel is closed. Clicking a line selects its group, so nobody depends on colour alone.
- The choice belongs to the window, not to the case. Opening a case starts plain.

**Layouts and selecting**
- Hierarchical goes from top to bottom along the links. Links that would close a circle are ignored for the order. Many ends of one node stand in a block instead of an endless row.
- Circular puts rings around the selected node, or around the one with the most neighbours.
- Every layout moves the selected nodes, or all if nothing is selected. Pinned nodes stay. One undo takes it back.
- Parents, children, one type and one kind of link can be selected, in the toolbar and by command.

## Options considered

- **More colours, or colours made from the name:** nobody can match twelve colours to a legend, and some pairs look the same to many people.
- **Split discs for several groups:** unreadable at the size of a node.
- **Colours by the size of the group:** they would change with every lookup.
- **A finished layout library for hierarchies:** the well-known ones aim at few crossings in small charts and draw endless rows for 200 subdomains.

## Evidence

`packages/ui/src/graph/views.test.ts` covers the rules and lays out 150 random graphs, in which no node may be lost or lie on another. `crates/store/tests/case.rs` confirms that groups agree with the details. One step in `tools/check-desktop.mjs` uses all of it in both languages, and `--load` measures 10,000 nodes.

## Consequences

- Colours are only in the graph and its overview, not on the map or in the table.
- A case with more than six sources shows some of them in the same grey. Clicking the legend tells them apart.
- A hierarchy becomes wide if many nodes each have their own descendants.
