import type { ClaimRow, EntityRow, LinkRow } from "@osint/client";
import { expect, test } from "vitest";
import { facts, namesAt, verdicts } from "./facts";

let id = 0;
const claim = (source: string, property: string | null, value: string | null): ClaimRow => ({
  id: ++id, property, value, maker: "source", source, origin: null, run: 1, confidence: "confirmed", period: {}, fetched_at: 0, has_reply: false, capture: null, imported: false, verdict: false, page: null, asked_with: null
});

test("sources that name different single values disagree", () => {
  const [f] = facts([claim("a", "registrar", "One"), claim("b", "registrar", "Two")]);
  expect(f).toMatchObject({ property: "registrar", disagree: true });
  expect(f?.values.map((v) => v.value)).toEqual(["One", "Two"]);
});

test("the same value, a list, and one source alone are no disagreement", () => {
  expect(facts([claim("a", "x", "1"), claim("b", "x", "1")])[0]?.disagree).toBe(false);
  expect(facts([claim("a", "status", "1"), claim("a", "status", "2"), claim("b", "status", "1")])[0]?.disagree).toBe(false);
  expect(facts([claim("a", "txt", "1"), claim("a", "txt", "2")])[0]?.disagree).toBe(false);
  expect(facts([claim("a", null, null)])).toEqual([]);
});

test("verdicts stay apart by source, and only the last look of each counts", () => {
  const said = (source: string, value: string, run: number, at: number) => ({ ...claim(source, "score", value), verdict: true, run, fetched_at: at });
  const all = [said("a", "3", 1, 10), said("a", "0", 2, 30), said("b", "3", 3, 20), claim("b", "country", "UA")];
  expect(verdicts(all).map((v) => [v.source, v.at, v.says.get("score")?.map((c) => c.value)])).toEqual([["a", 30, ["0"]], ["b", 20, ["3"]]]);
  // Verdicts are not facts, so different scores are not a conflict.
  expect(facts(all).map((f) => f.property)).toEqual(["country"]);
});

test("names at an address count once for each name somebody registered", () => {
  const row = (id: number, type: string, value: string) => ({ id, type, value, display: value }) as EntityRow;
  const ip = row(1, "ip", "192.0.2.7");
  const names = ["one.example", "www.one.example", "a.two.com.ua", "b.two.com.ua", "three.com.ua", "x.abc.de", "y.abc.de"];
  const entities = new Map([ip, row(2, "asn", "AS64500"), ...names.map((n, i) => row(i + 3, "domain", n))].map((e) => [e.id, e]));
  const links = [...entities.keys()].filter((id) => id !== 1).map((id) => (id % 2 ? { from: 1, to: id } : { from: id, to: 1 }) as LinkRow);
  expect(namesAt(ip, links, entities)).toBe(4);
  expect(namesAt(row(3, "domain", "one.example"), links, entities)).toBe(0);
});
