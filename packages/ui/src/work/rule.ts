import type { Rule, When } from "@osint/client";
import type { T } from "../app/text";

const list = (t: T, kind: "type" | "relation", of: string[]) => of.map((x) => t.named(kind, x)).join(", ");

export function whenText(t: T, when: When): string {
  if (when === "link") return t("rules.when_link");
  return "thing" in when
    ? t("rules.when_thing", { name: t.named("property", when.thing) })
    : t("rules.when_common", { name: t.named("property", when.common) });
}

export const sentence = (s: string) => s.charAt(0).toUpperCase() + s.slice(1);

/** Describes a rule in words, one condition per line. */
export function conditions(t: T, { types, common, at_least, dates }: Rule): string[] {
  const things = list(t, "type", types);
  return [
    common ? t("rules.says_least", { count: at_least, types: things }) : t("rules.says_one", { types: things }),
    ...(common ? [t(common.relations.length ? "rules.says_common_by" : "rules.says_common", { types: list(t, "type", common.types), relations: list(t, "relation", common.relations) })] : []),
    ...(common?.used_by_many ? [t("rules.says_many")] : []),
    ...(dates ? [dates.second
      ? t("rules.says_dates", { first: whenText(t, dates.first), second: whenText(t, dates.second), count: dates.days })
      : t("rules.says_together", { first: whenText(t, dates.first), count: dates.days })] : [])
  ].map(sentence);
}

/** Drops conditions that require a shared neighbour. */
export function alone(rule: Rule): Rule {
  const thing = (w: When | null | undefined, normal: string): When => (w && typeof w !== "string" && "thing" in w ? w : { thing: normal });
  const { first, second, days } = rule.dates ?? { first: null, second: null, days: 2 };
  return { ...rule, common: null, at_least: 1, dates: { first: thing(first, "registered"), second: thing(second, "expires"), days } };
}
