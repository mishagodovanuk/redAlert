// PNG export of the whole graph, independent of the camera.
import type { Confidence } from "@osint/client";
import type { ViewLine, ViewNode } from "./GraphView";
import { type Palette, icon, radiusOf, short } from "./icons";

export type Drawn = { nodes: ViewNode[]; lines: ViewLine[] };

/** Current content of the graph view, `null` if it isn't mounted. */
let drawn: Drawn | null = null;
export const show = (d: Drawn | null) => { drawn = d; };
export const onScreen = (): Drawn | null => (drawn?.nodes.length ? drawn : null);

/** Larger images can't be opened by many programs. */
const SIDE = 8000;
const POINTS = 40e6;
const SHARP = 2;
/** Margin for labels and the legend. */
const PAD = { x: 130, top: 60, bottom: 100 };
const LEAST = 460;
/** Skip labels below this size, they would be unreadable. */
const READABLE = 5;

export type Frame = { x: number; y: number; w: number; h: number; scale: number };

/** Exported area and pixels per graph unit. */
export function frame(nodes: readonly { x: number; y: number }[]): Frame {
  let [x1, y1, x2, y2] = [Infinity, Infinity, -Infinity, -Infinity];
  for (const n of nodes) {
    x1 = Math.min(x1, n.x); x2 = Math.max(x2, n.x);
    y1 = Math.min(y1, n.y); y2 = Math.max(y2, n.y);
  }
  const inner = x2 - x1 + 2 * PAD.x;
  const w = Math.max(inner, LEAST);
  const h = y2 - y1 + PAD.top + PAD.bottom;
  const scale = Math.min(SHARP, SIDE / w, SIDE / h, Math.sqrt(POINTS / (w * h)));
  return { x: x1 - PAD.x - (w - inner) / 2, y: y1 - PAD.top, w, h, scale };
}

