// Generates the bundled world map from Natural Earth data (public domain).
//
// Usage: node tools/make-map.mjs <folder with the two files below>
import { createHash } from "node:crypto";
import { readFileSync, writeFileSync } from "node:fs";
import path from "node:path";
import { quantize } from "topojson-client";
import { topology } from "topojson-server";
import { filter, filterWeight, presimplify, quantile, simplify } from "topojson-simplify";

const FROM = "https://raw.githubusercontent.com/nvkelso/natural-earth-vector/ca96624a56bd078437bca8184e78163e5039ad19/geojson/";
/** On the choice of borders see docs/adr/0026. */
const FILES = {
  "ne_10m_admin_0_countries_ukr.geojson": "28a1a17d7327cad576083d5122b867843f957468b1bb11168ded23fd5aea342e",
  "ne_50m_populated_places.geojson": "da4662b7bbfeb897d02f228c5839131dce27acff5717630f91ccff4f67828ee7"
};
/** Fraction of vertices to keep. */
const KEEP = 0.09;
/** Territories the file assigns to another country or leaves out: centre as longitude, latitude. */
const OTHERS = { BQ: [-68.27, 12.18], BV: [3.36, -54.42], CC: [96.83, -12.17], CX: [105.63, -10.49], GF: [-53.1, 3.9], GP: [-61.55, 16.25], MQ: [-61.02, 14.64], RE: [55.54, -21.12], SJ: [18, 78.6], TK: [-171.85, -9.17], XK: [20.9, 42.58], YT: [45.17, -12.83] };

const root = path.join(import.meta.dirname, "..");
const folder = process.argv[2];
if (!folder) throw new Error(`usage: node tools/make-map.mjs <folder>, with these files from ${FROM}: ${Object.keys(FILES).join(", ")}`);
const [countries, places] = Object.entries(FILES).map(([name, sum]) => {
  const bytes = readFileSync(path.join(folder, name));
  if (createHash("sha256").update(bytes).digest("hex") !== sum) throw new Error(`${name} is not the expected version`);
  return JSON.parse(bytes.toString("utf8"));
});

const round = (n) => Math.round(n * 1000) / 1000;
/** Areas without an ISO code. */
const code = (p) => (/^[A-Z]{2}$/.test(p.ISO_A2_EH) ? p.ISO_A2_EH : "");
const world = {
  type: "FeatureCollection",
  features: countries.features.map(({ geometry, properties }) => ({ type: "Feature", geometry, properties: { code: code(properties) } }))
};
/** Code, centre, minimum zoom of the label, names. */
const labels = countries.features.map(({ properties: p }) => [code(p), round(p.LABEL_X), round(p.LABEL_Y), p.MIN_LABEL, p.NAME_EN, p.NAME_UK]).toSorted((x, y) => x[3] - y[3] || (x[4] < y[4] ? -1 : 1));
labels.push(...Object.entries(OTHERS).map(([c, at]) => [c, ...at, null, null, null]));
// Topology-aware simplification, so no gaps between neighbours.
let shapes = presimplify(topology({ world }, 1e5));
const least = quantile(shapes, KEEP);
shapes = quantize(simplify(filter(shapes, filterWeight(shapes, least)), least), 2e4);
// Tiny countries vanish here, but keep their centre.
shapes.objects.world.geometries = shapes.objects.world.geometries.filter((g) => g.type);
const cities = places.features
  .map(({ geometry: { coordinates: [x, y] }, properties: p }) => [round(x), round(y), p.MIN_ZOOM, p.NAME_EN || p.NAME, p.NAME_UK || p.NAME_EN || p.NAME])
  .toSorted((a, b) => a[2] - b[2] || (a[3] < b[3] ? -1 : 1));

const out = path.join(root, "packages/ui/src/map/world.json");
writeFileSync(out, `${JSON.stringify({ shapes, countries: labels, cities })}\n`);
const codes = labels.map((l) => l[0]).filter(Boolean);
console.log(`${shapes.objects.world.geometries.length} shapes, ${new Set(codes).size} codes, ${cities.length} cities, ${Math.round(readFileSync(out).length / 1024)} kB`);
// Codes without a polygon.
const names = new Intl.DisplayNames("en", { type: "region" });
const letters = [..."ABCDEFGHIJKLMNOPQRSTUVWXYZ"];
console.log("not on the map:", letters.flatMap((a) => letters.map((b) => a + b)).filter((c) => names.of(c) !== c && !codes.includes(c)).map((c) => `${c} ${names.of(c)}`).join(", "));
