import type { EntityRow } from "@osint/client";
import { expect, test } from "vitest";
import { aboutPage } from "./about";

const e = (id: number, type: string, value: string) => ({ id, type, value, display: value }) as EntityRow;
const all = [e(1, "domain", "a.example"), e(2, "person", "x:1"), e(3, "url", "https://a.example/report")];
const visit = (entity: number, page: string) => ({ source: "s", name: "S", entity, page });
const none = new Set<number>();

test("a page is first taken for what it was opened for", () => {
  const visits = [visit(9, "https://find.example/?q=0"), visit(2, "https://www.find.example/?q=1")];
  expect(aboutPage("https://find.example/people/1", all, new Set([1]), visits)).toBe(2);
});
test("then for the one thing that is selected", () => {
  expect(aboutPage("https://b.example/", all, new Set([2]), [])).toBe(2);
  expect(aboutPage("https://b.example/", all, new Set([1, 2]), [])).toBeNull();
});
test("then for what it belongs to, and never for a guess", () => {
  expect(aboutPage("https://a.example/report", all, none, [])).toBe(3);
  expect(aboutPage("https://www.a.example/other", all, none, [])).toBe(1);
  expect(aboutPage("https://not-a.example/", all, none, [])).toBeNull();
});
