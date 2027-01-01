import type { Confidence, EntityRow, LinkRow } from "@osint/client";

/** An entity or a collection of similar ones. */
export type Shown = { key: string; type: string; members: number[]; label: string; degree: number };
/** One link, or several parallel ones. */
export type Line = { key: string; from: string; to: string; links: number[]; confidence: Confidence; relations: string[] };
export type Picture = { nodes: Shown[]; lines: Line[]; keyOf: Map<number, string> };

export type Options = {
  /** Minimum size of a collection, 0 disables them. */
  groupAt: number;
  /** Expanded collections. */
  opened: ReadonlySet<string>;
  /** Never collapsed: taken out or pinned. */
  alone: ReadonlySet<number>;
  confirmedOnly: boolean;
};

const RANK: Record<Confidence, number> = { possible: 0, likely: 1, confirmed: 2 };

/** Best confidence of several links. */
export const strongest = (links: readonly LinkRow[]): Confidence =>
  links.reduce<Confidence>((best, l) => (RANK[l.support.confidence] > RANK[best] ? l.support.confidence : best), "possible");

/** Collapsing can make other neighbours identical, so repeat. */
const ROUNDS = 3;

/** Collapses entities of the same type with identical neighbours. Member and link counts are preserved. */
export function picture(entities: ReadonlyMap<number, EntityRow>, links: ReadonlyMap<number, LinkRow>, o: Options): Picture {
  const shown: LinkRow[] = [];
  const near = new Map<number, Set<number>>();
  const join = (a: number, b: number) => {
    const s = near.get(a);
    if (s) s.add(b);
    else near.set(a, new Set([b]));
  };
  for (const l of links.values()) {
    if (!entities.has(l.from) || !entities.has(l.to)) continue;
    if (o.confirmedOnly && l.support.confidence !== "confirmed") continue;
    shown.push(l);
    if (l.from === l.to) continue;
    join(l.from, l.to);
    join(l.to, l.from);
  }

  const keyOf = new Map<number, string>();
  const groups = new Map<string, number[]>();
  const settled = new Set<number>();
  for (let round = 0; round < ROUNDS && o.groupAt > 1; round++) {
    const alike = new Map<string, number[]>();
    for (const [id, neighbours] of near) {
      if (settled.has(id) || o.alone.has(id)) continue;
      const seen = new Set<string>();
      for (const n of neighbours) seen.add(keyOf.get(n) ?? String(n));
      const mark = `${entities.get(id)?.type}|${[...seen].toSorted().join(",")}`;
      const same = alike.get(mark);
      if (same) same.push(id);
      else alike.set(mark, [id]);
    }
    let found = false;
    for (const ids of alike.values()) {
      if (ids.length < o.groupAt) continue;
      // The lowest id is stable when more results arrive, so expanded collections stay expanded.
      const key = `c${ids.reduce((a, b) => Math.min(a, b))}`;
      for (const id of ids) settled.add(id);
      if (o.opened.has(key)) continue;
      groups.set(key, ids);
      for (const id of ids) keyOf.set(id, key);
      found = true;
    }
    if (!found) break;
  }

  const nodes: Shown[] = [];
  for (const [id, e] of entities) {
    if (keyOf.has(id)) continue;
    const key = String(id);
    keyOf.set(id, key);
    nodes.push({ key, type: e.type, members: [id], label: e.display, degree: near.get(id)?.size ?? 0 });
  }
  for (const [key, members] of groups) {
    const first = members[0];
    const type = (first !== undefined && entities.get(first)?.type) || "";
    nodes.push({ key, type, members, label: "", degree: members.length });
  }

  const lines = new Map<string, Line>();
  for (const l of shown) {
    const from = keyOf.get(l.from) as string;
    const to = keyOf.get(l.to) as string;
    if (from === to && l.from !== l.to) continue; // inside one collection
    const key = `${from}>${to}`;
    const line = lines.get(key);
    if (!line) {
      lines.set(key, { key, from, to, links: [l.id], confidence: l.support.confidence, relations: [l.relation] });
    } else {
      line.links.push(l.id);
      if (RANK[l.support.confidence] > RANK[line.confidence]) line.confidence = l.support.confidence;
      if (!line.relations.includes(l.relation)) line.relations.push(l.relation);
    }
  }
  return { nodes, lines: [...lines.values()], keyOf };
}
