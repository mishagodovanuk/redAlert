import type { LinkRow, Place } from "@osint/client";
import { expect, test } from "vitest";
import { areasOf, type At, circle, isInside, pinsOf, pixel, ROOM, type Spot, spotsOf, threadsOf } from "./spots";

const all = { has: () => true };
const place = (entity: number, more: Partial<Place> = {}): Place => ({ entity, location: null, point: { latitude: 50, longitude: 30 }, country: null, precision: null, links: [], weakest: "likely", ...more });
const spot = (entity: number, at: At, precision: Spot["precision"] = null): Spot => ({ entity, at, precision, country: null, location: null });
const link = (id: number, from: number, to: number, confidence: LinkRow["support"]["confidence"] = "likely"): LinkRow => ({ id, from, to, relation: "related_to", support: { confidence, sources: 1, origins: 1 } });

test("only places that are in sight, and reached by links that are, get a spot", () => {
  const middles = new Map<string, At>([["GB", [-2, 54]]]);
  const country = { point: null, precision: "country" as const };
  const places = [place(1), place(2), place(3, { links: [7] }), place(4, { ...country, country: "UK" }), place(5, { ...country, country: "EU" })];
  const spots = spotsOf(places, middles, { has: (id) => id !== 2 }, { has: () => false });
  expect(spots.map((s) => [s.entity, s.at])).toEqual([[1, [30, 50]], [4, [-2, 54]]]);
  expect(spots[1]?.country).toBe("GB");
});

test("the known corners of the map are where they belong", () => {
  expect(pixel([0, 0], 0)).toEqual([256, 256]);
  expect(pixel([180, 0], 1)[0]).toBe(1024);
  expect(pixel([0, 85.0511], 0)[1]).toBeCloseTo(0, 1);
  expect(Number.isFinite(pixel([0, 90], 0)[1])).toBe(true);
});

test("no pin lies on another one, and nothing is lost", () => {
  let seed = 7;
  const random = () => (seed = (seed * 48271) % 2147483647) / 2147483647;
  const spots = Array.from({ length: 2000 }, (_, i) => spot(i, [random() * 360 - 180, random() * 160 - 80]));
  for (const zoom of [0, 2.5, 6]) {
    const pins = pinsOf(spots, zoom);
    expect(pins.flatMap((p) => p.members).toSorted((a, b) => a - b)).toEqual(spots.map((s) => s.entity));
    const at = pins.map((p) => pixel(p.at, zoom));
    let close = 0;
    for (const [i, a] of at.entries()) for (let j = i + 1; j < at.length; j++) if (Math.abs(a[0] - (at[j]?.[0] ?? 0)) < ROOM.x && Math.abs(a[1] - (at[j]?.[1] ?? 0)) < ROOM.y) close++;
    expect(close).toBe(0);
  }
});

test("a pin stands on the most exact place it has, and counts each thing once", () => {
  const places = [place(1, { precision: "country", point: { latitude: 48, longitude: 31 } }), place(2, { precision: "exact" }), place(1, { precision: "city" })];
  const [pin, ...rest] = pinsOf(spotsOf(places, new Map(), all, all), 2);
  expect(rest).toEqual([]);
  expect(pin?.at).toEqual([30, 50]);
  expect(pin?.members).toEqual([2, 1]);
});

test("lines join pins whose things are linked, and are as sure as the best of their links", () => {
  const pins = pinsOf([spot(1, [0, 0]), spot(2, [0, 0]), spot(3, [90, 0]), spot(4, [-90, 0]), spot(4, [90, 60])], 3);
  const lines = threadsOf(pins, [link(1, 1, 2), link(2, 1, 3, "possible"), link(3, 3, 2, "confirmed"), link(4, 1, 4), link(5, 1, 9)]);
  expect(lines.map((l) => [l.links, l.confidence])).toEqual([[[2, 3], "confirmed"], [[4], "likely"], [[4], "likely"]]);
});

test("a line drawn by hand holds what is inside it", () => {
  const horseshoe = [[0, 0], [10, 0], [10, 10], [7, 10], [7, 3], [3, 3], [3, 10], [0, 10]] as const;
  expect(isInside(horseshoe, [1, 5])).toBe(true);
  expect(isInside(horseshoe, [8, 9])).toBe(true);
  expect(isInside(horseshoe, [5, 5])).toBe(false);
  expect(isInside(horseshoe, [11, 5])).toBe(false);
  expect(isInside([], [0, 0])).toBe(false);
});

test("a circle has its size on the ground, also far in the north", () => {
  for (const latitude of [0, 50, 70]) {
    const line = circle([30, latitude], 25);
    expect(line[0]).toEqual(line.at(-1));
    const [east] = line as [[number, number]];
    expect((east[0] - 30) * 111.32 * Math.cos((latitude * Math.PI) / 180)).toBeCloseTo(25, 5);
  }
});

test("only rough places are shaded, each once", () => {
  const spots: Spot[] = [spot(1, [30, 50], "city"), spot(2, [30, 50], "city"), spot(3, [30, 50], "exact"), spot(4, [30, 50]), { ...spot(5, [31, 49], "country"), country: "UA" }, { ...spot(6, [7.4, 43.7], "country"), country: "MC" }];
  const areas = areasOf(spots, new Set(["UA"]), new Set([2]));
  expect(areas).toEqual([
    { is: "circle", at: [30, 50], km: 25, chosen: true },
    { is: "country", code: "UA", chosen: false },
    { is: "circle", at: [7.4, 43.7], km: 250, chosen: false }
  ]);
});
