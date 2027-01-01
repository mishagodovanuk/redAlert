import { useMemo } from "react";
import en from "../i18n/en.json";
import { type Key, type Lang, translate, type Values } from "../i18n";
import { useApp } from "./state";

const isKey = (k: string): k is Key => k in en;

/** Ids that have a translation. */
export const known = (kind: "relation" | "property"): string[] => Object.keys(en).flatMap((k) => (k.startsWith(`${kind}.`) ? k.slice(kind.length + 1) : []));

// `name` is a read-only property of functions.
export function speak(lang: Lang) {
  const say = (key: Key, values?: Values) => translate(lang, key, values);
  /** Translated name. Custom ids are shown as they are. */
  const named = (kind: "type" | "relation" | "property" | "category" | "media", id: string) => {
    const key = `${kind}.${id}`;
    return isKey(key) ? translate(lang, key) : id.replaceAll("_", " ");
  };
  const day = (ms: number) => new Intl.DateTimeFormat(lang, { dateStyle: "medium" }).format(ms);
  /** Calendar date in UTC, independent of the user's time zone. */
  const date = (ms: number) => new Intl.DateTimeFormat(lang, { dateStyle: "medium", timeZone: "UTC" }).format(ms);
  const moment = (ms: number) => new Intl.DateTimeFormat(lang, { dateStyle: "medium", timeStyle: "short" }).format(ms);
  const number = (n: number) => new Intl.NumberFormat(lang).format(n);
  return Object.assign(say, { named, day, date, moment, number, lang });
}
export type T = ReturnType<typeof speak>;

export function useT(): T {
  const lang = useApp((s) => s.lang);
  return useMemo(() => speak(lang), [lang]);
}
