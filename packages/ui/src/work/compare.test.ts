import type { ClaimRow, EntityDetails, EntityRow, LinkRow } from "@osint/client";
import { expect, test } from "vitest";
import { compare, isSame } from "./compare";

let id = 0;
const claim = (source: string, property: string, value: string): ClaimRow => ({
  id: ++id, property, value, maker: "source", source, origin: null, run: 1, confidence: "confirmed", period: {}, fetched_at: 0, has_reply: false, capture: null, imported: false, verdict: false, page: null, asked_with: null
});
const row = (n: number, value: string, display: string, type = "company"): EntityRow => ({
  id: n, type, value, display, support: { confidence: "likely", sources: 1, origins: 1 }, notes: 0, tags: 0, shared: false
});
const link = (from: number, relation: string, to: number): LinkRow => ({ id: ++id, from, to, relation, support: { confidence: "likely", sources: 1, origins: 1 } });
const details = (entity: EntityRow, claims: ClaimRow[], links: LinkRow[], merges: EntityDetails["merges"] = []): EntityDetails => ({ entity, claims, links, merges, notes: [], tags: [], looks: [], captures: [] });

const rows = [row(1, "lei:1", "Harbour Ltd"), row(2, "?gleif:harbour ltd.", "HARBOUR LTD"), row(3, "a.example", "a.example", "domain"), row(4, "reg:4", "Twin", "person"), row(5, "reg:5", "Twin", "person")];
const entities = new Map(rows.map((r) => [r.id, r]));
const [a, b] = rows as [EntityRow, EntityRow];

test("what both have is marked and comes before what only one has", () => {
  const lines = compare(
    details(a, [claim("One", "city", "Kyiv"), claim("One", "country", "UA"), claim("One", "name_match", "92 | alias | x = y")], [link(1, "owned_by", 4), link(3, "registrant", 1)]),
    details(b, [claim("Two", "status", "active"), claim("Two", "country", "ua"), claim("Two", "name", "Harbour Limited")], [link(2, "owned_by", 5), link(3, "registrant", 2)]),
    entities
  );
  expect(lines.map((l) => `${l.is} ${l.of}`)).toEqual([
    "name name", "number number", "property country", "link >owned_by", "link <registrant", "property city", "property status", "source source"
  ]);
  const at = (of: string) => lines.find((l) => l.of === of)!;
  expect(at("name")).toMatchObject({ sides: [["Harbour Ltd"], ["HARBOUR LTD", "Harbour Limited"]] });
  expect(isSame(at("name"), "harbour ltd")).toBe(true);
  expect(at("number").sides).toEqual([["lei:1"], []]);
  expect(isSame(at("country"), "UA")).toBe(true);
  // Namesakes are not counted as a common neighbour.
  expect(at(">owned_by").sides).toEqual([["Twin"], ["Twin"]]);
  expect(isSame(at(">owned_by"), "Twin")).toBe(false);
  expect(isSame(at("<registrant"), "a.example")).toBe(true);
  expect(isSame(at("source"), "One")).toBe(false);
});

test("a name that was merged is one of the names", () => {
  const merged = details(a, [], [], [{ id: 1, merged: 9, display: "Old Harbour", reason: "" }]);
  expect(compare(merged, details(b, [], []), entities)[0]?.sides[0]).toEqual(["Harbour Ltd", "Old Harbour"]);
});
