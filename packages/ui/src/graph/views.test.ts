import type { Confidence, EntityRow, LinkRow } from "@osint/client";
import { expect, test } from "vitest";
import { picture } from "./collapse";
import { type Edge, GAP, hierarchy, type Point, rings } from "./place";
import { colouring, linkCounts, sizeFor, TINTS, tintOf } from "./views";

const O = { x: 0, y: 0 };
const range = (n: number, from = 1) => Array.from({ length: n }, (_, i) => i + from);
const at = (m: Map<number, Point>, id: number) => m.get(id) as Point;
/** Smallest distance, using a grid. */
const closest = (points: Iterable<Point>) => {
  const cells = Map.groupBy(points, (p) => `${Math.floor(p.x / GAP)},${Math.floor(p.y / GAP)}`);
  let d = Number.POSITIVE_INFINITY;
  for (const [k, here] of cells) {
    const [cx, cy] = k.split(",").map(Number) as [number, number];
    for (const i of [-1, 0, 1]) for (const j of [-1, 0, 1]) for (const q of cells.get(`${cx + i},${cy + j}`) ?? []) for (const p of here) if (p !== q) d = Math.min(d, Math.hypot(p.x - q.x, p.y - q.y));
  }
  return d;
};
let seed = 1;
const random = (n: number) => { seed = (seed * 48271) % 2147483647; return seed % n; };

test("whatever the links are, every node gets a place and none lies on another", () => {
  for (let round = 0; round < 150; round++) {
    const n = 1 + random(70);
    const ids = range(n);
    // Cycles, self loops, duplicates and dangling links.
    const edges = range(random(110)).map((): Edge => [1 + random(n + 1), 1 + random(round % 3 ? n + 1 : 4)]);
    for (const layout of [hierarchy, rings]) {
      const p = layout(ids, edges, { x: 500, y: -300 }, null);
      expect(p.size).toBe(n);
      expect(closest(p.values())).toBeGreaterThan(GAP * 0.99);
      const mean = [...p.values()].reduce((s, q) => s + q.x / n, 0);
      expect(mean).toBeCloseTo(500, 3);
    }
  }
});

test("a hierarchy goes down along the links, also with a circle in it", () => {
  const edges: Edge[] = [[1, 2], [2, 3], [1, 3], [3, 4], [5, 4]];
  const p = hierarchy(range(5), edges, O);
  for (const [a, b] of edges) expect(at(p, a).y).toBeLessThan(at(p, b).y);
  const q = hierarchy(range(4), [[1, 2], [2, 3], [3, 2], [3, 4]], O);
  expect(range(4).map((i) => at(q, i).y)).toEqual(range(4).map((i) => at(q, i).y).toSorted((a, b) => a - b));
});

test("many ends stand in a block, and so do many that lead to one", () => {
  const ids = range(401);
  const wide = (p: Map<number, Point>) => Math.max(...[...p.values()].map((q) => q.x)) - Math.min(...[...p.values()].map((q) => q.x));
  const out = hierarchy(ids, range(400, 2).map((i): Edge => [1, i]), O);
  const into = hierarchy(ids, range(400, 2).map((i): Edge => [i, 1]), O);
  expect(Math.max(wide(out), wide(into))).toBeLessThan(GAP * 40);
  for (const i of range(400, 2)) {
    expect(at(out, i).y).toBeGreaterThan(at(out, 1).y);
    expect(at(into, i).y).toBeLessThan(at(into, 1).y);
  }
});

test("rings stand around the chosen node, the further away the further out", () => {
  const edges: Edge[] = [[1, 2], [1, 3], [1, 4], [4, 5], [5, 6]];
  const from = (p: Map<number, Point>, c: number) => range(6).map((i) => Math.round(Math.hypot(at(p, i).x - at(p, c).x, at(p, i).y - at(p, c).y) / GAP * 10));
  const [hub, , , near, far, last] = from(rings(range(6), edges, O), 1) as [number, number, number, number, number, number];
  expect([hub < near, near < far, far < last]).toEqual([true, true, true]);
  const around = from(rings(range(6), edges, O, 6), 6);
  expect(around[4]).toBeLessThan(around[3] as number);
  expect(around[1]).toBe(around[2]);
});

test("ten thousand nodes are laid out in half a second", () => {
  const ids = range(10_000);
  const edges = ids.slice(1).map((i): Edge => [Math.max(1, i - 1 - random(Math.min(i, 400))), i]);
  const t = performance.now();
  hierarchy(ids, edges, O);
  rings(ids, edges, O);
  expect(performance.now() - t).toBeLessThan(1000);
});

const entity = (id: number, confidence: Confidence = "confirmed"): [number, EntityRow] => [id, { id, type: "domain", value: `v${id}`, display: `e${id}`, support: { confidence, sources: 1, origins: 1 }, notes: 0, tags: 0, shared: false }];

test("what has two tags is mixed, what has none is said, and what is not here does not count", () => {
  const c = colouring("tag", new Map(range(4).map((i) => entity(i))), [
    { id: "a", name: "a", members: [1, 2, 9] }, { id: "b", name: "b", members: [2, 3] }, { id: "c", name: "c", members: [9] }
  ]);
  expect(c?.groups.map((g) => [g.name, g.tint, g.members])).toEqual([["a", 0, [1, 2]], ["b", 1, [2, 3]], [null, "mixed", [2]], [null, "none", [4]]]);
  expect(c && [tintOf([1], c.of), tintOf([1, 3], c.of), tintOf([4], c.of)]).toEqual([0, "mixed", "none"]);
  expect(colouring("type", new Map(), [])).toBeNull();
});

test("a group keeps its colour when it is the only one left, and those beyond the colours share one", () => {
  const labels = range(8).map((i) => ({ id: `${i}`, name: `${i}`, members: [i] }));
  expect(colouring("source", new Map([entity(3), entity(8)]), labels)?.groups.map((g) => g.tint)).toEqual([2, "rest"]);
  expect(TINTS).toBe(6);
});

test("confidence always has the same colours", () => {
  expect(colouring("confidence", new Map([entity(1, "possible"), entity(2)]), [])?.groups.map((g) => [g.name, g.tint])).toEqual([["confirmed", 0], ["possible", 2]]);
});

test("links are counted by direction, and one to itself once", () => {
  const link = (id: number, from: number, to: number): [number, LinkRow] => [id, { id, from, to, relation: "r", support: { confidence: "confirmed", sources: 1, origins: 1 } }];
  const p = picture(new Map([entity(1), entity(2)]), new Map([link(1, 1, 2), link(2, 1, 2), link(3, 2, 2)]), { groupAt: 0, opened: new Set(), alone: new Set(), confirmedOnly: false });
  const count = (by: "in" | "out" | "links") => [...linkCounts(by, p.nodes, p.lines).values()];
  expect([count("in"), count("out"), count("links")]).toEqual([[0, 3], [2, 1], [2, 3]]);
  expect([sizeFor(0, 0), sizeFor(500, 500)]).toEqual([11, 36]);
});
