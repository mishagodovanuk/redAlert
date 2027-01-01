import type { Confidence, EntityRow, LinkRow } from "@osint/client";
import { expect, test } from "vitest";
import { type Options, picture } from "./collapse";
import { GAP, grid, type Point, placeNew, separate } from "./place";

const entity = (id: number, type = "domain"): [number, EntityRow] => [
  id, { id, type, value: `v${id}`, display: `e${id}`, support: { confidence: "confirmed", sources: 1, origins: 1 }, notes: 0, tags: 0, shared: false }
];
const link = (id: number, from: number, to: number, confidence: Confidence = "confirmed", relation = "r"): [number, LinkRow] => [
  id, { id, from, to, relation, support: { confidence, sources: 1, origins: 1 } }
];
const plain: Options = { groupAt: 10, opened: new Set(), alone: new Set(), confirmedOnly: false };
const star = (n: number, type = "domain") => ({
  e: new Map([entity(1), ...Array.from({ length: n }, (_, i) => entity(i + 2, type))]),
  l: new Map(Array.from({ length: n }, (_, i) => link(i + 1, 1, i + 2)))
});

test("ten alike become one, nine do not", () => {
  const nine = star(9);
  expect(picture(nine.e, nine.l, plain).nodes).toHaveLength(10);
  const ten = star(10);
  const p = picture(ten.e, ten.l, plain);
  expect(p.nodes.map((n) => n.members.length)).toEqual([1, 10]);
  expect(p.lines).toEqual([{ key: "1>c2", from: "1", to: "c2", links: [1, 2, 3, 4, 5, 6, 7, 8, 9, 10], confidence: "confirmed", relations: ["r"] }]);
});

test("nothing gets lost, whatever is collapsed", () => {
  // Needs two passes: the certificates only become identical once the domains are collapsed.
  const e = new Map([entity(1), ...Array.from({ length: 12 }, (_, i) => entity(i + 2)), entity(20, "certificate"), entity(21, "ip"), entity(22, "ip")]);
  const l = new Map([
    ...Array.from({ length: 12 }, (_, i) => link(i + 1, 1, i + 2)),
    ...Array.from({ length: 12 }, (_, i) => link(i + 20, 20, i + 2)),
    link(50, 21, 22), link(51, 21, 21)
  ]);
  for (const groupAt of [0, 2, 5, 10, 13]) {
    const p = picture(e, l, { ...plain, groupAt });
    expect(p.nodes.flatMap((n) => n.members).toSorted((a, b) => a - b), `at ${groupAt}`).toEqual([...e.keys()].toSorted((a, b) => a - b));
    const drawn = p.lines.reduce((n, x) => n + x.links.length, 0);
    const inside = [...l.values()].filter((x) => x.from !== x.to && p.keyOf.get(x.from) === p.keyOf.get(x.to)).length;
    expect(drawn + inside).toBe(l.size);
    for (const x of p.lines) expect(p.nodes.some((n) => n.key === x.from) && p.nodes.some((n) => n.key === x.to)).toBe(true);
  }
});

test("an opened collection stays open when results arrive", () => {
  const small = star(10);
  const opened = new Set(picture(small.e, small.l, plain).nodes.filter((n) => n.members.length > 1).map((n) => n.key));
  const large = star(30);
  expect(picture(large.e, large.l, { ...plain, opened }).nodes).toHaveLength(31);
});

test("what was taken out stands alone, and other types are not mixed in", () => {
  const { e, l } = star(12);
  for (const [k, v] of [entity(50, "ip")]) e.set(k as number, v as EntityRow);
  l.set(99, link(99, 1, 50)[1]);
  const p = picture(e, l, { ...plain, alone: new Set([5]) });
  expect(p.nodes.map((n) => [n.type, n.members.length])).toEqual([["domain", 1], ["domain", 1], ["ip", 1], ["domain", 11]]);
});

test("parallel links are one line that is as sure as its best link", () => {
  const e = new Map([entity(1), entity(2)]);
  const l = new Map([link(1, 1, 2, "possible", "a"), link(2, 1, 2, "likely", "b"), link(3, 2, 1, "confirmed", "a")]);
  expect(picture(e, l, plain).lines.map((x) => [x.key, x.links.length, x.confidence, x.relations])).toEqual([
    ["1>2", 2, "likely", ["a", "b"]], ["2>1", 1, "confirmed", ["a"]]
  ]);
  expect(picture(e, l, { ...plain, confirmedOnly: true }).lines.map((x) => x.key)).toEqual(["2>1"]);
});

const closest = (points: Point[]) => {
  let d = Number.POSITIVE_INFINITY;
  points.forEach((p, i) => points.slice(i + 1).forEach((q) => { d = Math.min(d, Math.hypot(p.x - q.x, p.y - q.y)); }));
  return d;
};

test("new nodes land near their parent, on free spots, and nothing else moves", () => {
  const placed = new Map([[1, { x: 500, y: -300 }], [2, { x: 560, y: -300 }]]);
  const before = structuredClone(placed);
  const ids = Array.from({ length: 200 }, (_, i) => i + 10);
  const added = placeNew(ids, ids.map((i) => [1, i] as const), placed);
  expect(placed).toEqual(before);
  expect(added.size).toBe(200);
  expect(closest([...placed.values(), ...added.values()])).toBeGreaterThan(50);
  const far = Math.max(...[...added.values()].map((p) => Math.hypot(p.x - 500, p.y + 300)));
  expect(far).toBeLessThan(GAP * 12);
});

test("chains, lone nodes and links to unknown nodes all get a place", () => {
  const ids = [1, 2, 3, 4, 5];
  const added = placeNew(ids, [[3, 2], [2, 1], [4, 99], [5, 5]], new Map());
  expect([...added.keys()].toSorted((a, b) => a - b)).toEqual(ids);
  expect(closest([...added.values()])).toBeGreaterThan(50);
  expect(placeNew([7], [], new Map([[1, { x: 0, y: 0 }]])).get(7)?.x).toBeGreaterThan(GAP);
});

test("a thousand results are placed quickly", () => {
  const ids = Array.from({ length: 1000 }, (_, i) => i + 2);
  const t = performance.now();
  placeNew(ids, ids.map((i) => [1, i] as const), new Map([[1, { x: 0, y: 0 }]]));
  expect(performance.now() - t).toBeLessThan(100);
});

test("overlapping nodes are pushed apart and fixed ones stay", () => {
  const points = new Map(Array.from({ length: 40 }, (_, i) => [i, { x: i % 3, y: 0 }]));
  separate(points, new Set([0]), 60, 200);
  expect(points.get(0)).toEqual({ x: 0, y: 0 });
  expect(closest([...points.values()])).toBeGreaterThan(45);
});

test("a grid keeps groups apart", () => {
  const g = grid([[1, 2, 3, 4, 5], [6, 7]], { x: 10, y: 10 });
  expect(closest([...g.values()])).toBeGreaterThanOrEqual(GAP);
  expect(Math.max(...[1, 2, 3, 4, 5].map((i) => g.get(i)?.y ?? 0))).toBeLessThan(g.get(6)?.y ?? 0);
});
