import { look } from "./types";
import type { Tint } from "./views";

export type Palette = { canvas: string; panel: string; ink: string; muted: string; edge: string; thread: string; action: string; sea: string; dark: boolean };

export function readPalette(): Palette {
  const css = getComputedStyle(document.documentElement);
  const v = (n: string) => css.getPropertyValue(n).trim();
  return {
    canvas: v("--canvas"), panel: v("--panel"), ink: v("--ink"), muted: v("--muted"), edge: v("--edge"),
    thread: v("--thread"), action: v("--action"), sea: v("--panel2"), dark: css.colorScheme === "dark"
  };
}

/** Type colours are made for the light theme, so lighten them on dark. */
export function colourOf(type: string, dark: boolean): string {
  const hex = look(type).colour;
  if (!dark) return hex;
  const n = Number.parseInt(hex.slice(1), 16);
  const lift = (v: number) => Math.round(v + (255 - v) * 0.45).toString(16).padStart(2, "0");
  return `#${lift(n >> 16)}${lift((n >> 8) & 255)}${lift(n & 255)}`;
}

/**
 * Categorical palette, safe for colour blindness and with enough contrast in both themes (ADR 0028).
 * Validated as a set, don't change single colours.
 */
const GROUPS = {
  light: ["#0099dd", "#889922", "#883366", "#116600", "#2255aa", "#cc7799"],
  dark: ["#11aaee", "#aa8800", "#cc77bb", "#00aa77", "#6666aa", "#aa5555"]
};
/** Confirmed to possible, decreasing contrast. */
const SURE = { light: ["#0f4a96", "#257de0", "#6aabf1"], dark: ["#b6d5f8", "#519ced", "#2370cd"] };
export type Dye = { of: "group" | "sure"; tint: Tint };

/** Group colour, `null` without a group. */
export function dyeOf({ of, tint }: Dye, p: Pick<Palette, "dark" | "ink" | "muted">): string | null {
  if (typeof tint === "number") return (of === "sure" ? SURE : GROUPS)[p.dark ? "dark" : "light"][tint] ?? p.muted;
  return tint === "mixed" ? p.ink : tint === "rest" ? p.muted : null;
}

/** Black or white, whichever has more contrast. */
function on(fill: string): string {
  const n = Number.parseInt(fill.slice(1), 16);
  const [r, g, b] = [n >> 16, (n >> 8) & 255, n & 255].map((v) => (v / 255 <= 0.04045 ? v / 255 / 12.92 : ((v / 255 + 0.055) / 1.055) ** 2.4)) as [number, number, number];
  return 0.2126 * r + 0.7152 * g + 0.0722 * b > 0.179 ? "#000000" : "#ffffff";
}

export type Variant = "plain" | "hub" | "selected" | "group" | "group-selected";
/** Corner badges: notes, tags, possible, shared. */
export type Marks = { note: boolean; tag: boolean; unsure: boolean; shared: boolean };
const NONE: Marks = { note: false, tag: false, unsure: false, shared: false };
export const isMarked = (m: Marks) => m.note || m.tag || m.unsure || m.shared;
const SIZE = { plain: 15, hub: 21, group: 25, marked: 20 };
export const radiusOf = (n: { size: number | null; group: boolean; hub: boolean; marks: Marks }): number =>
  n.size ?? (n.group ? SIZE.group : n.hub ? SIZE.hub : isMarked(n.marks) ? SIZE.marked : SIZE.plain);
/** Truncated label. */
export const short = (label: string): string => (label.length > 34 ? `${label.slice(0, 33)}…` : label);
const made = new Map<string, string>();

/** Icon texture per node appearance. Shared by thousands of nodes. */
export function icon(type: string, variant: Variant, p: Palette, marks: Marks = NONE, dye?: Dye | null): string {
  const known = look(type).path;
  const fill = dye ? dyeOf(dye, p) : null;
  const id = `${dye ? (fill ?? "none") : ""}|${known}|${variant}|${p.dark}|${marks.note}${marks.tag}${marks.unsure}${marks.shared}`;
  let url = made.get(id);
  if (!url) {
    const c = fill ? on(fill) : dye ? p.muted : colourOf(type, p.dark);
    const glyph = (x: number, y: number, size: number, width: number) =>
      `<g transform="translate(${x} ${y}) scale(${size / 24})" fill="none" stroke="${c}" stroke-width="${width}" stroke-linejoin="round" stroke-linecap="round"><path d="${known}"/></g>`;
    const ring = variant === "selected" || variant === "group-selected" ? p.thread : fill ?? c;
    const ground = fill ?? p.panel;
    const body = variant.startsWith("group")
      ? `<rect x="3" y="3" width="90" height="90" rx="4" fill="${ground}" stroke="${ring}" stroke-width="${variant === "group" ? 4 : 7}"/>` +
        [[13, 13], [51, 13], [13, 51], [51, 51]].map(([x, y]) => glyph(x as number, y as number, 32, 2.2)).join("")
      : variant === "plain" && !fill
        ? isMarked(marks) ? glyph(23, 23, 50, 2) : glyph(15, 15, 66, 2)
        : `<circle cx="48" cy="48" r="44" fill="${ground}" stroke="${ring}" stroke-width="${variant === "hub" || variant === "plain" ? 4 : 7}"/>${glyph(24, 24, 48, 1.9)}`;
    // Badges differ in corner and shape, not only in colour, and stay within the node.
    const mark = (x: number, y: number, fill: string, path: string, solid = false) =>
      `<circle cx="${x}" cy="${y}" r="17" fill="${fill}" stroke="${p.canvas}" stroke-width="3"/><path transform="translate(${x - 12} ${y - 12})" d="${path}" fill="${solid ? p.canvas : "none"}" stroke="${p.canvas}" stroke-width="3.2" stroke-linecap="round" stroke-linejoin="round"/>`;
    const [a, z] = variant.startsWith("group") ? [21, 75] : [25, 71];
    const corners =
      (marks.unsure ? mark(a, a, p.ink, "M8 8.4a4 4 0 1 1 5.6 3.7c-1.1.6-1.6 1.1-1.6 2.3M12 18.6v.1") : "") +
      (marks.shared ? mark(a, z, p.muted, "M12 5v5M12 10l-5 7M12 10l5 7M12 10v8") : "") +
      (marks.note ? mark(z, a, p.action, "M6 9h12M6 15h8") : "") +
      (marks.tag ? mark(z, z, p.thread, "M7 7h5l6 6-5 5-6-6z", true) : "");
    url = `data:image/svg+xml,${encodeURIComponent(`<svg xmlns="http://www.w3.org/2000/svg" width="96" height="96" viewBox="0 0 96 96">${body}${corners}</svg>`)}`;
    made.set(id, url);
  }
  return url;
}
