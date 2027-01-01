# 0027. Detailed map pictures need a yes, and are forgotten after a no

- **Status:** accepted
- **Date:** 2026-12-30

## Why a decision is needed

The map that comes with the app shows countries and towns ([0026](0026-a-place-is-never-more-exact-than-stated.md)). For an address one wants streets. Those come as small pictures from a service on the internet, and whoever serves them learns which area somebody looks at, when, and from which IP address. In an investigation that can be the secret itself. The usual free service also has rules for apps.

## Decision

**Who is asked, and when**
- Nobody, until the user says yes. The question names the service and what it learns. The yes counts for all cases until it is taken back.
- The service is a setting: address, credit, page of the credit and deepest level. OpenStreetMap is suggested by a data file of the interface. No service is named in Rust code.
- Only what is on the screen is asked for. Nothing is loaded ahead, and there is no button to save an area.
- The window still has no network access. It asks the engine for a picture by level, column and row, and the engine asks the service the same way as every source: through the proxy, and never a private address, unless the setting itself names one.

**What is accepted**
- `https` only, except inside the own network. `{z}`, `{x}` and `{y}` have to be in the address once each, and none of them may change the host.
- An address that seems to hold a key is refused, because settings are kept in plain text.
- Only PNG, JPEG and WebP of at most 2 MB reach the window. Redirects are not followed.
- At most six pictures are asked for at once. A service that refuses or fails is left alone for as long as it says, or 30 seconds. The map says so and shows our own map in the gaps.

**What is kept**
- Pictures are kept for a week in a file of their own, `map.sqlite`, beside the kept replies.
- They are deleted when the map is turned off, the address changes, a case is deleted or a case gets a password. While a case with a password is open, they stay in memory only. A picture that arrives after that is not kept either.

**What is shown**
- The credit is always on the map while pictures are on. A click opens its page after a question. The window cannot name the address of that page. It asks for the one in the setting.
- Pictures lie under our areas, pins and links, so a rough place stays rough even above streets.
- In the dark theme the pictures are drawn inverted.

## Options considered

- **On by default:** what most apps do. Everybody who opens a map would tell a stranger about it.
- **The window loads the pictures itself:** simpler, but the window would need network access, and the proxy would not cover it.
- **A yes for each case:** safer, but a question that comes too often is answered without reading. Turning it off takes one click on the map.
- **Downloading areas for offline use:** the rules of OpenStreetMap forbid it.
- **Vector tiles:** sharper and easier to colour, but free services for them need a key or our own server.

## Evidence

`apps/cli/tests/online_map.rs` covers the yes, the no, late arrivals, refusals, passwords and the six at once. Tests in `crates/engine/src/tiles.rs` cover the address, also with made-up ones. A step in `tools/check-desktop.mjs` runs all of it in the window in both languages with a service of its own. The real service was looked at once by hand. Its rules are in [sources.md](../sources.md#openstreetmap-map-pictures).

## Consequences

- With the map on, the service learns the area, also for a case with a password. The question says so.
- We cannot read how long the service wants a picture to be kept, so we take the week its rules name for that. An old picture is loaded again in full ([gaps](../gaps.md)).
- Services that need a key do not work yet.
- OpenStreetMap can shut out an app at any time. Then the user chooses another service, and the map of the app still works.
- Borders and names on the pictures are those of the service, not ours.
