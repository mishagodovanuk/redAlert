// Categories are stored as paths: "Domains/Certificates".
import type { T } from "../app/text";

type Speaks = Pick<T, "named" | "lang">;
export type Branch = { id: string; count: number; parts: { id: string; count: number }[] };

export const topOf = (c: string) => c.split("/", 1)[0] ?? c;
/** Same category or a descendant. */
export const within = (c: string, parent: string) => c === parent || c.startsWith(`${parent}/`);

/** Translated path. With `last`, only the last segment. */
export function nameOf(t: Speaks, c: string, last = false): string {
  const names = c.split("/").map((p) => t.named("category", p.trim()));
  return last ? (names.at(-1) ?? c) : names.join(" / ");
}

/** Category tree with counts. Sources in several subcategories count once in the parent. */
export function tree(sources: { categories: string[] }[], t: Speaks): Branch[] {
  const tops = new Map<string, { count: number; parts: Map<string, number> }>();
  for (const s of sources) {
    for (const id of new Set(s.categories.map(topOf))) {
      const top = tops.get(id) ?? { count: 0, parts: new Map() };
      top.count++;
      tops.set(id, top);
    }
    for (const c of new Set(s.categories)) {
      if (!c.includes("/")) continue;
      const parts = tops.get(topOf(c))?.parts;
      parts?.set(c, (parts.get(c) ?? 0) + 1);
    }
  }
  const order = new Intl.Collator(t.lang);
  const sorted = <X extends { id: string }>(all: X[]) => all
    .map((x) => [nameOf(t, x.id, true), x] as const)
    .toSorted(([a], [b]) => order.compare(a, b))
    .map(([, x]) => x);
  return sorted([...tops].map(([id, { count, parts }]) => ({ id, count, parts: sorted([...parts].map(([p, n]) => ({ id: p, count: n }))) })));
}

/** Stored form of a translated path: "Домени / Нове" becomes "Domains/Нове". */
export function meant(t: Speaks, typed: string, known: string[]): string {
  const segments = new Map(known.flatMap((c) => c.split("/")).map((p) => [t.named("category", p.trim()).toLowerCase(), p.trim()]));
  return typed.split("/").map((p) => p.trim()).filter(Boolean).map((p) => segments.get(p.toLowerCase()) ?? p).join("/");
}

/** Renames a category and its descendants, or removes it without a new name. */
export const renamed = (all: string[], from: string, to: string | null) =>
  all.flatMap((c) => (within(c, from) ? (to === null ? [] : [to + c.slice(from.length)]) : [c]));
