import { expect, test } from "vitest";
import en from "./en.json";
import { firstLanguage, translate } from "./index";
import uk from "./uk.json";

test("both files hold the same texts with the same placeholders", () => {
  expect(Object.keys(uk).toSorted()).toEqual(Object.keys(en).toSorted());
  const holes = (t: unknown) => [...new Set(JSON.stringify(t).match(/\{\w+\}/g))].toSorted();
  for (const [key, text] of Object.entries(en)) expect(holes(uk[key as keyof typeof uk]), key).toEqual(holes(text));
});

test("Ukrainian has every plural form it needs", () => {
  const say = (count: number) => translate("uk", "details.sources_n", { count });
  expect([1, 2, 5, 11, 21, 22].map(say)).toEqual(["1 джерело", "2 джерела", "5 джерел", "11 джерел", "21 джерело", "22 джерела"]);
  for (const [lang, texts] of Object.entries({ en, uk })) {
    const forms = new Intl.PluralRules(lang).resolvedOptions().pluralCategories.toSorted();
    for (const [key, text] of Object.entries(texts)) {
      if (typeof text !== "string") expect(Object.keys(text).toSorted(), key).toEqual(forms);
    }
  }
});

test("the language follows the choice, then the computer, then English", () => {
  expect(firstLanguage("uk", ["en-GB"])).toBe("uk");
  expect(firstLanguage(null, ["de-DE", "uk-UA", "en"])).toBe("uk");
  expect(firstLanguage(null, ["de-DE"])).toBe("en");
  expect(firstLanguage("xx", ["uk"])).toBe("uk");
});
