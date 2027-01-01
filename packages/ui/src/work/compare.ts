// Compares two entities.
import type { EntityDetails, EntityRow } from "@osint/client";
import { MATCH } from "../sources/record";
import { facts, USED_BY_MANY } from "./facts";

/** Row of the comparison. `same`: common values, lower case. */
export type Line = {
  is: "name" | "number" | "property" | "link" | "source";
  /** Property, or relation with a `>` or `<` prefix for its direction. */
  of: string;
  sides: [string[], string[]];
  same: ReadonlySet<string>;
};

/** Most distinctive properties first, the rest keeps its order. */
const FIRST = ["name", "other_name", "born", "died", "country", "founded", "founded_in", "lei", "company_number"];
/** Properties of the lookup, not of the entity. */
const SILENT = new Set([MATCH, USED_BY_MANY, "precision"]);
const small = (s: string) => s.toLocaleLowerCase();

/** Only identical texts count as common: a date and its year don't. */
export const isSame = (line: Line, value: string) => line.same.has(small(value));

/** Rows with values on both sides come first. Linked entities are compared by identity, not by name. */
export function compare(a: EntityDetails, b: EntityDetails, entities: ReadonlyMap<number, EntityRow>): Line[] {
  const line = (is: Line["is"], of: string, x: string[], y: string[]): Line => {
    const there = new Set(y.map(small));
    return { is, of, sides: [x, y], same: new Set(x.map(small).filter((v) => there.has(v))) };
  };
  const both = [a, b] as const;
  // Values starting with "?" are names without a number.
  const numbers = both.map((d) => [d.entity.value].filter((v) => !v.startsWith("?")));
  const said = both.map((d) => new Map(facts(d.claims).map((f) => [f.property, f.values.map((v) => v.value)])));
  const names = both.map((d, i) => {
    const shown = small(d.entity.display);
    return [d.entity.display, ...d.merges.map((m) => m.display), ...(said[i]?.get("name") ?? [])]
      .filter((n, at, all) => (at === 0 || small(n) !== shown) && all.indexOf(n) === at);
  });
  const rank = (p: string) => (FIRST.includes(p) ? FIRST.indexOf(p) : FIRST.length);
  const properties = [...new Set(said.flatMap((s) => [...s.keys()]))].filter((p) => p !== "name" && !SILENT.has(p))
    .toSorted((x, y) => rank(x) - rank(y));

  const linked = both.map((d) => Map.groupBy(d.links, (l) => `${l.from === d.entity.id ? ">" : "<"}${l.relation}`));
  const links = [...new Set(linked.flatMap((l) => [...l.keys()]))].map((key): Line => {
    const others = linked.map((l, i) => {
      const me = both[i]?.entity.id;
      return new Map((l.get(key) ?? []).flatMap((x) => {
        const other = entities.get(x.from === me ? x.to : x.from);
        return other ? [[other.id, other.display] as const] : [];
      }));
    });
    const [x, y] = others as [Map<number, string>, Map<number, string>];
    return { is: "link", of: key, sides: [[...x.values()], [...y.values()]], same: new Set([...x].flatMap(([id, name]) => (y.has(id) ? [small(name)] : []))) };
  });
  const sources = both.map((d) => [...new Set(d.claims.flatMap((c) => (c.source ? [c.source] : [])))]);

  const two = (list: string[][]) => [list[0] ?? [], list[1] ?? []] as const;
  const middle = [...properties.map((p) => line("property", p, said[0]?.get(p) ?? [], said[1]?.get(p) ?? [])), ...links]
    .filter((l) => l.sides.some((s) => s.length));
  const full = (l: Line) => l.sides.every((s) => s.length);
  return [
    line("name", "name", ...two(names)),
    line("number", "number", ...two(numbers)),
    ...middle.filter(full), ...middle.filter((l) => !full(l)),
    line("source", "source", ...two(sources))
  ].filter((l) => l.sides.some((s) => s.length));
}
