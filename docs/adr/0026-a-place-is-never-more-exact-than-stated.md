# 0026. A place is never drawn more exactly than somebody stated

- **Status:** accepted
- **Date:** 2026-12-30

## Why a decision is needed

A pin on a map looks like proof. Most places in an investigation are not that: the location of an IP address is an estimate for a whole block of addresses and often means a city or only a country. Some services then answer with coordinates in the middle of the country, and people who live there have been accused because of it. A map from the internet also tells its owner where somebody is looking. And every map takes a side in disputes about borders.

## Decision

**What a place is**
- A `location` whose value is two numbers is coordinates. They get one spelling, exact to about a metre. Any other text stays a name and is not on the map.
- How exact it is, is a property: `exact`, `city`, `region` or `country`. The last word of the user counts. If sources differ, the least exact one counts. If nobody says, the map says that nobody said.
- Something is where its locations are, or, without one, where those of its address are. Several places are all shown. Nothing takes over the place of any other neighbour.
- Only if there is no location, the `country` that sources name counts, and only as two letters.
- An IP address, block or network is never more exact than a city, whatever is stated.

**How it is drawn**
- Rough places are shaded areas with words under the pin: "near this town", "in this country". A dashed pin is rough, a dotted one unknown, a full line exact.
- Things too close to be told apart share one pin with a count. A pin never lies on another one. It stands on the most exact place it holds.
- The map follows the chosen time, "Confirmed only" and the graph on the screen. A place reached by a hidden link is hidden, too.
- What has no place is counted, and one click selects it.

**Where the map comes from**
- The world is part of the app: Natural Earth, public domain, made smaller by `tools/make-map.mjs`. The window cannot reach the internet, so opening the map asks nobody.
- MapLibre GL draws it. It is loaded only when the map is opened.
- **Borders:** we take the Ukrainian version of Natural Earth. The default one draws Crimea as a part of Russia. The version after ISO leaves Crimea and other areas empty. The app ships in Ukrainian and English, and the borders of Ukraine recognised by the United Nations are the right ones for both. The same version also takes a side elsewhere, for example for Kosovo, Western Sahara, Kashmir, Taiwan and Jerusalem. The app says that its borders are no statement about disputed areas. Kosovo is found by its code, without a shape of its own.

**Locations from sources**
- A mapping rule can join all values of a path into one (`join`), because replies hold latitude and longitude apart. Every source can use it.
- The default source for IP addresses adds coordinates only if a city is known, and marks the city as used by many, so it connects nobody.

## Options considered

- **Coordinates as two properties of any entity:** nothing to link to, and two sources would be mixed.
- **A pin for every IP address:** what most tools do, and wrong.
- **Our own drawing of the map:** smaller by 1.5 MB, but moving, zooming and later map tiles would all be our code.
- **Leaving disputed areas empty:** neutral at first sight, but also a statement, and a hole looks like a fault.
- **Clusters made by the map library:** they need a worker for each change and cannot be reached by keyboard. Pins are buttons instead.

## Evidence

`crates/store/tests/places.rs` covers what counts as a place, `packages/ui/src/map/spots.test.ts` how it is drawn. One step in `tools/check-desktop.mjs` uses the sample case in both languages and confirms that nothing is loaded from elsewhere. `--load` measures 10,000 entities, 1,500 of them with a place.

## Consequences

- The installed app grows by about 1.5 MB of code and 0.5 MB of map.
- The map is made for countries and towns. Streets need pictures from the internet, which are off by default ([0027](0027-detailed-map-pictures-need-a-yes.md)).
- No source turns an address into coordinates yet. The usual public service asks that each app decide on it with care ([gaps](../gaps.md)).
- Whoever disagrees with a border cannot change it in the app.