type Point = { x: number; y: number };
/** Occupied rectangles in a grid, to avoid quadratic checks. */
export class Taken {
  #squares = new Map<string, [number, number, number, number][]>();
  *#of(x: number, y: number, w: number, h: number) {
    for (let i = Math.floor((x - w / 2) / 100); i <= Math.floor((x + w / 2) / 100); i++) {
      for (let j = Math.floor((y - h / 2) / 100); j <= Math.floor((y + h / 2) / 100); j++) yield `${i} ${j}`;
    }
  }
  /** x and y are the centre. */
  add(x: number, y: number, w: number, h: number) {
    for (const s of this.#of(x, y, w, h)) this.#squares.set(s, [...(this.#squares.get(s) ?? []), [x, y, w, h]]);
  }
  free(x: number, y: number, w: number, h: number): boolean {
    for (const s of this.#of(x, y, w, h)) {
      if (this.#squares.get(s)?.some(([x2, y2, w2, h2]) => Math.abs(x - x2) * 2 < w + w2 && Math.abs(y - y2) * 2 < h + h2)) return false;
    }
    return true;
  }
  /**
   * Free position for an edge label, as close to the middle as possible. Labels are dropped rather than
   * truncated.
   */
  on(a: Point, b: Point, w: number, h: number): Point | null {
    for (const part of [0.5, 0.42, 0.58, 0.34, 0.66, 0.26, 0.74]) {
      const [x, y] = [a.x + (b.x - a.x) * part, a.y + (b.y - a.y) * part];
      if (!this.free(x, y, w, h)) continue;
      this.add(x, y, w, h);
      return { x, y };
    }
    return null;
  }
}

const DASH: Record<Confidence, number[]> = { confirmed: [], likely: [8, 5], possible: [2, 4] };
const FONT = '"Segoe UI Variable Text", "Segoe UI", system-ui, sans-serif';

async function load(url: string): Promise<HTMLImageElement> {
  const i = new Image();
  i.src = url;
  await i.decode();
  return i;
}

/** `said` contains the translated legend. */
export async function picture({ nodes, lines }: Drawn, p: Palette, names: boolean, said: Record<Confidence, string>): Promise<Blob> {
  const f = frame(nodes);
  const canvas = document.createElement("canvas");
  canvas.width = Math.ceil(f.w * f.scale);
  canvas.height = Math.ceil(f.h * f.scale);
  const c = canvas.getContext("2d");
  if (!c) throw new Error("no canvas");
  const looks = nodes.map((n) => icon(n.type, n.group ? "group" : n.hub ? "hub" : "plain", p, n.marks, n.dye));
  const images = new Map(await Promise.all([...new Set(looks)].map(async (url) => [url, await load(url)] as const)));

  c.fillStyle = p.canvas;
  c.fillRect(0, 0, canvas.width, canvas.height);
  c.scale(f.scale, f.scale);
  c.translate(-f.x, -f.y);
  c.textAlign = "center";
  c.textBaseline = "middle";
  const write = (text: string, x: number, y: number, size: number, colour: string) => {
    if (!text || size * f.scale < READABLE) return;
    c.font = `${size}px ${FONT}`;
    const w = c.measureText(text).width;
    c.fillStyle = p.canvas;
    c.fillRect(x - w / 2 - 2, y - size * 0.65, w + 4, size * 1.3);
    c.fillStyle = colour;
    c.fillText(text, x, y);
  };
  const stroke = (confidence: Confidence, x1: number, y1: number, x2: number, y2: number) => {
    c.strokeStyle = p.edge;
    c.lineWidth = 1.2;
    c.setLineDash(DASH[confidence]);
    c.beginPath();
    c.moveTo(x1, y1);
    c.lineTo(x2, y2);
    c.stroke();
    c.setLineDash([]);
  };

  const at = new Map(nodes.map((n) => [n.key, n]));
  const ends = lines.flatMap((l) => {
    const [a, b] = [at.get(l.from), at.get(l.to)];
    return a && b && a !== b ? [{ l, a, b }] : [];
  });
  for (const { l, a, b } of ends) {
    const far = Math.hypot(b.x - a.x, b.y - a.y);
    const [ra, rb] = [radiusOf(a), radiusOf(b)];
    if (far <= ra + rb) continue;
    const [dx, dy] = [(b.x - a.x) / far, (b.y - a.y) / far];
    const tip = { x: b.x - dx * rb, y: b.y - dy * rb };
    c.globalAlpha = l.dim ? 0.4 : 1;
    stroke(l.confidence, a.x + dx * ra, a.y + dy * ra, tip.x - dx * 5, tip.y - dy * 5);
    c.fillStyle = p.edge;
    c.beginPath();
    c.moveTo(tip.x, tip.y);
    c.lineTo(tip.x - dx * 7 - dy * 3, tip.y - dy * 7 + dx * 3);
    c.lineTo(tip.x - dx * 7 + dy * 3, tip.y - dy * 7 - dx * 3);
    c.fill();
  }
  const sizeOf = (n: ViewNode) => (n.hub || n.group ? 12.5 : 11);
  const width = (text: string, size: number) => {
    c.font = `${size}px ${FONT}`;
    return c.measureText(text).width + 4;
  };
  if (names && 10 * f.scale >= READABLE) {
    const taken = new Taken();
    for (const n of nodes) {
      const [r, size] = [radiusOf(n), sizeOf(n)];
      taken.add(n.x, n.y, 2 * r, 2 * r);
      taken.add(n.x, n.y + r + 11, width(short(n.label), size), size * 1.3);
    }
    for (const { l, a, b } of ends) {
      const text = short(l.label);
      const spot = text ? taken.on(a, b, width(text, 10), 13) : null;
      c.globalAlpha = l.dim ? 0.4 : 1;
      if (spot) write(text, spot.x, spot.y, 10, p.thread);
    }
  }
  nodes.forEach((n, i) => {
    const r = radiusOf(n);
    c.globalAlpha = n.dim ? 0.4 : 1;
    c.fillStyle = p.canvas;
    c.beginPath();
    if (n.group) c.rect(n.x - r, n.y - r, 2 * r, 2 * r);
    else c.arc(n.x, n.y, r, 0, 2 * Math.PI);
    c.fill();
    const image = images.get(looks[i] as string);
    if (image) c.drawImage(image, n.x - r, n.y - r, 2 * r, 2 * r);
  });
  for (const n of nodes) {
    c.globalAlpha = n.dim ? 0.4 : 1;
    write(short(n.label), n.x, n.y + radiusOf(n) + 11, sizeOf(n), p.ink);
  }

  // The picture is used without the app, so include a legend.
  c.globalAlpha = 1;
  const kinds = (["confirmed", "likely", "possible"] as const).filter((k) => lines.some((l) => l.confidence === k));
  const size = Math.max(11, 11 / f.scale);
  c.textAlign = "left";
  c.font = `${size}px ${FONT}`;
  let x = f.x + size * 1.5;
  const y = f.y + f.h - size * 1.6;
  for (const k of kinds) {
    c.save();
    c.translate(x, y);
    c.scale(size / 11, size / 11);
    stroke(k, 0, 0, 30, 0);
    c.restore();
    c.fillStyle = p.muted;
    c.fillText(said[k], x + size * 3.3, y);
    x += size * 5 + c.measureText(said[k]).width;
  }
  return new Promise((done, failed) => canvas.toBlob((b) => (b ? done(b) : failed(new Error("no picture"))), "image/png"));
}
