import { expect, test } from "vitest";
import type { Offer } from "@osint/client";
import { atFirst, lacking, taking } from "./offers";

const offer = (id: string, more: Partial<Offer>): Offer => ({ of: "source", id, name: id, does: "http", missing: [], kind: "changed", base: 4, off: false, fields: [{ field: "limits", before: null, after: "{}" }], new_hosts: [], ...more });

test("a new address or an edited source is never chosen by itself", () => {
  const offers = [offer("a", {}), offer("b", { new_hosts: ["https://new.example"] }), offer("c", { kind: "edited" }), offer("d", { kind: "new", base: null, fields: [] })];
  expect(taking(offers, atFirst(offers))).toEqual([{ of: "source", id: "a", base: 4, fields: null }, { of: "source", id: "d", base: null, fields: null }]);
});

test("of an edited source only the chosen fields are taken", () => {
  const offers = [offer("c", { kind: "edited" }), offer("e", { kind: "edited" })];
  expect(taking(offers, new Map([["source:c", new Set(["limits"])], ["source:e", new Set<string>()]]))).toEqual([{ of: "source", id: "c", base: 4, fields: ["limits"] }]);
});

test("a recipe and a source may have the same id", () => {
  const offers = [offer("a", {}), offer("a", { of: "recipe", does: null, kind: "new", base: null, missing: ["b", "c"] }), offer("b", { kind: "new", base: null })];
  expect(taking(offers, new Map([["recipe:a", new Set<string>()]]))).toEqual([{ of: "recipe", id: "a", base: null, fields: null }]);
  expect(lacking(offers[1]!, new Map())).toEqual(["b", "c"]);
  expect(lacking(offers[1]!, atFirst(offers))).toEqual(["c"]);
});
