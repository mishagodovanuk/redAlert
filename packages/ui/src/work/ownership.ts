import type { Confidence, LinkRow, Ownership, Share, Tie } from "@osint/client";
import type { T } from "../app/text";
import { GAP, hierarchy } from "../graph/place";

/** Owned-to-owner relations, same as in the engine. */
export const HOLDS = ["owned_by", "controlled_by", "subsidiary_of"];
const OWNS = new Set([...HOLDS, "ultimate_parent"]);
export const isOwning = (l: LinkRow) => OWNS.has(l.relation);

/** Display form of `12.5` or `25-50`. */
export function shareText(t: T, share: Share): string {
  const number = new Intl.NumberFormat(t.lang, { maximumFractionDigits: 4 });
  return t("owners.percent", { share: share.split("-").map((n) => number.format(Number(n))).join("–") });
}

/** Distinct shares, current ones first. */
export function sharesOf(tie: Tie, now: number): Share[] {
  const holds = tie.said.filter((h) => h.period.to == null || h.period.to >= now);
  return [...new Set((holds.length ? holds : tie.said).flatMap((h) => h.share ?? []))];
}

const SURE: Confidence[] = ["possible", "likely", "confirmed"];
export const surest = (tie: Tie): Confidence => tie.said.reduce<Confidence>((a, h) => (SURE.indexOf(h.confidence) > SURE.indexOf(a) ? h.confidence : a), "possible");

/** Drops everything no longer connected to the centre. */
export function kept(all: Ownership, keep: (t: Tie) => boolean): Ownership {
  const ties = all.ties.filter(keep);
  const near = new Map<number, number[]>();
  for (const t of ties) for (const [a, b] of [[t.owned, t.owner], [t.owner, t.owned]] as const) near.set(a, [...(near.get(a) ?? []), b]);
  const seen = new Set([all.about]);
  for (const id of seen) for (const n of near.get(id) ?? []) seen.add(n);
  return { ...all, entities: all.entities.filter((id) => seen.has(id)), ties: ties.filter((t) => seen.has(t.owned)) };
}

export const CARD = { width: 176, height: 46 };
const COLUMN = 204;
const ROW = 112;
const EDGE = 44;

type Point = { x: number; y: number };
export type Line = { tie: Tie; path: string } & Point;
export type Chart = { width: number; height: number; cards: Map<number, Point>; lines: Line[]; own: Map<number, Tie> };

const round = (n: number) => Math.round(n * 10) / 10;

/** Orthogonal path with rounded corners. */
function bent(points: Point[]): string {
  const way = points.filter((p, i) => i === 0 || p.x !== points[i - 1]?.x || p.y !== points[i - 1]?.y);
  return way.map((p, i) => {
    const [a, b] = [way[i - 1], way[i + 1]];
    if (!a) return `M${p.x} ${p.y}`;
    if (!b) return `L${p.x} ${p.y}`;
    const near = (o: Point) => {
      const r = Math.min(9, Math.hypot(o.x - p.x, o.y - p.y) / 2);
      return `${round(p.x + Math.sign(o.x - p.x) * r)} ${round(p.y + Math.sign(o.y - p.y) * r)}`;
    };
    return `L${near(a)}Q${p.x} ${p.y} ${near(b)}`;
  }).join("");
}

/**
 * Layout of the ownership tree, owners on top. Positions are centres. Lines are routed around unrelated
 * cards, otherwise they would suggest a chain. Back edges go around the side.
 */
