import type { Dated, EntityRow, LinkRow, Period } from "@osint/client";
import { expect, test } from "vitest";
import { picture } from "../graph/collapse";
import { begin, certain, counts, DAY, endOfDay, fits, moments, narrow, sight, span, steps } from "./time";

const day = (text: string) => Date.parse(text);
const entity = (id: number, type = "domain") => ({ id, type, value: `v${id}`, display: `v${id}`, support: { confidence: "likely", sources: 1, origins: 1 }, notes: 0, tags: 0, shared: false }) as EntityRow;
const link = (id: number, from: number, to: number, relation = "x", confidence = "likely") => ({ id, from, to, relation, support: { confidence, sources: 1, origins: 1 } }) as LinkRow;
const about = (id: number, of: { entity?: number; link?: number }, from: number | null, to: number | null = null) => ({ id, entity: of.entity ?? null, link: of.link ?? null, property: null, value: null, period: { from, to } }) as Dated;
const map = <X extends { id: number }>(list: X[]) => new Map(list.map((x) => [x.id, x]));

test("a period fits if any of it is in the range", () => {
  const range = { from: 10, to: 20 };
  const cases: [number | null, number | null, boolean, boolean][] = [
    [null, 9, false, false], [null, 10, true, true], [20, null, true, true], [21, null, false, false],
    [5, 30, true, false], [5, 9, false, false], [12, 13, true, true], [5, null, true, false]
  ];
  for (const [from, to, held, began] of cases) expect([fits({ from, to }, range, false), fits({ from, to }, range, true)], `${from} ${to}`).toEqual([held, began]);
  expect(fits({ from: 5, to: 6 }, { from: null, to: 7 }, false)).toBe(true);
  expect(fits({ from: 5, to: 6 }, { from: 7, to: null }, false)).toBe(false);
});

test("a range leaves out what is dated elsewhere, and never what has no date", () => {
  const entities = map([1, 2, 3, 4, 5, 6, 7].map((i) => entity(i)));
  const links = [link(1, 1, 2), link(2, 1, 3), link(3, 1, 4), link(4, 5, 3)];
  const dates = [about(1, { link: 1 }, 10, 12), about(2, { link: 1 }, 50), about(3, { link: 2 }, 30), about(4, { entity: 6 }, 30), about(5, { entity: 1 }, 1, 2)];
  const s = sight(entities, links, dates, { from: 40, to: 60 }, true);
  // 1: old date of its own, but a matching link. 3: one dated link and one without a date.
  expect([[...s.out], [...s.outLinks]]).toEqual([[6], [2]]);
  expect([[...s.undated], [...s.undatedLinks]]).toEqual([[3, 4, 5, 7], [3, 4]]);
  // Without a range everything is visible, and undated items are still reported.
  const all = sight(entities, links, dates, null, false);
  expect([all.out.size, all.outLinks.size, [...all.undated], [...all.undatedLinks]]).toEqual([0, 0, [4, 5, 7], [3, 4]]);
});

test("a collection keeps its name and place when only some of it is left", () => {
  const entities = map([entity(1), ...Array.from({ length: 10 }, (_, i) => entity(i + 2, "ip"))]);
  const links = map([...Array.from({ length: 10 }, (_, i) => link(i + 1, 1, i + 2)), link(11, 1, 5, "y", "confirmed")]);
  const all = picture(entities, links, { groupAt: 10, opened: new Set(), alone: new Set(), confirmedOnly: false });
  const dates = [...links.keys()].map((i) => about(i, { link: i }, i === 11 ? 1 : i * DAY));
  const s = sight(entities, links.values(), dates, { from: 9 * DAY, to: null }, true);
  const left = narrow(all, s, links);
  expect(left.nodes.map((n) => [n.key, n.members])).toEqual([["1", [1]], ["c2", [10, 11]]]);
  expect(left.lines).toEqual([{ key: "1>c2", from: "1", to: "c2", links: [9, 10], confidence: "likely", relations: ["x"] }]);
  // Same object, so the graph isn't redrawn.
  expect(narrow(all, sight(entities, links.values(), dates, null, false), links)).toBe(all);
});

test("what several sources say happened once", () => {
  const entities = map([entity(1), entity(2)]);
  const list = moments(entities, new Set([7]), [about(3, { entity: 1 }, 20), about(4, { entity: 1 }, 20), about(5, { link: 7 }, null, 10), about(6, { link: 8 }, 1), about(7, { entity: 9 }, 1)]);
  expect(list.map((m) => [m.at, m.of.id])).toEqual([[10, 5], [20, 3]]);
});

