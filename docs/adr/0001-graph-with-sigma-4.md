# 0001. Draw the graph with sigma.js 4

- **Status:** accepted
- **Date:** 2026-12-29

## Why a decision is needed

The graph is the main screen. The plan asks for 10,000 icon nodes and 20,000 links at 30 frames per second or more, opening in under 3 s, with no pause over 100 ms when results arrive.

## Decision

Use sigma.js 4 with graphology, and ForceAtlas2 in a web worker. The rest of the UI sees only one `GraphView` component.

## Options considered

- **sigma.js 4:** WebGL, icon nodes, and dashed lines and map layers built in. Chosen.
- **Fallbacks** (hide labels while moving, group nodes, another renderer): not needed for speed.

## Evidence

`experiments/graph`, 10,000 nodes and 19,767 links, all drawn, inside the real WebView2 window on Intel UHD graphics:

| Measured | Frames per second | Longest frame |
|---|---|---|
| Move the whole graph | 158 | 13 ms |
| Zoom | 183 | 17 ms |
| Move close up | 210 | 13 ms |
| Layout running | 194 | 29 ms |
| Add 1,000 nodes at once | | 37 ms |

First picture after 443 ms. This covers drawing only, not reading a case from disk.

**Limits of the test:** the laptop has weak graphics but a strong processor and a 240 Hz screen. A slower laptop, Linux and macOS are not measured. Repeat there before the alpha.

## Consequences

- Line style can carry confidence: solid, dashed, dotted.
- sigma's dashed layer draws nothing when the gap is 0. A solid line is therefore one very long dash. Our first measurements were wrong because of this: most links were missing. **Any speed test must also check a picture.**
- Labels overlap close up. M1 must tune label density.
- Version 4 is new, so its API may still move. `GraphView` limits the damage.
- `@sigma/layout-fa2-gpu` could speed up layout, but it stops whenever nodes are added. Consider it later.

We would reconsider if an ordinary laptop falls below 30 frames per second with labels hidden while moving.