export function chart({ entities, ties }: Ownership): Chart {
  const between = ties.filter((t) => t.owned !== t.owner);
  const at = hierarchy(entities, between.map((t) => [t.owner, t.owned] as const), { x: 0, y: 0 });
  const points = [...at].map(([id, p]) => [id, { x: (p.x / (GAP * 1.4)) * COLUMN, y: (p.y / GAP) * ROW }] as const);
  const left = points.reduce((n, [, p]) => Math.min(n, p.x), Infinity);
  const top = points.reduce((n, [, p]) => Math.min(n, p.y), Infinity);
  const [wide, half] = [CARD.width / 2, CARD.height / 2];
  const cards = new Map(points.map(([id, p]) => [id, { x: round(p.x - left + wide + EDGE), y: round(p.y - top + half + EDGE) }]));
  const all = [...cards.values()];
  let right = all.reduce((n, c) => Math.max(n, c.x + wide), 0);
  const bottom = all.reduce((n, c) => Math.max(n, c.y + half), 0);

  const owners = Map.groupBy(between, (t) => t.owned);
  const holdings = Map.groupBy(between, (t) => t.owner);
  const words: Point[] = [];
  /** Moves overlapping labels down. */
  const free = (p: Point): Point => {
    let y = p.y;
    for (let n = 0; n < 8 && words.some((w) => Math.abs(w.x - p.x) < 70 && Math.abs(w.y - y) < 19); n++) y += 19;
    words.push({ x: p.x, y });
    return { x: p.x, y };
  };
  let back = 0;
  const lines = between.flatMap((tie): Line[] => {
    const [from, to] = [cards.get(tie.owner), cards.get(tie.owned)];
    if (!from || !to) return [];
    const [y1, y2] = [from.y + half, to.y - half];
    if (from.y >= to.y) {
      const beside = all.filter((c) => c.y + half >= y2 && c.y - half <= y1);
      const out = round(beside.reduce((n, c) => Math.max(n, c.x + wide), 0) + 48 + 12 * back++);
      right = Math.max(right, out + 40);
      const path = bent([{ x: from.x, y: y1 }, { x: from.x, y: y1 + 22 }, { x: out, y: y1 + 22 }, { x: out, y: y2 - 32 }, { x: to.x, y: y2 - 32 }, { x: to.x, y: y2 }]);
      return [{ tie, path, ...free({ x: out, y: round((from.y + to.y) / 2) }) }];
    }
    // Place the label at the end that isn't shared with other lines.
    const alone = owners.get(tie.owned)?.length === 1 ? { x: to.x, y: y2 - 18 } : holdings.get(tie.owner)?.length === 1 ? { x: from.x, y: y1 + 14 } : null;
    const inWay = all.filter((c) => c.y + half > y1 && c.y - half < y2);
    if (!inWay.length) {
      const middle = round((y1 + y2) / 2);
      return [{ tie, path: `M${from.x} ${y1}C${from.x} ${middle} ${to.x} ${middle} ${to.x} ${y2}`, ...free(alone ?? { x: round((from.x + to.x) / 2), y: middle }) }];
    }
    const open = (x: number) => inWay.every((c) => Math.abs(c.x - x) > wide + 6);
    const detour = (x: number) => Math.abs(x - from.x) + Math.abs(x - to.x);
    const beside = (COLUMN - CARD.width) / 2;
    // There is always room next to the outermost card.
    const x = [from.x, to.x, ...inWay.flatMap((c) => [c.x - wide - beside, c.x + wide + beside])].filter(open).reduce((a, b) => (detour(b) < detour(a) ? b : a), Infinity);
    const above = round((y1 + inWay.reduce((n, c) => Math.min(n, c.y - half), Infinity)) / 2);
    const below = round((y2 + inWay.reduce((n, c) => Math.max(n, c.y + half), 0)) / 2);
    right = Math.max(right, x);
    const path = bent([{ x: from.x, y: y1 }, { x: from.x, y: above }, { x, y: above }, { x, y: below }, { x: to.x, y: below }, { x: to.x, y: y2 }]);
    return [{ tie, path, ...free(alone ?? { x: round((x + to.x) / 2), y: below }) }];
  });
  const own = new Map(ties.flatMap((t) => (t.owned === t.owner ? [[t.owned, t] as const] : [])));
  return { width: right + EDGE, height: bottom + EDGE, cards, lines, own };
}

/** Keyboard navigation: nearest card in a direction. */
export function nextCard(cards: Chart["cards"], from: number, key: string): number | null {
  const step = { ArrowUp: [0, -1], ArrowDown: [0, 1], ArrowLeft: [-1, 0], ArrowRight: [1, 0] }[key];
  const here = cards.get(from);
  if (!step || !here) return null;
  const [sx = 0, sy = 0] = step;
  let best: number | null = null;
  let least = Infinity;
  for (const [id, c] of cards) {
    const [dx, dy] = [c.x - here.x, c.y - here.y];
    const ahead = dx * sx + dy * sy;
    const aside = Math.abs(dx * sy + dy * sx);
    // Left and right only move within a level.
    if (id === from || ahead <= 1 || (sx && aside > ahead)) continue;
    // Prefer alignment over distance.
    const far = ahead + 3 * aside;
    if (far < least) [best, least] = [id, far];
  }
  return best;
}
