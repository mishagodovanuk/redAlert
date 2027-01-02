import { expect, test } from "vitest";
import en from "../i18n/en.json";
import { isOld, listDay, readMatch, REASONS } from "./lists";

test("a match is read as the engine writes it, and nothing else is", () => {
  expect(readMatch("92 | alias, other_spelling | Ада = Ada = Muster")).toEqual({ score: 92, why: ["alias", "other_spelling"], searched: "Ада", listed: "Ada = Muster" });
  expect(readMatch("87 | same_name, unsure_name | Ада = Ada")?.why).toEqual(["same_name", "unsure_name"]);
  for (const text of ["", "92", "92 | alias", "92 | new_reason | a = b", "x | alias | a = b", "92 | alias | a"]) expect(readMatch(text)).toBeNull();
});

test("every reason has a text", () => {
  for (const r of REASONS) expect(en).toHaveProperty([`match.${r}`]);
});

test("a list is old after seven days", () => {
  const list = { dated: null, entries: 1, fetched_at: 0 };
  expect(isOld(list, 7 * 86_400_000)).toBe(false);
  expect(isOld(list, 7 * 86_400_000 + 1)).toBe(true);
});

test("only the time of day is left out of the date of a list", () => {
  expect(listDay("2026-12-16T17:36:34.526+01:00")).toBe("2026-12-16");
  expect(listDay("12/18/2026")).toBe("12/18/2026");
});
