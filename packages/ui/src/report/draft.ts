// Report draft: citations and hidden items.
import type { Citable, Cited, Conclusion, EntityRow, LinkRow, Report, ReportItem } from "@osint/client";
import type { T } from "../app/text";

export const keyOf = (c: Cited): string => Object.entries(c).map(([kind, id]) => `${kind} ${id}`).join();
export const noConclusion = (): Conclusion => ({ text: "", odds: null, basis: null, why: "", evidence: [] });
export const isBlank = (r: Report) => !r.title && !r.summary && !r.open && !r.conclusions.length;

export type Inside = { entities: ReadonlyMap<number, EntityRow>; links: ReadonlyMap<number, LinkRow>; citable: Citable; merged: ReadonlyMap<number, EntityRow> };
export type Named = { type: string | null; name: string; more: string };

/** Label of a citation, `undefined` if it was deleted. */
export function called(t: T, c: Cited, s: Inside): Named | null {
  if ("entity" in c) {
    const e = s.entities.get(c.entity) ?? s.merged.get(c.entity);
    return e ? { type: e.type, name: e.display, more: t.named("type", e.type) } : null;
  }
  if ("link" in c) {
    const l = s.links.get(c.link);
    const [a, b] = [s.entities.get(l?.from ?? -1), s.entities.get(l?.to ?? -1)];
    return l && a && b ? { type: null, name: `${a.display} – ${b.display}`, more: t.named("relation", l.relation) } : null;
  }
  if ("capture" in c) {
    const p = s.citable.captures.find((x) => x.id === c.capture);
    return p ? { type: null, name: p.title || p.page, more: `${t("capture.one")}, ${t.moment(p.at)}` } : null;
  }
  const r = s.citable.runs.find((x) => x.id === c.run);
  return r ? { type: null, name: r.about ? `${r.source}: ${r.about}` : r.source, more: `${t(`outcome.${r.outcome}`)}, ${t.moment(r.at)}` } : null;
}

/** Toggles whether an item is hidden. */
export function leaveOut(r: Report, item: Pick<ReportItem, "entity" | "property">, out: boolean): Report {
  const { entity, property } = item;
  if (property === null) return { ...r, hidden: [...r.hidden.filter((id) => id !== entity), ...(out ? [entity] : [])] };
  return { ...r, hidden_facts: [...r.hidden_facts.filter((f) => f.entity !== entity || f.property !== property), ...(out ? [{ entity, property }] : [])] };
}

/** Hides everything that may be personal or point to a hidden person. */
export function leaveOutPersonal(r: Report, items: readonly ReportItem[]): Report {
  const found = items.filter((i) => !i.hidden && (i.personal || i.near));
  const whole = new Set([...r.hidden, ...found.flatMap((i) => (i.property === null ? [i.entity] : []))]);
  const facts = found.flatMap((i) => (i.property !== null && !whole.has(i.entity) ? [{ entity: i.entity, property: i.property }] : []));
  return { ...r, hidden: [...whole], hidden_facts: [...r.hidden_facts, ...facts] };
}

/** Moves an item up or down. */
export function moved<X>(list: readonly X[], from: number, to: number): X[] {
  const next = [...list];
  next.splice(to, 0, ...next.splice(from, 1));
  return next;
}
