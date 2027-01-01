import type { ClaimRow, EntityRow, LinkRow } from "@osint/client";

/** Shared infrastructure flag, same name as in the engine. */
export const USED_BY_MANY = "used_by_many";
export const isNot = (c: { value: string | null }) => c.value?.toLowerCase() === "no";

/** Number of registered domains that suggests shared hosting. */
export const MANY_NAMES = 10;

/** Approximate registrable domain, handles `com.ua` and `co.uk`. */
const registered = (name: string) => {
  const parts = name.split(".");
  return parts.slice(/^(com?|net?|org?|gov|edu|ac|mil|in)\.[a-z]{2}$/.test(parts.slice(-2).join(".")) ? -3 : -2).join(".");
};

export function namesAt(entity: EntityRow, links: readonly LinkRow[], entities: ReadonlyMap<number, EntityRow>): number {
  if (entity.type !== "ip") return 0;
  const others = links.map((l) => entities.get(l.from === entity.id ? l.to : l.from));
  return new Set(others.flatMap((e) => (e?.type === "domain" ? [registered(e.value)] : []))).size;
}

export type Value = { value: string; claims: ClaimRow[] };
export type Fact = { property: string; values: Value[]; disagree: boolean };

/** Verdict from the latest lookup of a source. */
export type Verdict = { source: string; at: number; says: Map<string, ClaimRow[]> };

/** Latest verdict per source, newest first. */
export function verdicts(claims: readonly ClaimRow[]): Verdict[] {
  const bySource = Map.groupBy(claims.filter((c) => c.verdict && c.property !== null), (c) => c.source ?? c.maker);
  return [...bySource].map(([source, all]) => {
    const last = all.reduce((a, b) => (b.fetched_at > a.fetched_at || (b.fetched_at === a.fetched_at && b.id > a.id) ? b : a));
    return { source, at: last.fetched_at, says: Map.groupBy(all.filter((c) => c.run === last.run), (c) => c.property as string) };
  }).toSorted((a, b) => b.at - a.at || a.source.localeCompare(b.source));
}

/**
 * Groups claims by property. It is a conflict if each source gives one value and all differ. A source with
 * several values (e.g. domain status) doesn't contradict one with fewer.
 */
export function facts(claims: readonly ClaimRow[]): Fact[] {
  const all = new Map<string, Map<string, ClaimRow[]>>();
  for (const c of claims) {
    if (c.property === null || c.value === null || c.verdict) continue;
    const values = all.get(c.property) ?? new Map<string, ClaimRow[]>();
    values.set(c.value, [...(values.get(c.value) ?? []), c]);
    all.set(c.property, values);
  }
  return [...all].map(([property, values]) => {
    const said = new Map<string, Set<string>>();
    for (const [value, by] of values) {
      for (const c of by) {
        const who = c.source ?? c.maker;
        said.set(who, (said.get(who) ?? new Set()).add(value));
      }
    }
    const single = [...said.values()].filter((v) => v.size === 1).map((v) => [...v][0]);
    return {
      property,
      values: [...values].map(([value, by]) => ({ value, claims: by })),
      disagree: said.size > 1 && single.length === said.size && new Set(single).size > 1
    };
  });
}
