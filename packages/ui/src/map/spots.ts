// Map calculations, without DOM access.
import type { Confidence, LinkRow, Place, Precision } from "@osint/client";
import { strongest } from "../graph/collapse";

export type At = readonly [longitude: number, latitude: number];
export type Spot = { entity: number; at: At; precision: Precision | null; country: string | null; location: number | null };
/** Cluster of spots. The first one defines its position. */
export type Pin = { key: string; at: At; members: number[]; spots: Spot[] };
export type Thread = { from: Pin; to: Pin; links: number[]; confidence: Confidence };

const EXACTNESS: (Precision | null)[] = ["exact", null, "city", "region", "country"];
/** Common names that are not ISO codes. */
const ALIASES: Record<string, string> = { UK: "GB", EL: "GR" };

/** Visible places, most precise first. */
export function spotsOf(places: readonly Place[], middles: ReadonlyMap<string, At>, seen: { has(id: number): boolean }, links: { has(id: number): boolean }): Spot[] {
  const spots: Spot[] = [];
  for (const p of places) {
    if (!seen.has(p.entity) || !p.links.every((l) => links.has(l))) continue;
    const country = p.country === null ? null : (ALIASES[p.country] ?? p.country);
    const at = p.point ? ([p.point.longitude, p.point.latitude] as const) : middles.get(country ?? "");
    if (at) spots.push({ entity: p.entity, at, precision: p.precision, country, location: p.location });
  }
  return spots.sort((a, b) => EXACTNESS.indexOf(a.precision) - EXACTNESS.indexOf(b.precision) || a.entity - b.entity);
}

const WORLD = 512;
/** Web Mercator, in pixels at this zoom. */
export function pixel([longitude, latitude]: At, zoom: number): [number, number] {
  const size = WORLD * 2 ** zoom;
  // Latitude limit of Web Mercator.
  const y = (Math.min(85.05, Math.max(-85.05, latitude)) * Math.PI) / 180;
  return [((longitude + 180) / 360) * size, (0.5 - Math.log(Math.tan(Math.PI / 4 + y / 2)) / (2 * Math.PI)) * size];
}

/** Space needed by a pin and its label. */
export const ROOM = { x: 104, y: 60 };

/** Clusters overlapping pins. */
export function pinsOf(spots: readonly Spot[], zoom: number): Pin[] {
  const pins: { pin: Pin; x: number; y: number }[] = [];
  const cells = new Map<string, number[]>();
  const known: Set<number>[] = [];
  for (const spot of spots) {
    const [x, y] = pixel(spot.at, zoom);
    const [cx, cy] = [Math.floor(x / ROOM.x), Math.floor(y / ROOM.y)];
    let into: number | undefined;
    let far = Number.POSITIVE_INFINITY;
    for (let i = cx - 1; i <= cx + 1; i++) {
      for (let j = cy - 1; j <= cy + 1; j++) {
        for (const n of cells.get(`${i} ${j}`) ?? []) {
          const p = pins[n] as (typeof pins)[number];
          const [dx, dy] = [Math.abs(p.x - x), Math.abs(p.y - y)];
          if (dx < ROOM.x && dy < ROOM.y && Math.hypot(dx, dy) < far) {
            far = Math.hypot(dx, dy);
            into = n;
          }
        }
      }
    }
    if (into === undefined) {
      into = pins.length;
      pins.push({ pin: { key: `${spot.entity} ${spot.at.join(" ")}`, at: spot.at, members: [], spots: [] }, x, y });
      known.push(new Set());
      const cell = `${cx} ${cy}`;
      cells.set(cell, [...(cells.get(cell) ?? []), into]);
    }
    const { pin } = pins[into] as (typeof pins)[number];
    pin.spots.push(spot);
    if (!known[into]?.has(spot.entity)) {
      known[into]?.add(spot.entity);
      pin.members.push(spot.entity);
    }
  }
  return pins.map((p) => p.pin);
}

/** Lines between linked pins. Entities with several places are connected from each. */
export function threadsOf(pins: readonly Pin[], links: Iterable<LinkRow>): Thread[] {
  const of = new Map<number, Pin[]>();
  for (const pin of pins) for (const m of pin.members) of.set(m, [...(of.get(m) ?? []), pin]);
  const between = new Map<string, { from: Pin; to: Pin; rows: LinkRow[] }>();
  for (const l of links) {
    const [a, b] = [of.get(l.from) ?? [], of.get(l.to) ?? []];
    // Both ends are in the same pin.
    if (a.some((p) => b.includes(p))) continue;
    for (const p of a) {
      for (const q of b) {
        const [from, to] = p.key < q.key ? [p, q] : [q, p];
        const key = `${from.key}|${to.key}`;
        const line = between.get(key);
        if (line) line.rows.push(l);
        else between.set(key, { from, to, rows: [l] });
      }
    }
  }
  return [...between.values()].map(({ from, to, rows }) => ({ from, to, links: rows.map((l) => l.id), confidence: strongest(rows) }));
}

/** Point in polygon. The polygon is closed implicitly. */
export function isInside(line: readonly (readonly [number, number])[], [x, y]: readonly [number, number]): boolean {
  let inside = false;
  let before = line.at(-1);
  for (const now of line) {
    if (before && now[1] > y !== before[1] > y && x < ((before[0] - now[0]) * (y - now[1])) / (before[1] - now[1]) + now[0]) inside = !inside;
    before = now;
  }
  return inside;
}

/** Uncertainty radius in km. */
export const REACH: Partial<Record<Precision, number>> = { city: 25, region: 100, country: 250 };

/** Geodesic circle, so it gets larger towards the poles. */
export function circle([longitude, latitude]: At, km: number, corners = 48): [number, number][] {
  const [high, wide] = [km / 111.32, km / (111.32 * Math.max(0.05, Math.cos((latitude * Math.PI) / 180)))];
  return Array.from({ length: corners + 1 }, (_, i) => {
    const angle = ((i % corners) / corners) * 2 * Math.PI;
    return [longitude + wide * Math.cos(angle), Math.min(89, Math.max(-89, latitude + high * Math.sin(angle)))];
  });
}

export type Area = { is: "country"; code: string; chosen: boolean } | { is: "circle"; at: At; km: number; chosen: boolean };
/** Areas to shade for imprecise places. `shaped`: countries with a polygon. */
export function areasOf(spots: readonly Spot[], shaped: { has(code: string): boolean }, selected: { has(id: number): boolean }): Area[] {
  const areas = new Map<string, Area>();
  for (const s of spots) {
    const km = s.precision && REACH[s.precision];
    if (!km) continue;
    const whole = s.precision === "country" && s.country !== null && shaped.has(s.country);
    const key = whole ? `${s.country}` : `${km} ${s.at.join(" ")}`;
    const chosen = selected.has(s.entity) || (areas.get(key)?.chosen ?? false);
    areas.set(key, whole ? { is: "country", code: s.country as string, chosen } : { is: "circle", at: s.at, km, chosen });
  }
  return [...areas.values()];
}
