// Downloaded lists and their matches.
import type { ListInfo } from "@osint/client";

const WEEK = 7 * 24 * 3_600_000;

/** List is older than a week. */
export const isOld = (list: ListInfo, now: number) => now - list.fetched_at > WEEK;

/** Date as given by the list, without the time. The order of day and month is unknown. */
export const listDay = (dated: string) => /^\d{4}-\d{2}-\d{2}(?=T)/.exec(dated)?.[0] ?? dated;

export const REASONS = [
  "same_name", "other_spelling", "word_order", "part_missing", "initial", "alias", "weak_alias", "other_name", "unsure_name", "one_word", "common_name",
  "born_same", "born_differs", "country_same", "country_differs", "same_value"
] as const;
export type Reason = (typeof REASONS)[number];
export type Match = { score: number; why: Reason[]; searched: string; listed: string };

/** Parses the engine's match text: `92 | alias, other_spelling | searched = listed`. */
export function readMatch(text: string): Match | null {
  const m = /^(\d{1,3}) \| ([a-z_, ]+) \| (.+?) = (.+)$/s.exec(text);
  if (!m) return null;
  const [, score, codes, searched, listed] = m as unknown as [string, string, string, string, string];
  const why = codes.split(", ") as Reason[];
  return why.every((w) => REASONS.includes(w)) ? { score: Number(score), why, searched, listed } : null;
}
