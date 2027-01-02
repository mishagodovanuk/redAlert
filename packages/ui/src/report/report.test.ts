import type { Report, ReportItem, ReportView, ShownClaim } from "@osint/client";
import { expect, test, vi } from "vitest";

vi.stubGlobal("localStorage", { getItem: () => null, setItem: () => {} });
const { html } = await import("./html");
const { file, LADDER, mapOf, paper } = await import("./render");
const { leaveOut, leaveOutPersonal, moved } = await import("./draft");
const { speak } = await import("../app/text");

const EVIL = `"><script>alert(1)</script><img src=x onerror='alert(2)'>\u202Eabc`;
const AT = Date.UTC(2026, 0, 2, 3, 4);
const claim = (more: Partial<ShownClaim> = {}): ShownClaim => ({ property: "registrar", value: "One", maker: "source", source: "Register", page: null, confidence: "likely", period: { from: null, to: null }, at: AT, imported: false, asked_with: null, reply: "ab12", ...more });
const view = (text: string, more: Partial<ReportView> = {}): ReportView => {
  const name = { type: text, text, number: null };
  const run = { source: text, about: name, at: AT, outcome: "could_not_check" as const, problem: "timed_out" as const, page: text, asked_with: { number: `reg:${text}`, by: [text], by_user: true, confidence: "likely" as const } };
  const capture = { page: text, title: text, at: AT, way: "hand" as const, hash: text, unchanged: false, picture: null };
  const piece = { confidence: null, said: [claim({ property: text, value: text, source: text, page: text, reply: text })], more: 1, left_out: 1 };
  return {
    language: "en", title: text, author: text, at: AT, summary: text, open: text, purpose: text, out_of_scope: text, left_out: 2,
    conclusions: [{ text, odds: "likely", basis: "low", why: text, standing: "only_words", evidence: [1, 2], gone: 1 }, { text, odds: null, basis: null, why: "", standing: "nothing", evidence: [], gone: 0 }],
    evidence: [
      { ...piece, number: 1, cited: { entity: 1 }, exhibit: { is: "entity", name } },
      { ...piece, number: 2, cited: { link: 1 }, exhibit: { is: "link", from: name, relation: text, to: name } },
      { ...piece, number: 3, cited: { capture: 1 }, exhibit: { is: "capture", about: name, capture } },
      { ...piece, number: 4, cited: { run: 1 }, exhibit: { is: "run", run } }
    ],
    checked: [run],
    sources: [{ name: text, origin: text, lookups: 2, first: AT, last: AT }],
    graph: { entities: [{ name, x: 0, y: 0 }, { name, x: 300, y: 0 }], links: [{ from: 0, to: 1, relation: text, confidence: "likely" }], count: 2 },
    map: [{ name, point: { latitude: 49.8, longitude: 24 }, country: text, precision: "city" }],
    ...more
  };
};

