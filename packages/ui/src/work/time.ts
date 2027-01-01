// Timeline calculations, all in UTC like the sources.
import type { Dated, EntityRow, LinkRow, Period } from "@osint/client";
import { type Picture, strongest } from "../graph/collapse";

export const DAY = 86_400_000;
/** Inclusive range of days. A missing end is open. */
export type Range = { from: number | null; to: number | null };
const ALWAYS: Range = { from: null, to: null };

export const dayOf = (ms: number) => Math.floor(ms / DAY) * DAY;
export const endOfDay = (ms: number) => dayOf(ms) + DAY - 1;

/** Valid at any time in the range or, with `began`, started in it. */
export function fits(p: Period, r: Range, began: boolean): boolean {
  const [from, to] = began ? [p.from ?? p.to, p.from ?? p.to] : [p.from, p.to];
  return (from == null || r.to == null || from <= r.to) && (to == null || r.from == null || to >= r.from);
}

/** `out`: outside the range. Undated items are never hidden for that alone. */
export type Sight = { out: ReadonlySet<number>; outLinks: ReadonlySet<number>; undated: ReadonlySet<number>; undatedLinks: ReadonlySet<number> };

/**
 * Links are visible if any of their periods match, together with both ends. Entities are visible if one of
 * their dates or links matches. With only non-matching dates they are hidden, unless an undated link keeps
 * them.
 */
export function sight(entities: ReadonlyMap<number, EntityRow>, links: Iterable<LinkRow>, dates: readonly Dated[], range: Range | null, began: boolean): Sight {
  const r = range ?? ALWAYS;
  const [own, ofLink] = [new Map<number, boolean>(), new Map<number, boolean>()];
  for (const d of dates) {
    const [of, id] = d.link === null ? [own, d.entity] : [ofLink, d.link];
    if (id !== null) of.set(id, (of.get(id) ?? false) || fits(d.period, r, began));
  }
  const [lit, loose, bound] = [new Set<number>(), new Set<number>(), new Set<number>()];
  const [outLinks, undatedLinks] = [new Set<number>(), new Set<number>()];
  for (const l of links) {
    const fit = ofLink.get(l.id);
    const mark = fit === undefined ? loose : fit ? lit : bound;
    mark.add(l.from).add(l.to);
    if (fit === undefined) undatedLinks.add(l.id);
    else if (!fit) outLinks.add(l.id);
  }
  const [out, undated] = [new Set<number>(), new Set<number>()];
  for (const id of entities.keys()) {
    const fit = own.get(id);
    if (fit || lit.has(id)) continue;
    if (fit === false || (bound.has(id) && !loose.has(id))) out.add(id);
    else undated.add(id);
  }
  return { out, outLinks, undated, undatedLinks };
}

/** Filters the collapsed graph. Collections keep their id and position. */
export function narrow(p: Picture, { out, outLinks }: Sight, links: ReadonlyMap<number, LinkRow>): Picture {
  if (!out.size && !outLinks.size) return p;
  const left = <X,>(of: X[], gone: ReadonlySet<X>) => (of.some((x) => gone.has(x)) ? of.filter((x) => !gone.has(x)) : of);
  const nodes = p.nodes.flatMap((n) => {
    const members = left(n.members, out);
    return members === n.members ? [n] : members.length ? [{ ...n, members }] : [];
  });
  const lines = p.lines.flatMap((line) => {
    const ids = line.links.filter((i) => {
      const l = links.get(i);
      return l && !outLinks.has(i) && !out.has(l.from) && !out.has(l.to);
    });
    if (ids.length === line.links.length) return [line];
    const rows = ids.flatMap((i) => links.get(i) ?? []);
    return rows.length ? [{ ...line, links: ids, confidence: strongest(rows), relations: [...new Set(rows.map((l) => l.relation))] }] : [];
  });
  return { nodes, lines, keyOf: p.keyOf };
}

/** Event with its claims. `at` is the start, or the end if there is no start. */
export type Moment = { at: number; of: Dated };

/** Events in chronological order. */
export function moments(entities: ReadonlyMap<number, unknown>, links: ReadonlySet<number>, dates: readonly Dated[]): Moment[] {
  const seen = new Set<string>();
  const list: Moment[] = [];
  for (const d of dates) {
    const at = d.period.from ?? d.period.to;
    if (at == null || (d.link === null ? !entities.has(d.entity ?? -1) : !links.has(d.link))) continue;
    const key = JSON.stringify([d.entity, d.link, d.property, d.value, d.period.from, d.period.to]);
    if (seen.has(key)) continue;
    seen.add(key);
    list.push({ at, of: d });
  }
  return list.toSorted((a, b) => a.at - b.at || a.of.id - b.of.id);
}

// ---- Scale

/** Bar width: days, weeks (from Monday) or months. */
type Unit = { days: number } | { months: number };
const UNITS: Unit[] = [{ days: 1 }, { days: 7 }, { months: 1 }, { months: 3 }, { months: 12 }, { months: 60 }, { months: 120 }, { months: 600 }];
const MONDAY = 4 * DAY;
/** Ignore dates outside these years, they are errors or mean "never". */
export const EARLIEST = Date.UTC(1800, 0);
export const LATEST = Date.UTC(2200, 0) - 1;

function floor(ms: number, unit: Unit): number {
  if ("days" in unit) {
    const size = unit.days * DAY;
    const shift = unit.days === 7 ? MONDAY : 0;
    return Math.floor((ms - shift) / size) * size + shift;
  }
  const d = new Date(ms);
  const month = Math.floor((d.getUTCFullYear() * 12 + d.getUTCMonth()) / unit.months) * unit.months;
  return Date.UTC(Math.floor(month / 12), month % 12);
}
const next = (ms: number, unit: Unit) => ("days" in unit ? ms + unit.days * DAY : floor(ms + (unit.months * 31 + 3) * DAY, unit));

/** Bar boundaries, as fine as possible with at most `most` bars. */
export function steps(from: number, to: number, most: number): { edges: number[]; unit: "day" | "month" | "year" } {
  for (const [i, unit] of UNITS.entries()) {
    const size = "days" in unit ? unit.days : unit.months * 30.4;
    if ((to - from) / DAY / size > most && i < UNITS.length - 1) continue;
    const edges = [floor(from, unit)];
    while ((edges.at(-1) as number) <= to) edges.push(next(edges.at(-1) as number, unit));
    if (edges.length - 1 > Math.max(2, most) && i < UNITS.length - 1) continue;
    return { edges, unit: "days" in unit ? "day" : unit.months < 12 ? "month" : "year" };
  }
  return { edges: [from, to + 1], unit: "day" };
}

/** Range of all events, padded if it is short. */
export function span(list: readonly Moment[]): { from: number; to: number } | null {
  const known = list.filter((m) => m.at >= EARLIEST && m.at <= LATEST);
  const [first, last] = [known[0], known.at(-1)];
  if (!first || !last) return null;
  const air = Math.max(0, Math.ceil((14 * DAY - (last.at - first.at)) / DAY / 2)) * DAY;
  return { from: dayOf(first.at) - air, to: endOfDay(last.at) + air };
}

/** Distinct entities per bar. */
export function counts(list: readonly Moment[], edges: readonly number[]): number[] {
  const bins = edges.slice(1).map(() => new Set<string>());
  let i = 0;
  for (const { at, of } of list) {
    if (at < (edges[0] as number)) continue;
    while (i < bins.length && at >= (edges[i + 1] as number)) i++;
    if (i === bins.length) break;
    bins[i]?.add(of.link === null ? `e${of.entity}` : `l${of.link}`);
  }
  return bins.map((b) => b.size);
}
