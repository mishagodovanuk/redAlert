// Graph as SVG, for printing.
import type { Confidence, DrawnGraph, ShownName } from "@osint/client";
import { colourOf, short } from "../graph/icons";
import { frame, Taken } from "../graph/picture";
import { look } from "../graph/types";
import { html, type Html } from "./html";

const R = 15;
const DASH: Record<Confidence, string> = { confirmed: "none", likely: "8 5", possible: "2 4" };
const ORDER: Confidence[] = ["possible", "likely", "confirmed"];
/** Estimated text width, as there is no DOM to measure. */
const wide = (text: string, size: number) => [...text].length * size * 0.56 + 6;
const n = (x: number) => Math.round(x * 10) / 10;

/** `named` and `related` provide the labels. */
export function graphDrawing(g: DrawnGraph, title: string, named: (n: ShownName) => string, related: (r: string) => string, said: Record<Confidence, string>): Html | null {
  if (!g.entities.length) return null;
  const f = frame(g.entities);
  const labels = g.entities.map((e) => short(named(e.name)));
  // Parallel links are drawn as one line.
  const lines = [...Map.groupBy(g.links.filter((l) => l.from !== l.to), (l) => `${Math.min(l.from, l.to)} ${Math.max(l.from, l.to)}`).values()].flatMap((all) => {
    const [a, b] = [g.entities[all[0]?.from ?? -1], g.entities[all[0]?.to ?? -1]];
    if (!a || !b) return [];
    const names = [...new Set(all.map((l) => related(l.relation)))];
    return [{
      a, b, label: short(names.slice(0, 2).join(" / ") + (names.length > 2 ? " …" : "")),
      both: all.some((l) => l.from !== all[0]?.from),
      confidence: all.reduce<Confidence>((best, l) => (ORDER.indexOf(l.confidence) > ORDER.indexOf(best) ? l.confidence : best), "possible")
    }];
  });
  const taken = new Taken();
  g.entities.forEach((e, i) => {
    taken.add(e.x, e.y, 2 * R, 2 * R);
    taken.add(e.x, e.y + R + 11, wide(labels[i] as string, 11), 15);
  });
  const written = (text: string, x: number, y: number, size: number, colour: string) => html`<rect x="${n(x - wide(text, size) / 2)}" y="${n(y - size * 0.7)}" width="${n(wide(text, size))}" height="${n(size * 1.35)}" fill="#fff"/><text x="${n(x)}" y="${n(y + size * 0.33)}" font-size="${size}" fill="${colour}" text-anchor="middle">${text}</text>`;
  const tip = (x: number, y: number, dx: number, dy: number) => html`<path fill="#8699a3" d="M${n(x)} ${n(y)}L${n(x - dx * 7 - dy * 3)} ${n(y - dy * 7 + dx * 3)}L${n(x - dx * 7 + dy * 3)} ${n(y - dy * 7 - dx * 3)}z"/>`;
  const drawn = lines.map(({ a, b, both, confidence }) => {
    const far = Math.hypot(b.x - a.x, b.y - a.y);
    if (far <= 2 * R + 10) return null;
    const [dx, dy] = [(b.x - a.x) / far, (b.y - a.y) / far];
    const [x1, y1, x2, y2] = [a.x + dx * R, a.y + dy * R, b.x - dx * R, b.y - dy * R];
    return html`<path stroke="#8699a3" stroke-width="1.2" stroke-dasharray="${DASH[confidence]}" d="M${n(x1)} ${n(y1)}L${n(x2 - dx * 5)} ${n(y2 - dy * 5)}"/>${tip(x2, y2, dx, dy)}${both ? tip(x1, y1, -dx, -dy) : null}`;
  });
  const names = lines.map(({ a, b, label }) => {
    const spot = taken.on(a, b, wide(label, 10), 13);
    return spot ? written(label, spot.x, spot.y, 10, "#a32232") : null;
  });
  const nodes = g.entities.map((e, i) => html`<circle cx="${n(e.x)}" cy="${n(e.y)}" r="${R}" fill="#fff"/><path transform="translate(${n(e.x - 11)} ${n(e.y - 11)}) scale(.92)" fill="none" stroke="${colourOf(e.name.type, false)}" stroke-width="2" stroke-linejoin="round" stroke-linecap="round" d="${look(e.name.type).path}"/>${written(labels[i] as string, e.x, e.y + R + 11, 11, "#1b2930")}`);
  const kinds = ORDER.toReversed().filter((k) => lines.some((l) => l.confidence === k));
  return html`<svg viewBox="${n(f.x)} ${n(f.y)} ${n(f.w)} ${n(f.h)}" role="img" aria-label="${title}">${drawn}${names}${nodes}</svg>
<p class="key">${kinds.map((k) => html`<span><svg viewBox="0 0 30 8" aria-hidden="true"><path stroke="#51626b" stroke-width="1.6" stroke-dasharray="${DASH[k]}" d="M0 4h30"/></svg>${said[k]}</span>`)}</p>`;
}
