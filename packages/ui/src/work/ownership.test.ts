import type { Held, Ownership, Tie } from "@osint/client";
import { expect, test } from "vitest";
import type { T } from "../app/text";
import { type Lang, translate } from "../i18n";
import { CARD, chart, kept, nextCard, sharesOf, shareText, surest } from "./ownership";

const said = (share: string | null, to: number | null = null, confidence: Held["confidence"] = "likely"): Held => ({ relation: "owned_by", share, period: { from: null, to }, source: "A", confidence });
const tie = (owner: number, owned: number, ...of: Held[]): Tie => ({ owned, owner, links: [owner * 100 + owned], said: of.length ? of : [said(null)], past: false, circle: false, skips: false });
const net = (about: number, ...ties: Tie[]): Ownership => ({ about, ties, past: 0, more: 0, entities: [...new Set([about, ...ties.flatMap((t) => [t.owner, t.owned])])] });

/** Samples points along a path. */
function along(path: string): [number, number][] {
  const out: [number, number][] = [];
  let at: [number, number] = [0, 0];
  for (const [, what, rest] of path.matchAll(/([MLQC])([^MLQC]*)/g)) {
    const n = (rest ?? "").trim().split(/\s+/).map(Number);
    let ways: [number, number][] = [at];
    for (let i = 0; i < n.length; i += 2) ways.push([n[i] ?? NaN, n[i + 1] ?? NaN]);
    const end = ways.at(-1) ?? at;
    for (let k = 1; what !== "M" && k <= 200; k++) {
      let w = ways;
      while (w.length > 1) w = w.slice(1).map(([x, y], i): [number, number] => { const [a, b] = w[i] ?? [x, y]; return [a + ((x - a) * k) / 200, b + ((y - b) * k) / 200]; });
      if (w[0]) out.push(w[0]);
    }
    at = end;
  }
  return out;
}

/** No overlaps, and no line behind an unrelated card. */
function apart(o: Ownership) {
  const { cards, lines, width, height } = chart(o);
  expect(cards.size).toBe(o.entities.length);
  const all = [...cards.values()];
  for (const [i, a] of all.entries()) {
    expect(a.x - CARD.width / 2 >= 0 && a.x + CARD.width / 2 <= width && a.y - CARD.height / 2 >= 0 && a.y + CARD.height / 2 <= height).toBe(true);
    for (const b of all.slice(i + 1)) expect(Math.abs(a.x - b.x) >= CARD.width || Math.abs(a.y - b.y) >= CARD.height, JSON.stringify([a, b])).toBe(true);
  }
  for (const { tie: t, path } of lines) {
    const others = [...cards].filter(([id]) => id !== t.owner && id !== t.owned);
    const [ends, points] = [[cards.get(t.owner), cards.get(t.owned)], along(path)];
    expect([points.at(-1)?.[0], points.at(-1)?.[1]]).toEqual([ends[1]?.x, (ends[1]?.y ?? 0) - CARD.height / 2]);
    for (const [x, y] of points) {
      if (!(x >= 0 && x <= width && y >= 0 && y <= height)) throw new Error(`outside: ${path}`);
      for (const [id, c] of others) if (Math.abs(c.x - x) < CARD.width / 2 && Math.abs(c.y - y) < CARD.height / 2) throw new Error(`${t.owner} > ${t.owned} passes behind ${id}: ${path}`);
    }
  }
  for (const [i, a] of lines.entries()) for (const b of lines.slice(i + 1)) expect(a.x !== b.x || a.y !== b.y).toBe(true);
}

test("a share reads as people write it", () => {
  const speak = (lang: Lang) => Object.assign((key: Parameters<T>[0], values?: Parameters<T>[1]) => translate(lang, key, values), { lang }) as T;
  const [en, uk] = [speak("en"), speak("uk")];
  expect([shareText(en, "12.5"), shareText(en, "25-50"), shareText(en, "0.0001")]).toEqual(["12.5%", "25–50%", "0.0001%"]);
  expect(shareText(uk, "12.5")).toBe("12,5\u00a0%");
});

test("a tie tells what holds now, or else what was", () => {
  expect(sharesOf(tie(1, 2, said("10"), said("10"), said("25-50", 9), said(null)), 10)).toEqual(["10"]);
  expect(sharesOf(tie(1, 2, said("25-50", 9), said("5", 3)), 10)).toEqual(["25-50", "5"]);
  expect(sharesOf(tie(1, 2), 10)).toEqual([]);
  expect(surest(tie(1, 2, said("1", null, "possible"), said("2", null, "confirmed")))).toBe("confirmed");
});

test("owners stand above what they own", () => {
  const o = net(3, tie(1, 2), tie(2, 3), tie(3, 4), tie(3, 5));
  const { cards, lines } = chart(o);
  for (const { tie: t } of lines) expect(cards.get(t.owner)?.y).toBeLessThan(cards.get(t.owned)?.y ?? 0);
  apart(o);
});

test("a circle, many of one, and one with itself all have a place", () => {
  const circle = net(1, tie(1, 2), tie(2, 3), tie(3, 1), tie(2, 1), tie(1, 1));
  expect(chart(circle).lines).toHaveLength(4);
  expect([...chart(circle).own.keys()]).toEqual([1]);
  apart(circle);
  apart(net(1, ...Array.from({ length: 60 }, (_, i) => tie(1, i + 2))));
  apart(net(1, ...Array.from({ length: 60 }, (_, i) => tie(i + 2, 1))));
  apart(net(1));
});

test("no line passes behind anybody else, whoever owns whom", () => {
  // The direct line to the top owner has to go around the levels in between.
  apart(net(3, tie(1, 2), tie(2, 3), tie(1, 3), tie(4, 3), tie(3, 5), tie(1, 5)));
  let seed = 7;
  const any = (n: number) => { seed = (seed * 48_271) % 2_147_483_647; return seed % n; };
  for (let round = 0; round < 150; round++) {
    const size = 2 + any(24);
    const pairs = new Map(Array.from({ length: 1 + any(size * 2) }, () => { const [a, b] = [1 + any(size), 1 + any(size)]; return [`${a} ${b}`, tie(a, b)]; }));
    apart(net(1, ...pairs.values()));
  }
});

test("what is hidden takes along what hung on it", () => {
  const o = kept(net(1, tie(2, 1), tie(3, 2), tie(1, 4)), (t) => t.owner !== 2);
  expect([o.entities, o.ties.map((t) => t.owner)]).toEqual([[1, 4], [1]]);
});

test("arrow keys go to the nearest card in their direction", () => {
  const { cards } = chart(net(2, tie(1, 2), tie(2, 3), tie(2, 4)));
  expect(["ArrowUp", "ArrowDown", "ArrowLeft", "Enter"].map((k) => nextCard(cards, 1, k))).toEqual([null, 2, null, null]);
  const [a, b] = [3, 4].toSorted((x, y) => (cards.get(x)?.x ?? 0) - (cards.get(y)?.x ?? 0)) as [number, number];
  expect([nextCard(cards, a, "ArrowRight"), nextCard(cards, b, "ArrowLeft"), nextCard(cards, b, "ArrowUp")]).toEqual([b, a, 2]);
});
