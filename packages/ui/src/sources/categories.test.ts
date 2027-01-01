import { expect, test } from "vitest";
import { meant, nameOf, renamed, tree, within } from "./categories";

const words: Record<string, string> = { Domains: "Домени", Certificates: "Сертифікати", Maps: "Карти", Other: "Інше" };
const t = { lang: "uk" as const, named: (_: string, id: string) => words[id] ?? id };

test("a source in two parts of a category counts once for the whole", () => {
  const sources = [{ categories: ["Domains/Certificates", "Domains/Other"] }, { categories: ["Domains"] }, { categories: ["Maps"] }, { categories: [] }];
  expect(tree(sources, t)).toEqual([
    { id: "Domains", count: 2, parts: [{ id: "Domains/Other", count: 1 }, { id: "Domains/Certificates", count: 1 }] },
    { id: "Maps", count: 1, parts: [] }
  ]);
});

test("a name that only starts the same is another category", () => {
  expect(within("Domains/Certificates", "Domains")).toBe(true);
  expect(within("Domains 2", "Domains")).toBe(false);
});

test("categories are read and typed in the language of the person", () => {
  expect(nameOf(t, "Domains/Certificates")).toBe("Домени / Сертифікати");
  expect(nameOf(t, "Domains/Certificates", true)).toBe("Сертифікати");
  expect(meant(t, "домени / сертифікати", ["Domains/Certificates"])).toBe("Domains/Certificates");
  expect(meant(t, " Домени /Нове/ ", ["Domains"])).toBe("Domains/Нове");
  expect(meant(t, " / ", ["Domains"])).toBe("");
});

test("the parts of a category follow it", () => {
  expect(renamed(["Domains/Certificates", "Maps"], "Domains", "Names")).toEqual(["Names/Certificates", "Maps"]);
  expect(renamed(["Domains/Certificates", "Maps"], "Domains", null)).toEqual(["Maps"]);
  expect(renamed(["Domains/Certificates"], "Domains/Certificates", "Maps/New")).toEqual(["Maps/New"]);
});
