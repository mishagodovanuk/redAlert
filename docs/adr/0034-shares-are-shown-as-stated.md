# 0034. Shares are evidence of a link, and are shown as they are stated

- **Status:** accepted
- **Date:** 2026-12-30

## Why a decision is needed

Who owns a company, and how much of it, is what an investigation of companies is about. Registers say it in different ways: an exact percentage, a range such as 25 to 50 percent, votes instead of shares, or nothing at all. Companies can own each other in a circle, and owners change. A picture that hides these differences would look more certain than the sources are.

## Decision

- **A share is a statement about a link,** like its period. It is stored as a claim with the property `share`, so it has its own source, time and confidence, and two sources that disagree are both kept. The case file needs no new version.
- **A share is an exact percentage or a range,** from 0 to 100, with up to four decimals. It is written in one way: `12.5`, `25-50`. Anything else is not taken as a share.
- **A source record says where the percentage is** with `percent` in a mapping rule. The user can edit it like every other field. The user can also give a share when linking two entities, and tables have a column for it.
- **Links read as ownership are `owned_by`, `controlled_by` and `subsidiary_of`.** `ultimate_parent` is shown only if the steps in between are not known, and then it says so.
- **Shares are never multiplied along a chain, and never added up.** Each stands on its line as its source states it.
- **The view shows owners above and holdings below one entity,** at most 300 of them and owners first. What does not fit is counted.
- **A circle is drawn as one.** Its line goes round the side and has a mark, and the text above the picture explains it.
- **No line passes behind a card it has nothing to do with.** It goes around, because otherwise that card would look like one more owner in the chain.
- **What is over is hidden and counted,** and shown when asked. It is over if every statement about it has an end that has passed.

## Options considered

- **Work out the share an owner has in the end:** useful in theory. But ranges multiply into very wide ranges, control by votes is not a share of the capital, and circles need assumptions. The result would look like a fact that no source states.
- **Its own field for shares in the database:** faster to search, but a second kind of evidence beside claims, with a new version of the file.
- **A layout of the normal graph:** it exists, "top to bottom". But the graph shows everything else as well, and has no room for a share on each line.
- **A percentage in the text of a property:** that is how it was. Nobody could compare or draw it.

## Evidence

`crates/store/tests/ownership.rs` covers chains, circles, a company that owns a part of itself, past owners, somebody who left and returned, and large groups. A property test shows that any net of owners can be shown. The replies in `fixtures/` have shares and periods from three registers. A test draws 150 nets of any shape and follows each line to see that it touches no other card. The window check compares the order from top to bottom and that no text lies on another.

## Consequences

- GLEIF gives no percentages, only who includes whom in its accounts. The picture shows "? %" there, not a guess.
- Links with a name the user made up are not read as ownership.
- The view does not follow the time chosen in the timeline.
