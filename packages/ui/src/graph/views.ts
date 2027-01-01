// Node sizes and colours, without side effects.
import type { EntityRow, Label } from "@osint/client";
import type { Line, Shown } from "./collapse";

export type ColourBy = "type" | "tag" | "source" | "confidence";
export type SizeBy = "same" | "in" | "out" | "links";
export const COLOURS: ColourBy[] = ["type", "tag", "source", "confidence"];
export const SIZES: SizeBy[] = ["same", "in", "out", "links"];

/** Palette index, `rest` beyond the palette, `mixed` for several groups, `none` without a group. */
export type Tint = number | "rest" | "mixed" | "none";
/** Size of the palette. */
export const TINTS = 6;

/** Legend entry. `members` includes those that are in other groups as well. */
export type Group = { key: string; name: string | null; tint: Tint; members: number[] };
export type Colouring = { groups: Group[]; of: ReadonlyMap<number, Tint> };

const SURE = ["confirmed", "likely", "possible"] as const;

/** Oldest groups first, so colours stay stable when groups come and go. */
export function colouring(by: ColourBy, entities: ReadonlyMap<number, EntityRow>, labels: readonly Label[]): Colouring | null {
  if (by === "type") return null;
  const of = new Map<number, Tint>();
  if (by === "confidence") {
    const groups = SURE.map((s, tint): Group => ({ key: s, name: s, tint, members: [] }));
    for (const e of entities.values()) {
      const tint = SURE.indexOf(e.support.confidence);
      groups[tint]?.members.push(e.id);
      of.set(e.id, tint);
    }
    return { groups: groups.filter((g) => g.members.length), of };
  }
  const groups = labels.map((l, i): Group => ({ key: `g${l.id ?? ""}`, name: l.name, tint: i < TINTS ? i : "rest", members: l.members.filter((m) => entities.has(m)) }));
  for (const g of groups) for (const m of g.members) of.set(m, of.has(m) ? "mixed" : g.tint);
  const other = (tint: "mixed" | "none"): Group => ({ key: tint, name: null, tint, members: [...entities.keys()].filter((i) => (of.get(i) ?? "none") === tint) });
  return { groups: [...groups, other("mixed"), other("none")].filter((g) => g.members.length), of };
}

/** Collections with different members are `mixed`. */
export function tintOf(members: readonly number[], of: Colouring["of"]): Tint {
  const first = of.get(members[0] ?? -1) ?? "none";
  return members.every((m) => (of.get(m) ?? "none") === first) ? first : "mixed";
}

/** Visible links per node. */
export function linkCounts(by: Exclude<SizeBy, "same">, nodes: readonly Shown[], lines: readonly Line[]): Map<string, number> {
  const n = new Map(nodes.map((x) => [x.key, 0]));
  const add = (key: string, l: Line) => n.set(key, (n.get(key) ?? 0) + l.links.length);
  for (const l of lines) {
    if (by !== "in") add(l.from, l);
    // Count self loops once.
    if (by === "in" || (by === "links" && l.from !== l.to)) add(l.to, l);
  }
  return n;
}

const [SMALL, LARGE] = [11, 36];
/** Area grows with the degree, on an absolute scale. */
export const sizeFor = (links: number, most: number) => SMALL + (LARGE - SMALL) * Math.sqrt(links / Math.max(most, 12));
