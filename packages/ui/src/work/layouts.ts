// Layout commands. Undoable in one step, and pinned nodes stay in place.
import type { Position } from "@osint/client";
import FA2 from "graphology-layout-forceatlas2/worker";
import Graph from "graphology";
import { move } from "../app/actions";
import { get, shownOf } from "../app/state";
import { centred, type Edge, grid, hierarchy, middle, type Point, rings, separate } from "../graph/place";
import { GROUPS, look } from "../graph/types";

/** The selection if there are several nodes, otherwise everything. */
function subject() {
  const s = get();
  const { nodes, lines } = shownOf(s);
  const chosen = s.selected.size > 1 ? nodes.filter((n) => n.members.some((m) => s.selected.has(m))) : nodes;
  const at = new Map<string, Point>();
  for (const n of chosen) at.set(n.key, s.places.get(Math.min(...n.members)) ?? { x: 0, y: 0 });
  const fixed = new Set(chosen.filter((n) => n.members.length === 1 && s.places.get(n.members[0] as number)?.pinned).map((n) => n.key));
  return { nodes: chosen, lines, at, fixed };
}

/** Moves members along with their collection. */
function save(from: Map<string, Point>, to: Map<string, Point>, fixed: ReadonlySet<string>) {
  const s = get();
  const moved: Position[] = [];
  for (const n of shownOf(s).nodes) {
    const a = from.get(n.key);
    const b = to.get(n.key);
    if (!a || !b || fixed.has(n.key)) continue;
    for (const m of n.members) {
      const p = s.places.get(m);
      if (p) moved.push({ ...p, x: p.x + b.x - a.x, y: p.y + b.y - a.y });
    }
  }
  return move(moved);
}

export async function gridLayout(): Promise<void> {
  const { nodes, at, fixed } = subject();
  const free = nodes.filter((n) => !fixed.has(n.key));
  const rank = (type: string) => GROUPS.indexOf(look(type).group);
  const byType = [...Map.groupBy(free.keys(), (i) => free[i]?.type ?? "")].toSorted(([a], [b]) => rank(a) - rank(b) || a.localeCompare(b)).map(([, g]) => [...g]);
  const cells = grid(byType, middle(at.values()));
  await save(at, new Map([...cells].map(([i, p]) => [free[i]?.key ?? "", p])), fixed);
}

/** ForceAtlas2 in a web worker. */
export async function organicLayout(): Promise<void> {
  const { nodes, lines, at, fixed } = subject();
  if (nodes.length < 2) return;
  const g = new Graph();
  nodes.forEach((n, i) => {
    const p = at.get(n.key) as Point;
    // Nodes at the same position would never separate.
    g.addNode(n.key, { x: p.x + (i % 7) * 0.1, y: p.y + (i % 11) * 0.1, size: 1, fixed: fixed.has(n.key) });
  });
  for (const l of lines) if (l.from !== l.to && g.hasNode(l.from) && g.hasNode(l.to)) g.mergeUndirectedEdge(l.from, l.to);
  const work = new FA2(g, { settings: { barnesHutOptimize: nodes.length > 800, gravity: 0.6, scalingRatio: 60, slowDown: 2, outboundAttractionDistribution: true } });
  work.start();
  await new Promise((r) => setTimeout(r, Math.min(4000, 500 + nodes.length * 1.5)));
  work.stop();
  work.kill();
  const keys = g.nodes();
  const points = new Map(keys.map((k, i) => [i, { x: g.getNodeAttribute(k, "x") as number, y: g.getNodeAttribute(k, "y") as number }]));
  const still = new Set(keys.flatMap((k, i) => (fixed.has(k) ? [i] : [])));
  if (!still.size) centred(points, middle(at.values()));
  separate(points, still);
  await save(at, new Map([...points].map(([i, p]) => [keys[i] as string, p])), fixed);
}

async function along(how: (ids: number[], edges: Edge[], centre: Point, about: number | null) => Map<number, Point>): Promise<void> {
  const { nodes, lines, at, fixed } = subject();
  const index = new Map(nodes.map((n, i) => [n.key, i]));
  const edges = lines.flatMap((l): Edge[] => {
    const [a, b] = [index.get(l.from), index.get(l.to)];
    return a === undefined || b === undefined ? [] : [[a, b]];
  });
  const { selected } = get();
  const chosen = selected.size === 1 ? nodes.findIndex((n) => n.members.some((m) => selected.has(m))) : -1;
  const points = how([...nodes.keys()], edges, middle(at.values()), chosen < 0 ? null : chosen);
  const still = new Set(nodes.flatMap((n, i) => (fixed.has(n.key) ? [i] : [])));
  if (still.size) {
    for (const i of still) points.set(i, { ...(at.get(nodes[i]?.key ?? "") as Point) });
    separate(points, still);
  }
  await save(at, new Map([...points].map(([i, p]) => [nodes[i]?.key ?? "", p])), fixed);
}

/** Top-down along the links. */
export const hierarchicalLayout = () => along(hierarchy);
/** Around the selected node or the best connected one. */
export const circularLayout = () => along(rings);

export const LAYOUTS = { organic: organicLayout, hierarchical: hierarchicalLayout, circular: circularLayout, grid: gridLayout };
export type LayoutName = keyof typeof LAYOUTS;
