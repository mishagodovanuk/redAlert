// Timeline calculations, all in UTC like the sources.
import type { Dated, EntityRow, LinkRow, Period, Within } from "@osint/client";
import { type Picture, strongest } from "../graph/collapse";

export const DAY = 86_400_000;
/** Inclusive range of days. A missing end is open. */
export type Range = { from: number | null; to: number | null };
const ALWAYS: Range = { from: null, to: null };

export const dayOf = (ms: number) => Math.floor(ms / DAY) * DAY;
export const endOfDay = (ms: number) => dayOf(ms) + DAY - 1;

/** First and last moment of the month or year around `at`. */
function around(at: number, within: Within | null | undefined): { first: number; last: number } {
  if (!within) return { first: at, last: at };
  const d = new Date(at);
  const [year, month] = [d.getUTCFullYear(), d.getUTCMonth()];
  // Date.UTC takes years below 100 for 19xx.
  const start = (months: number) => new Date(0).setUTCFullYear(year, months, 1);
  return within === "month" ? { first: start(month), last: start(month + 1) - 1 } : { first: start(0), last: start(12) - 1 };
}

/** First and last possible start, or end if the start is not known. */
export function begin({ from, to, from_within, to_within }: Period): { first: number; last: number } | null {
  if (from != null) return { first: from, last: Math.min(around(from, from_within).last, to ?? Infinity) };
  return to == null ? null : { first: around(to, to_within).first, last: to };
}

/** Last possible start and first possible end. In between, the period is certain. */
export const certain = ({ from, to, from_within, to_within }: Period) => ({
  from: from == null ? null : around(from, from_within).last,
  to: to == null ? null : around(to, to_within).first
});

/** May be valid at any time in the range or, with `began`, may have started in it. */
export function fits(p: Period, r: Range, began: boolean): boolean {
  const start = began ? begin(p) : null;
  const [from, to] = start ? [start.first, start.last] : [p.from, p.to];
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

/** Event with its claims, somewhere from `at` to `last`. It is the start, or the end if there is no start. */
export type Moment = { at: number; last: number; of: Dated };

/** Events in chronological order. */
export function moments(entities: ReadonlyMap<number, unknown>, links: ReadonlySet<number>, dates: readonly Dated[]): Moment[] {
  const seen = new Set<string>();
  const list: Moment[] = [];
  for (const d of dates) {
    const start = begin(d.period);
    if (!start || (d.link === null ? !entities.has(d.entity ?? -1) : !links.has(d.link))) continue;
    const key = JSON.stringify([d.entity, d.link, d.property, d.value, d.period.from, d.period.to, d.period.from_within, d.period.to_within]);
    if (seen.has(key)) continue;
    seen.add(key);
    list.push({ at: start.first, last: start.last, of: d });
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

/** Range of all events, padded if it is short. Ends of periods count once they are over. */
export function span(list: readonly Moment[], now = Date.now()): { from: number; to: number } | null {
  const known = list.filter((m) => m.at >= EARLIEST && m.last <= LATEST);
  const first = known[0]?.at;
  if (first === undefined) return null;
  const last = known.reduce((most, { last: start, of }) => {
    const end = of.period.to ?? start;
    return Math.max(most, start, end <= now ? end : start);
  }, first);
  const air = Math.max(0, Math.ceil((14 * DAY - (last - first)) / DAY / 2)) * DAY;
  return { from: dayOf(first) - air, to: endOfDay(last) + air };
}

/** Distinct entities per bar. `perhaps`: the event may also belong to another bar. */
export function counts(list: readonly Moment[], edges: readonly number[]): { sure: number; perhaps: number }[] {
  const bins = edges.slice(1).map(() => ({ sure: new Set<string>(), perhaps: new Set<string>() }));
  const edge = (i: number) => edges[i] as number;
  let i = 0;
  for (const { at, last, of } of list) {
    if (last < edge(0)) continue;
    while (i < bins.length && at >= edge(i + 1)) i++;
    if (i === bins.length) break;
    const id = of.link === null ? `e${of.entity}` : `l${of.link}`;
    const sure = at >= edge(0) && last < edge(i + 1);
    if (sure) bins[i]?.sure.add(id);
    else for (let n = i; n < bins.length && last >= edge(n); n++) bins[n]?.perhaps.add(id);
  }
  return bins.map(({ sure, perhaps }) => ({ sure: sure.size, perhaps: [...perhaps].filter((id) => !sure.has(id)).length }));
}
