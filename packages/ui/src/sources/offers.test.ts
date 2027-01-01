import { expect, test } from "vitest";
import type { Offer } from "@osint/client";
import { atFirst, taking } from "./offers";

const offer = (source: string, more: Partial<Offer>): Offer => ({ source, name: source, does: "http", kind: "changed", base: 4, off: false, fields: [{ field: "limits", before: null, after: "{}" }], new_hosts: [], ...more });

test("a new address or an edited source is never chosen by itself", () => {
  const offers = [offer("a", {}), offer("b", { new_hosts: ["https://new.example"] }), offer("c", { kind: "edited" }), offer("d", { kind: "new", base: null, fields: [] })];
  expect(taking(offers, atFirst(offers))).toEqual([{ source: "a", base: 4, fields: null }, { source: "d", base: null, fields: null }]);
});

test("of an edited source only the chosen fields are taken", () => {
  const offers = [offer("c", { kind: "edited" }), offer("e", { kind: "edited" })];
  expect(taking(offers, new Map([["c", new Set(["limits"])], ["e", new Set<string>()]]))).toEqual([{ source: "c", base: 4, fields: ["limits"] }]);
});
