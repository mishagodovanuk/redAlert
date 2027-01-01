import type { Quota } from "@osint/client";
import { expect, test } from "vitest";
import { isTight, minutes, type Share, tooFew } from "./quota";

const share = (requests: number, left: Partial<Record<"minute" | "hour" | "day", [number, number]>>, paused_until: number | null = null): Share => ({
  source: "a", name: "A", requests,
  quota: { source: "a", paused_until, allowances: (["minute", "hour", "day"] as const).flatMap((span) => left[span] ? [{ span, left: left[span][0], limit: left[span][1] }] : []) } satisfies Quota
});

test("only a limit that lasts too long to wait for cuts a lookup short", () => {
  expect(tooFew(share(10, { minute: [0, 4] }))).toBeNull();
  expect(tooFew(share(10, { hour: [9, 100], day: [3, 500] }))).toBe(3);
  expect(tooFew(share(3, { day: [3, 500] }))).toBeNull();
  expect(tooFew({ ...share(3, {}), quota: null })).toBeNull();
});

test("a limit per minute says how long it takes, counting only what is let through", () => {
  expect(minutes([share(10, { minute: [2, 4] }), share(5, { minute: [5, 5] })])).toBe(2);
  expect(minutes([share(100, { minute: [4, 4], day: [8, 500] })])).toBe(1);
  expect(minutes([share(100, {})])).toBe(0);
  expect(minutes([])).toBe(0);
});

test("a source that asked for a pause is worth a question", () => {
  expect(isTight(share(1, { day: [5, 5] }))).toBe(false);
  expect(isTight(share(1, { day: [5, 5] }, 1))).toBe(true);
});
