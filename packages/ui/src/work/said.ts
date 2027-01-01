// Display text of claims.
import type { Precision } from "@osint/client";
import type { T } from "../app/text";
import { readMatch } from "../sources/lists";
import { MATCH, NUMBER_TYPE } from "../sources/record";
import { isNot, USED_BY_MANY } from "./facts";
import { shareText } from "./ownership";

/** Match quality of a list entry and its reasons. */
const matched = (t: T, value: string) => {
  const m = readMatch(value);
  return m ? t("match.text", { ...m, why: m.why.map((w) => t(`match.${w}`)).join(", ") }) : value;
};
const NUMBER_TYPES = ["fixed_line", "mobile", "fixed_or_mobile", "toll_free", "premium_rate", "shared_cost", "voip", "personal", "pager", "company", "voicemail", "not_in_use"] as const;
/** Country name for an ISO code. */
const country = (t: T, value: string) => {
  const name = /^[A-Z]{2}$/.test(value) ? new Intl.DisplayNames(t.lang, { type: "region", fallback: "none" }).of(value) : undefined;
  return name ? `${name} (${value})` : value;
};
/** Translated value of a claim. The shared flag may be a plain yes or no. */
export const said = (t: T, property: string, value: string | null) =>
  property === "share" && value !== null ? shareText(t, value) :
  property === MATCH && value !== null ? matched(t, value) :
  property === "country" && value !== null ? country(t, value) :
  property === NUMBER_TYPE && value !== null ? numberType(t, value) :
  property === "precision" && isLevel(value) ? t(`map.precision.${value}`) : property !== USED_BY_MANY ? value : isNot({ value }) ? t("shared.no") : value === "yes" ? t("shared.yes") : value;
const numberType = (t: T, value: string) => {
  const known = NUMBER_TYPES.find((x) => x === value);
  return known ? t(`number_type.${known}`) : value;
};
export const PRECISIONS = ["exact", "city", "region", "country"] as const satisfies Precision[];
const isLevel = (value: string | null): value is Precision => PRECISIONS.some((l) => l === value);
