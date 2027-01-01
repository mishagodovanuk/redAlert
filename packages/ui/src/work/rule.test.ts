import type { Rule } from "@osint/client";
import { expect, test, vi } from "vitest";

vi.stubGlobal("localStorage", { getItem: () => null, setItem: () => {} });
const { speak } = await import("../app/text");
const { alone, conditions } = await import("./rule");

const rule: Rule = {
  name: "A", description: "", types: ["domain"], at_least: 3,
  common: { types: ["certificate"], relations: ["secured_by", "own_way"], used_by_many: true },
  dates: { first: "link", second: { common: "registered" }, days: 2 }
};

test("a rule is told condition by condition, in both languages", () => {
  expect(conditions(speak("en"), rule)).toEqual([
    "At least 3: Domain",
    "All linked with the same: Certificate (secured by, own way)",
    "Also if many use it",
    "Start of the link and “Registered” of what they have in common: at most 2 days apart"
  ]);
  for (const text of conditions(speak("uk"), rule)) expect(text).not.toMatch(/[{}]|[a-z]{4}_/);
  expect(conditions(speak("en"), { ...rule, dates: { first: { thing: "expires" }, second: null, days: 1 } }).at(-1)).toBe("“Expires” of all: at most 1 day apart");
  expect(conditions(speak("en"), { ...rule, dates: null })).toHaveLength(3);
});

test("without something in common a rule compares two dates of the same thing", () => {
  expect(alone(rule)).toMatchObject({ common: null, at_least: 1, dates: { first: { thing: "registered" }, second: { thing: "expires" }, days: 2 } });
  expect(alone({ ...rule, dates: { first: { thing: "first_seen" }, second: null, days: 9 } }).dates).toEqual({ first: { thing: "first_seen" }, second: { thing: "expires" }, days: 9 });
  expect(alone({ ...rule, dates: null }).dates?.days).toBe(2);
});