test("what comes from outside stays text, wherever it stands", async () => {
  const v = view(EVIL);
  const page = file(v, await mapOf(v));
  expect(page).not.toMatch(/<script|<img src=x|onerror='/);
  expect(page).not.toContain("\u202E");
  expect(page.split("&lt;script&gt;").length).toBeGreaterThan(20);
  // Values can't add tags or attributes.
  const tags = (s: string) => [...s.matchAll(/<[a-z/][^>]*>/g)].map((m) => m[0].replace(/="[^"]*"/g, "")).filter((x) => !x.includes("rect"));
  const plain = view("abc");
  expect(tags(page)).toEqual(tags(file(plain, await mapOf(plain))));
  expect(html`<p title="${`a"b`}">${["<", null, 1]}</p>`.text).toBe(`<p title="a&quot;b">&lt;1</p>`);
});

test("the file loads nothing, runs nothing and leads nowhere", async () => {
  const v = view("https://evil.example/a?b=1");
  const page = file(v, await mapOf(v));
  expect(page).toMatch(/^<!doctype html>/);
  expect(page).toContain(`content="default-src 'none'; img-src data:; style-src 'unsafe-inline'"`);
  // Addresses are plain text. Following a link would alert the site.
  for (const [, to] of page.matchAll(/(?:href|src|action|url)\s*[=(]\s*["']?([^"')\s>]*)/g)) expect(to).toMatch(/^#e\d+$/);
  expect(page).not.toContain("@import");
});

test("a conclusion stands beside how much it can be relied on", () => {
  const page = paper(view("abc")).text;
  const t = speak("en");
  expect(page).toContain(t("odds.likely"));
  expect(page).toContain("55–80 %");
  expect(page).toContain(t("paper.only_words"));
  expect(page).toContain(t("paper.nothing"));
  expect(page).toContain(t("paper.altered"));
  expect(page).toContain(t("outcome.could_not_check"));
  expect(page).toContain("Jan 2, 2026, 3:04 AM UTC");
  expect(LADDER).toHaveLength(7);
  // The legend only explains what is used.
  expect(paper(view("abc", { conclusions: [], evidence: [] })).text).not.toContain(t("paper.odds_text"));
});

test("the report speaks its own language, and says who was left out without saying who it is", () => {
  const someone = { type: "person", text: null, number: 3 };
  const page = paper(view("abc", { language: "uk", graph: { entities: [{ name: someone, x: 0, y: 0 }], links: [], count: 1 } })).text;
  expect(page).toContain(`lang="uk"`);
  expect(page).toContain("Висновки");
  expect(page).toContain("Особа 3 (ім’я прибрано)");
  expect(page).not.toMatch(/\{\w+\}/);
});

test("a graph that nobody could read is counted instead of drawn", () => {
  const page = paper(view("abc", { graph: { entities: [], links: [], count: 900 }, map: null })).text;
  expect(page).toContain("900");
  expect(page).not.toContain(`aria-label="${speak("en")("paper.graph")}"`);
});

test("a map shows places near each other and around the world, and nothing without a place", async () => {
  const at = (latitude: number, longitude: number) => ({ name: { type: "location", text: "x", number: null }, point: { latitude, longitude }, country: null, precision: null });
  for (const places of [[at(0, 0)], [at(60, -170), at(-50, 175)], [at(50, 30), at(50.0001, 30)]]) {
    const map = await mapOf(view("abc", { map: places }));
    const spots = [...(map?.drawing.text.matchAll(/<circle cx="([-\d.]+)" cy="([-\d.]+)"/g) ?? [])];
    expect(spots.length).toBeGreaterThan(0);
    for (const [, x, y] of spots) expect(Number(x) > 0 && Number(x) < 900 && Number(y) > 0 && Number(y) < 460).toBe(true);
  }
  expect(await mapOf(view("abc", { map: [{ ...at(0, 0), point: null }] }))).toBeNull();
  expect(await mapOf(view("abc", { map: null }))).toBeNull();
});

test("leaving out all personal data takes the person, the details of others, and what points to them", () => {
  const item = (entity: number, property: string | null, more: Partial<ReportItem>): ReportItem => ({ entity, type: "domain", display: "", property, values: [], personal: false, hidden: false, near: false, ...more });
  const empty = { hidden: [], hidden_facts: [] } as unknown as Report;
  const next = leaveOutPersonal(empty, [item(1, null, { personal: true }), item(1, "born", { personal: true }), item(2, null, {}), item(2, "contact", { personal: true }), item(2, "status", {}), item(3, null, { near: true })]);
  expect(next).toEqual({ hidden: [1, 3], hidden_facts: [{ entity: 2, property: "contact" }] });
  expect(leaveOut(leaveOut(next, { entity: 1, property: null }, false), { entity: 2, property: "contact" }, false)).toEqual({ hidden: [3], hidden_facts: [] });
  expect(leaveOut(next, { entity: 1, property: null }, true).hidden).toEqual([3, 1]);
});

test("a conclusion moves by one place", () => {
  expect(moved(["a", "b", "c"], 2, 1)).toEqual(["a", "c", "b"]);
  expect(moved(["a", "b", "c"], 0, 1)).toEqual(["b", "a", "c"]);
});
