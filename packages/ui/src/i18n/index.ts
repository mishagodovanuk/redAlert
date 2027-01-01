import en from "./en.json";
import uk from "./uk.json";

export type Key = keyof typeof en;
export type Lang = "en" | "uk";
export type Values = Record<string, string | number> & { count?: number };
type Text = string | Partial<Record<Intl.LDMLPluralRule, string>>;

/** Shown in their own language. */
export const LANGUAGES: Record<Lang, string> = { en: "English", uk: "Українська" };

// Typed, so a missing translation fails the build.
const TEXTS: Record<Lang, Record<Key, Text>> = { en, uk };

export function translate(lang: Lang, key: Key, values: Values = {}): string {
  const text = TEXTS[lang][key];
  const form =
    typeof text === "string"
      ? text
      : (text[new Intl.PluralRules(lang).select(values.count ?? 0)] ?? text.other ?? key);
  return form.replace(/\{(\w+)\}/g, (hole, name: string) => {
    const v = values[name];
    if (v === undefined) return hole;
    return typeof v === "number" ? new Intl.NumberFormat(lang).format(v) : v;
  });
}

const STORED = "language";

/** Saved language, system language, English. */
export function firstLanguage(stored = localStorage.getItem(STORED), system = navigator.languages): Lang {
  if (stored === "en" || stored === "uk") return stored;
  for (const s of system) {
    const code = s.slice(0, 2).toLowerCase();
    if (code === "en" || code === "uk") return code;
  }
  return "en";
}

export function storeLanguage(lang: Lang): void {
  localStorage.setItem(STORED, lang);
}
