// Node placement and layouts, without side effects.

export type Point = { x: number; y: number };
export type Edge = readonly [number, number];

/** Minimum distance that leaves room for labels. */
export const GAP = 90;
const TURN = Math.PI * (3 - Math.sqrt(5));

/** Spatial hash for neighbour queries. */
class Cells {
  readonly #cells = new Map<number, Point[]>();
  /** Collisions are harmless, they only cost a few extra comparisons. */
  static readonly #key = (cx: number, cy: number) => cx * 4194304 + cy;
  add(p: Point) {
    const k = Cells.#key(Math.floor(p.x / GAP), Math.floor(p.y / GAP));
    const c = this.#cells.get(k);
    if (c) c.push(p);
    else this.#cells.set(k, [p]);
  }
  free(p: Point, room: number) {
    const cx = Math.floor(p.x / GAP);
    const cy = Math.floor(p.y / GAP);
    for (let i = cx - 1; i <= cx + 1; i++) {
      for (let j = cy - 1; j <= cy + 1; j++) {
        for (const q of this.#cells.get(Cells.#key(i, j)) ?? []) if ((q.x - p.x) ** 2 + (q.y - p.y) ** 2 < room * room) return false;
      }
    }
    return true;
  }
}

/** Points of a sunflower spiral. */
const spiral = (c: Point, i: number, gap: number): Point => {
  const r = gap * Math.sqrt(i) * 0.6;
  return { x: c.x + Math.cos(i * TURN) * r, y: c.y + Math.sin(i * TURN) * r };
};

/**
 * Places new nodes in the nearest free spot around a neighbour. Existing nodes are never moved. Nodes without
 * neighbours go next to the graph.
 */
export function placeNew(ids: readonly number[], edges: Iterable<Edge>, placed: ReadonlyMap<number, Point>): Map<number, Point> {
  const added = new Map<number, Point>();
  if (!ids.length) return added;
  const waiting = new Set(ids);
  const near = new Map<number, number[]>();
  for (const [a, b] of edges) {
    if (!waiting.has(a) && !waiting.has(b)) continue;
    for (const [x, y] of [[a, b], [b, a]] as const) {
      const n = near.get(x);
      if (n) n.push(y);
      else near.set(x, [y]);
    }
  }
  const cells = new Cells();
  let right = Number.NEGATIVE_INFINITY;
  let top = Number.POSITIVE_INFINITY;
  for (const p of placed.values()) {
    cells.add(p);
    right = Math.max(right, p.x);
    top = Math.min(top, p.y);
  }
  /** Last spiral position per hub, so large hubs stay fast. */
  const turn = new Map<number, number>();
  const put = (id: number, parent: number | undefined, centre: Point) => {
    let i = parent === undefined ? 0 : (turn.get(parent) ?? 3);
    while (!cells.free(spiral(centre, i, GAP), GAP * 0.8)) i++;
    if (parent !== undefined) turn.set(parent, i + 1);
    const p = spiral(centre, i, GAP);
    cells.add(p);
    added.set(id, p);
    waiting.delete(id);
  };
  const where = (id: number) => added.get(id) ?? placed.get(id);

  const spread = (from: number[]) => {
    for (let at = 0; at < from.length; at++) {
      const parent = from[at] as number;
      const centre = where(parent);
      if (!centre) continue;
      for (const n of near.get(parent) ?? []) {
        if (!waiting.has(n)) continue;
        put(n, parent, centre);
        from.push(n);
      }
    }
  };
  spread([...near.keys()].filter((id) => placed.has(id)));

  // Not connected to anything placed. Start new clusters from the best connected nodes.
  const rest = [...waiting].toSorted((a, b) => (near.get(b)?.length ?? 0) - (near.get(a)?.length ?? 0) || a - b);
  let corner: Point = placed.size ? { x: right + GAP * 2.5, y: top } : { x: 0, y: 0 };
  let row = 0;
  for (const id of rest) {
    if (!waiting.has(id)) continue;
    const size = near.get(id)?.length ?? 0;
    put(id, undefined, corner);
    spread([id]);
    const step = GAP * (1.5 + Math.sqrt(size) * 1.3);
    row++;
    corner = row % 8 ? { x: corner.x, y: corner.y + step } : { x: corner.x + step * 2, y: placed.size ? top : 0 };
  }
  return added;
}

/** Grid layout in input order, with a gap between groups. */
export function grid(groups: readonly (readonly number[])[], centre: Point): Map<number, Point> {
  const total = groups.reduce((n, g) => n + g.length, 0);
  const width = Math.max(1, Math.ceil(Math.sqrt(total * 1.6)));
  const out = new Map<number, Point>();
  let y = 0;
  for (const g of groups) {
    g.forEach((id, i) => out.set(id, { x: (i % width) * GAP * 1.4, y: y + Math.floor(i / width) * GAP }));
    y += Math.ceil(g.length / width) * GAP + GAP * 0.8;
  }
  return centred(out, centre);
}

export function centred(points: Map<number, Point>, centre: Point): Map<number, Point> {
  const m = middle(points.values());
  for (const [id, p] of points) points.set(id, { x: p.x - m.x + centre.x, y: p.y - m.y + centre.y });
  return points;
}

export function middle(points: Iterable<Point>): Point {
  let x = 0;
  let y = 0;
  let n = 0;
  for (const p of points) {
    x += p.x;
    y += p.y;
    n++;
  }
  return n ? { x: x / n, y: y / n } : { x: 0, y: 0 };
}

/** Resolves overlaps without moving fixed nodes. */
export function separate(points: Map<number, Point>, fixed: ReadonlySet<number>, room = GAP * 0.75, rounds = 30): void {
  for (let r = 0; r < rounds; r++) {
    const cells = new Map<string, number[]>();
    for (const [id, p] of points) {
      const k = `${Math.floor(p.x / room)},${Math.floor(p.y / room)}`;
      const c = cells.get(k);
      if (c) c.push(id);
      else cells.set(k, [id]);
    }
    let moved = false;
    for (const [id, p] of points) {
      const cx = Math.floor(p.x / room);
      const cy = Math.floor(p.y / room);
      for (let i = cx - 1; i <= cx + 1; i++) {
        for (let j = cy - 1; j <= cy + 1; j++) {
          for (const other of cells.get(`${i},${j}`) ?? []) {
            if (other <= id) continue;
            const q = points.get(other) as Point;
            const a = fixed.has(id) ? 0 : 1;
            const b = fixed.has(other) ? 0 : 1;
            if (!a && !b) continue;
            let dx = q.x - p.x;
            let dy = q.y - p.y;
            let d = Math.hypot(dx, dy);
            if (d >= room) continue;
            if (d < 0.01) {
              dx = Math.cos(other * TURN);
              dy = Math.sin(other * TURN);
              d = 1;
              q.x += dx;
              q.y += dy;
            }
            const push = (room - Math.min(d, room) + 0.5) / d / (a + b);
            p.x -= dx * push * a;
            p.y -= dy * push * a;
            q.x += dx * push * b;
            q.y += dy * push * b;
            moved = true;
          }
        }
      }
    }
    if (!moved) return;
  }
}

/** Cells are wider than high because of the labels. */
const WIDE = GAP * 1.4;

/** Connected components, largest first. */
function parts(ids: readonly number[], near: ReadonlyMap<number, number[]>): number[][] {
  const seen = new Set<number>();
  const all: number[][] = [];
  for (const id of ids) {
    if (seen.has(id)) continue;
    seen.add(id);
    const part = [id];
    for (let i = 0; i < part.length; i++) {
      for (const n of near.get(part[i] as number) ?? []) {
        if (seen.has(n)) continue;
        seen.add(n);
        part.push(n);
      }
    }
    all.push(part);
  }
  return all.toSorted((a, b) => b.length - a.length);
}

function neighbours(ids: readonly number[], edges: Iterable<Edge>, both: boolean): Map<number, number[]> {
  const sets = new Map(ids.map((i) => [i, new Set<number>()]));
  for (const [a, b] of edges) {
    if (a === b || !sets.has(a) || !sets.has(b)) continue;
    sets.get(a)?.add(b);
    if (both) sets.get(b)?.add(a);
  }
  return new Map([...sets].map(([i, s]) => [i, [...s]]));
}

/** Packs components into rows, roughly square, without overlaps. */
function pack(all: Map<number, Point>[]): Map<number, Point> {
  const boxes = all.map((part) => {
    let [x1, y1, x2, y2] = [Infinity, Infinity, -Infinity, -Infinity];
    for (const p of part.values()) {
      x1 = Math.min(x1, p.x); x2 = Math.max(x2, p.x);
      y1 = Math.min(y1, p.y); y2 = Math.max(y2, p.y);
    }
    return { part, x1, y1, w: x2 - x1 + WIDE * 1.2, h: y2 - y1 + GAP * 1.4 };
  });
  const most = Math.max(boxes[0]?.w ?? 0, Math.sqrt(boxes.reduce((n, b) => n + b.w * b.h, 0)) * 1.3);
  const out = new Map<number, Point>();
  let [x, y, high] = [0, 0, 0];
  for (const b of boxes) {
    if (x && x + b.w > most) {
      y += high;
      [x, high] = [0, 0];
    }
    for (const [id, p] of b.part) out.set(id, { x: p.x - b.x1 + x, y: p.y - b.y1 + y });
    x += b.w;
    high = Math.max(high, b.h);
  }
  return out;
}

/** Longest-path layering. Ignores back edges. Also returns one parent per node. */
function levels(ids: readonly number[], to: ReadonlyMap<number, number[]>): { level: Map<number, number>; above: Map<number, number> } {
  const incoming = new Map(ids.map((i) => [i, 0]));
  for (const list of to.values()) for (const n of list) incoming.set(n, (incoming.get(n) ?? 0) + 1);
  const wanted = (a: number, b: number) => (incoming.get(a) ?? 0) - (incoming.get(b) ?? 0) || (to.get(b)?.length ?? 0) - (to.get(a)?.length ?? 0) || a - b;
  const state = new Map<number, 1 | 2>();
  const back = new Set<string>();
  const done: number[] = [];
  // Roots: nodes without parents, or the one with the highest out-degree in a cycle.
  for (const root of ids.toSorted(wanted)) {
    if (state.has(root)) continue;
    state.set(root, 1);
    const way: { id: number; next: number }[] = [{ id: root, next: 0 }];
    for (let at = way.at(-1); at; at = way.at(-1)) {
      const n = to.get(at.id)?.[at.next++];
      if (n === undefined) {
        state.set(at.id, 2);
        done.push(at.id);
        way.pop();
      } else if (!state.has(n)) {
        state.set(n, 1);
        way.push({ id: n, next: 0 });
      } else if (state.get(n) === 1) back.add(`${at.id} ${n}`);
    }
  }
  const level = new Map(ids.map((i) => [i, 0]));
  const above = new Map<number, number>();
  for (const id of done.toReversed()) {
    const next = (level.get(id) as number) + 1;
    for (const n of to.get(id) ?? []) {
      if (back.has(`${id} ${n}`) || (level.get(n) as number) >= next) continue;
      level.set(n, next);
      above.set(n, id);
    }
  }
  return { level, above };
}

const columns = (n: number) => (n > 8 ? Math.ceil(Math.sqrt(n * 1.6)) : n);

/** Hierarchical layout. Leaves of a node form a block instead of one long row. */
export function hierarchy(ids: readonly number[], edges: readonly Edge[], centre: Point): Map<number, Point> {
  const to = neighbours(ids, edges, false);
  const placed = parts(ids, neighbours(ids, edges, true)).map((part) => {
    const { level, above } = levels(part, to);
    const lists = (pairs: Iterable<[number, number]>) => new Map([...Map.groupBy(pairs, ([, a]) => a)].map(([a, l]) => [a, l.map(([n]) => n)]));
    const below = lists(above);
    const leads = new Map<number, number>();
    for (const id of part) {
      const first = to.get(id)?.[0];
      if (!above.has(id) && !below.has(id) && first !== undefined) leads.set(id, first);
    }
    // Chosen as a parent, but a leaf itself, so it goes into the block.
    const targets = new Set(leads.values());
    for (const t of targets) {
      const a = above.get(t);
      if (a === undefined || above.has(a) || targets.has(a) || below.get(a)?.length !== 1) continue;
      above.delete(t);
      below.delete(a);
      leads.set(a, t);
    }
    const before = lists(leads);
    const kids = (id: number) => below.get(id) ?? [];
    const of = (id: number) => level.get(id) as number;

    // Each subtree gets its own column range, so nothing overlaps.
    const order = part.filter((id) => !leads.has(id)).toSorted((a, b) => of(b) - of(a));
    const width = new Map<number, number>();
    const rows = { nodes: [1], before: [0] };
    const taller = (list: number[], l: number, n: number, cols: number) => { list[l] = Math.max(list[l] ?? 0, cols ? Math.ceil(n / cols) : 0); };
    const strip = (id: number) => width.get(id) ?? 0;
    for (const id of order) {
      const ends = kids(id).filter((k) => !below.has(k) && !before.has(k)).length;
      const lead = before.get(id)?.length ?? 0;
      const inner = kids(id).reduce((n, k) => n + (below.has(k) || before.has(k) ? strip(k) : 0), 0);
      width.set(id, Math.max(WIDE, inner + columns(ends) * WIDE, columns(lead) * WIDE));
      taller(rows.nodes, of(id), 1, 1);
      taller(rows.nodes, of(id) + 1, ends, columns(ends));
      taller(rows.before, of(id), lead, columns(lead));
    }
    // Start of each level, and of the block of pure parents above it.
    const top: number[] = [];
    let y = 0;
    for (let l = 0; l < rows.nodes.length; l++) {
      const extra = rows.before[l] ?? 0;
      y += extra ? GAP * (extra + 0.6) : 0;
      top.push(y);
      y += GAP * ((rows.nodes[l] ?? 0) + 0.6);
    }

    const at = new Map<number, Point>();
    const block = (list: readonly number[], x: number, from: number) => {
      const cols = columns(list.length);
      list.forEach((k, i) => at.set(k, { x: x + ((i % cols) + 0.5) * WIDE, y: from + Math.floor(i / cols) * GAP }));
      return cols * WIDE;
    };
    const left = new Map<number, number>();
    let edge = 0;
    for (const id of order.toReversed()) {
      if (!above.has(id)) {
        left.set(id, edge);
        edge += strip(id);
      }
      const x = left.get(id);
      if (x === undefined) continue; // leaf, placed in a block
      const middleOf = x + strip(id) / 2;
      const row = top[of(id)] as number;
      at.set(id, { x: middleOf, y: row });
      const lead = before.get(id) ?? [];
      block(lead, middleOf - (columns(lead.length) * WIDE) / 2, row - GAP * ((rows.before[of(id)] ?? 0) + 0.6));
      const [inner, ends] = [kids(id).filter((k) => below.has(k) || before.has(k)), kids(id).filter((k) => !below.has(k) && !before.has(k))];
      let next = middleOf - (inner.reduce((n, k) => n + strip(k), 0) + columns(ends.length) * WIDE) / 2;
      next += block(ends, next, top[of(id) + 1] ?? row);
      for (const k of inner) {
        left.set(k, next);
        next += strip(k);
      }
    }
    return at;
  });
  return centred(pack(placed), centre);
}

const FULL = Math.PI * 2;

/** Spreads sorted angles to a minimum distance with minimal changes. */
function spread(angles: number[], least: number): number[] {
  const n = angles.length;
  const out = [...angles];
  for (let i = 1; i < n; i++) out[i] = Math.max(out[i] as number, (out[i - 1] as number) + least);
  if (n < 2 || (out[n - 1] as number) - (out[0] as number) + least <= FULL) {
    const off = out.reduce((s, a, i) => s + a - (angles[i] as number), 0) / Math.max(1, n);
    return out.map((a) => a - off);
  }
  return out.map((_, i) => (angles[0] as number) + (i * FULL) / n);
}

/** Radial layout per component. The centre is `about` or the node with the most neighbours. */
export function rings(ids: readonly number[], edges: readonly Edge[], centre: Point, about: number | null = null): Map<number, Point> {
  const near = neighbours(ids, edges, true);
  const placed = parts(ids, near).map((part) => {
    const many = (id: number) => near.get(id)?.length ?? 0;
    const hub = about !== null && part.includes(about) ? about : part.reduce((a, b) => (many(b) > many(a) ? b : a));
    const order = [hub];
    const above = new Map<number, number>();
    const depth = new Map([[hub, 0]]);
    for (let i = 0; i < order.length; i++) {
      const id = order[i] as number;
      for (const n of near.get(id) ?? []) {
        if (depth.has(n)) continue;
        depth.set(n, (depth.get(id) as number) + 1);
        above.set(n, id);
        order.push(n);
      }
    }
    // Angle proportional to the size of the subtree.
    const ends = new Map<number, number>();
    for (const id of order.toReversed()) {
      const mine = Math.max(1, ends.get(id) ?? 0);
      ends.set(id, mine);
      const a = above.get(id);
      if (a !== undefined) ends.set(a, (ends.get(a) ?? 0) + mine);
    }
    const share = FULL / (ends.get(hub) as number);
    const from = new Map([[hub, -Math.PI / 2]]);
    const used = new Map<number, number>();
    const at = new Map<number, Point>([[hub, { x: 0, y: 0 }]]);
    const byDepth: { id: number; angle: number }[][] = [];
    for (const id of order.slice(1)) {
      const a = above.get(id) as number;
      const start = used.get(a) ?? (from.get(a) as number);
      const width = (ends.get(id) as number) * share;
      from.set(id, start);
      used.set(a, start + width);
      (byDepth[(depth.get(id) as number) - 1] ??= []).push({ id, angle: start + width / 2 });
    }
    let radius = 0;
    for (const ring of byDepth) {
      ring.sort((a, b) => a.angle - b.angle);
      // Overflow goes to additional rings.
      const circles: { radius: number; room: number; in: typeof ring }[] = [];
      radius += GAP * 0.5;
      for (let room = 0; room < ring.length; ) {
        radius += GAP;
        const fits = Math.floor(Math.PI / Math.asin(GAP / 2 / radius));
        circles.push({ radius, room: fits, in: [] });
        room += fits;
      }
      const whole = circles.reduce((n, c) => n + c.room, 0);
      ring.forEach((n, i) => {
        const late = (c: (typeof circles)[number]) => (c.in.length < c.room ? (c.room * (i + 1)) / whole - c.in.length : -Infinity);
        circles.reduce((a, b) => (late(b) > late(a) ? b : a)).in.push(n);
      });
      for (const c of circles) {
        const least = 2 * Math.asin(GAP / 2 / c.radius);
        spread(c.in.map((n) => n.angle), least).forEach((angle, i) => at.set((c.in[i] as { id: number }).id, { x: Math.cos(angle) * c.radius, y: Math.sin(angle) * c.radius }));
      }
    }
    return at;
  });
  return centred(pack(placed), centre);
}
