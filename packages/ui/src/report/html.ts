// HTML templates with automatic escaping.

class Html {
  constructor(readonly text: string) {}
}
export type { Html };
type Part = Html | string | number | null | undefined | false | readonly Part[];

const MARKS: Record<string, string> = { "&": "&amp;", "<": "&lt;", ">": "&gt;", '"': "&quot;", "'": "&#39;" };
// What cannot be seen could turn the direction of the text around it, or is not allowed in a page at all.
// oxlint-disable-next-line no-control-regex -- these are the ones to take out
const UNSEEN = /[\0-\x08\x0b\x0c\x0e-\x1f\x7f\u061c\u200e\u200f\u202a-\u202e\u2066-\u2069]/g;
const escaped = (s: string) => s.replace(UNSEEN, "").replace(/[&<>"']/g, (c) => MARKS[c] as string);

const write = (p: Part): string =>
  p instanceof Html ? p.text : Array.isArray(p) ? p.map(write).join("") : p === null || p === undefined || p === false ? "" : escaped(String(p));

/** Tagged template: html`<p>${text}</p>`. Attribute values have to be quoted. */
export const html = (fixed: TemplateStringsArray, ...parts: Part[]): Html =>
  new Html(fixed.reduce((all, s, i) => all + write(parts[i - 1]) + s));

/** Bundled style sheets only, as this is not escaped. */
export const own = (css: string) => new Html(css);