test("steps are whole days, weeks from Monday, months and years, and cover everything", () => {
  const iso = (list: number[]) => list.map((ms) => new Date(ms).toISOString().slice(0, 10));
  expect(iso(steps(day("2026-11-12"), endOfDay(day("2026-11-14")), 100).edges)).toEqual(["2026-11-12", "2026-11-13", "2026-11-14", "2026-11-15"]);
  expect(iso(steps(day("2026-11-12"), endOfDay(day("2026-11-24")), 4).edges)).toEqual(["2026-11-09", "2026-11-16", "2026-11-23", "2026-11-30"]);
  const months = steps(day("2025-11-20"), day("2026-02-01"), 5);
  expect([iso(months.edges), months.unit]).toEqual([["2025-11-01", "2025-12-01", "2026-01-01", "2026-02-01", "2026-03-01"], "month"]);
  expect(iso(steps(day("1969-05-05"), day("1972-05-05"), 4).edges)).toEqual(["1969-01-01", "1970-01-01", "1971-01-01", "1972-01-01", "1973-01-01"]);
  for (const [from, to] of [["1800-01-01", "2199-12-31"], ["1999-12-31", "2000-03-01"], ["2026-01-01", "2026-01-01"]] as const) {
    for (const most of [1, 3, 10, 40, 120]) {
      const { edges } = steps(day(from), endOfDay(day(to)), most);
      expect(edges[0]).toBeLessThanOrEqual(day(from));
      expect(edges.at(-1)).toBeGreaterThan(endOfDay(day(to)));
      expect(edges.length - 1).toBeLessThanOrEqual(Math.max(most, 8));
      expect(edges).toEqual([...new Set(edges)].toSorted((a, b) => a - b));
    }
  }
});

test("every moment is counted in one step, and dates that mean never do not stretch the time", () => {
  const entities = map([1, 2, 3, 4].map((i) => entity(i)));
  const list = moments(entities, new Set(), [about(1, { entity: 1 }, day("2026-11-12")), about(2, { entity: 2 }, endOfDay(day("2026-11-12"))), about(3, { entity: 3 }, day("2026-11-13")), about(4, { entity: 4 }, day("9999-12-31")), about(5, { entity: 4 }, day("0001-01-01"))]);
  const view = span(list);
  if (!view) throw new Error("no time");
  // Single days get padding.
  expect([view.to - view.from + 1 >= 14 * DAY, view.to - view.from + 1 < 18 * DAY]).toEqual([true, true]);
  const { edges } = steps(view.from, view.to, 100);
  expect(counts(list, edges).filter((n) => n.sure || n.perhaps)).toEqual([{ sure: 2, perhaps: 0 }, { sure: 1, perhaps: 0 }]);
  expect(span([])).toBeNull();
});

const known = (from: string | null, to: string | null, from_within: Period["from_within"] = null, to_within: Period["to_within"] = null): Period =>
  ({ from: from && day(from), to: to && endOfDay(day(to)), from_within, to_within }) as Period;

test("a month or year counts as every day in it", () => {
  const period = known("2019-03-01", "2021-12-31", "month", "year");
  const month = (text: string) => ({ from: day(`${text}-01`), to: endOfDay(day(`${text}-28`)) });
  expect(["2019-02", "2019-03", "2019-06", "2021-12", "2022-01"].map((m) => fits(period, month(m), false))).toEqual([false, true, true, true, false]);
  expect(["2019-02", "2019-03", "2019-06"].map((m) => fits(period, month(m), true))).toEqual([false, true, false]);
  expect(certain(period)).toEqual({ from: endOfDay(day("2019-03-31")), to: day("2021-01-01") });
  // Only the end is known: it happened at some time in that year.
  expect(begin(known(null, "2021-12-31", null, "year"))).toEqual({ first: day("2021-01-01"), last: endOfDay(day("2021-12-31")) });
  // It cannot start after it ended.
  expect(begin(known("2019-01-01", "2019-05-04", "year"))).toEqual({ first: day("2019-01-01"), last: endOfDay(day("2019-05-04")) });
  expect(begin(known("0050-02-01", null, "month"))).toEqual({ first: day("0050-02-01"), last: endOfDay(day("0050-02-28")) });
  expect(begin({})).toBeNull();
});

test("an event of an unknown day is no certain event of any bar, unless the bar holds all of it", () => {
  const entities = map([entity(1), entity(2)]);
  const dated = (id: number, of: number, period: Period) => ({ ...about(id, { entity: of }, null), period });
  const list = moments(entities, new Set(), [dated(1, 1, known("2019-01-01", "2019-12-31", "year", "year")), dated(2, 2, known("2019-02-03", "2019-02-03"))]);
  const months = Array.from({ length: 14 }, (_, i) => Date.UTC(2018, 11 + i));
  const bars = counts(list, months);
  expect(bars.map((b) => b.perhaps)).toEqual([0, ...Array(12).fill(1)]);
  expect(bars.map((b) => b.sure)).toEqual([0, 0, 1, ...Array(10).fill(0)]);
  expect(counts(list, [Date.UTC(2019, 0), Date.UTC(2020, 0)])).toEqual([{ sure: 2, perhaps: 0 }]);
  expect(span(list)).toEqual({ from: day("2019-01-01"), to: endOfDay(day("2019-12-31")) });
  // An end is part of the time once it is over.
  const ends = moments(entities, new Set(), [dated(1, 1, known("2019-01-01", "2021-12-31"))]);
  expect([day("2023-01-01"), day("2020-01-01")].map((now) => span(ends, now)?.to)).toEqual([endOfDay(day("2021-12-31")), endOfDay(day("2019-01-08"))]);
});
