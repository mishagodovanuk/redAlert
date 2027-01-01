// Report map as SVG, using the bundled country shapes.
import type { Feature, Position } from "geojson";
import type { DrawnPlace, Precision } from "@osint/client";
import { type At, circle, pinsOf, pixel, REACH, ROOM, type Spot, spotsOf } from "../map/spots";
import { middles, shaped, shapes } from "../map/world";
import { html, type Html } from "./html";

const SIZE = { w: 900, h: 460 };
/** Maximum zoom. The shapes are too coarse beyond it. */
const CLOSEST = 5;
const n = (x: number) => Math.round(x * 10) / 10;
const ringsOf = (f: Feature): Position[][] => (f.geometry.type === "Polygon" ? f.geometry.coordinates : f.geometry.type === "MultiPolygon" ? f.geometry.coordinates.flat() : []);

/** Pin with the indexes and precision of its places. */
export type Marked = { number: number; places: { index: number; precision: Precision | null }[] };

export function mapDrawing(places: readonly DrawnPlace[], title: string): { drawing: Html; pins: Marked[] } | null {
  const spots: Spot[] = spotsOf(places.map((p, entity) => ({ ...p, entity, location: null, links: [], weakest: "possible" as const })), middles, { has: () => true }, { has: () => true });
  if (!spots.length) return null;
  const world = spots.map((s) => pixel(s.at, 0));
  const [xs, ys] = [world.map((p) => p[0]), world.map((p) => p[1])];
  const [x1, x2, y1, y2] = [Math.min(...xs), Math.max(...xs), Math.min(...ys), Math.max(...ys)];
  const zoom = Math.max(0, Math.min(CLOSEST, Math.log2((SIZE.w - 2 * ROOM.x) / (x2 - x1 || 1e-9)), Math.log2((SIZE.h - 2 * ROOM.y) / (y2 - y1 || 1e-9))));
  const scale = 2 ** zoom;
  const [left, top] = [((x1 + x2) / 2) * scale - SIZE.w / 2, ((y1 + y2) / 2) * scale - SIZE.h / 2];
  const on = (at: At): [number, number] => {
    const [x, y] = pixel(at, zoom);
    return [x - left, y - top];
  };
  const outline = (rings: readonly Position[][]) => rings.map((ring) => {
    const points = ring.map((p) => on([p[0] ?? 0, p[1] ?? 0]));
    // Skip shapes outside the view.
    const seen = points.some(([x]) => x > -50) && points.some(([x]) => x < SIZE.w + 50) && points.some(([, y]) => y > -50) && points.some(([, y]) => y < SIZE.h + 50);
    return seen ? `M${points.map(([x, y]) => `${n(x)} ${n(y)}`).join("L")}z` : "";
  }).join("");
  const wide = new Set(spots.flatMap((s) => (s.precision === "country" && s.country ? [s.country] : [])));
  const land = shapes.features.map((f) => {
    const path = outline(ringsOf(f));
    return path ? html`<path fill="${wide.has((f.properties as { code?: string } | null)?.code ?? "") ? "#f3cfd3" : "#fff"}" d="${path}"/>` : null;
  });
  const around = spots.flatMap((s) => {
    const km = s.precision && REACH[s.precision];
    if (!km || (s.precision === "country" && s.country && shaped.has(s.country))) return [];
    return [html`<path fill="#c2293a" fill-opacity=".16" d="${outline([circle(s.at, km)])}"/>`];
  });
  const pins = pinsOf(spots, zoom);
  const marks = pins.map((p, i) => {
    const [x, y] = on(p.at);
    return html`<circle cx="${n(x)}" cy="${n(y)}" r="11" fill="#c2293a" stroke="#fff" stroke-width="2"/><text x="${n(x)}" y="${n(y + 4)}" font-size="12" font-weight="600" fill="#fff" text-anchor="middle">${i + 1}</text>`;
  });
  return {
    drawing: html`<svg viewBox="0 0 ${SIZE.w} ${SIZE.h}" role="img" aria-label="${title}"><rect width="${SIZE.w}" height="${SIZE.h}" fill="#e4edf1"/><g stroke="#b9c8cf" stroke-width=".8">${land}</g>${around}${marks}</svg>`,
    pins: pins.map((p, i) => ({ number: i + 1, places: [...new Map(p.spots.map((s) => [s.entity, { index: s.entity, precision: s.precision }])).values()] }))
  };
}
