import type { Quota } from "@osint/client";

/** Requests per source and the remaining quota. */
export type Share = { source: string; name: string; requests: number; quota: Quota | null };

/** Joins the shares of sources whose requests count together. The strictest limit of each span decides. */
export function joined(shares: readonly Share[]): Share[] {
  return [...Map.groupBy(shares, (s) => s.quota?.key ?? s).values()].flatMap((all) => {
    const [first] = all;
    if (!first?.quota || all.length < 2) return all;
    const quotas = all.flatMap((s) => s.quota ?? []);
    const strictest = (["minute", "hour", "day"] as const).flatMap((span) => {
      const limits = quotas.flatMap((q) => q.allowances.filter((a) => a.span === span));
      return limits.length ? [{ span, left: Math.min(...limits.map((a) => a.left)), limit: Math.min(...limits.map((a) => a.limit)) }] : [];
    });
    return [{ ...first, name: all.map((s) => s.name).join(", "), requests: all.reduce((n, s) => n + s.requests, 0), quota: { ...first.quota, allowances: strictest } }];
  });
}

/** Requests allowed by the hourly and daily limits, if fewer than needed. Lookups don't wait for those. */
export function tooFew({ requests, quota }: Share): number | null {
  const left = (quota?.allowances ?? []).filter((a) => a.span !== "minute").map((a) => a.left);
  const least = Math.min(...left);
  return least < requests ? least : null;
}

/** Minimum duration in minutes due to per-minute limits. Sources run in parallel. */
export function minutes(shares: readonly Share[]): number {
  return Math.max(0, ...shares.map((s) => {
    const m = s.quota?.allowances.find((a) => a.span === "minute");
    const sent = Math.min(s.requests, tooFew(s) ?? s.requests);
    return m && sent > m.left ? Math.ceil((sent - m.left) / m.limit) : 0;
  }));
}

/** Whether a limit is worth a confirmation. */
export const isTight = (s: Share): boolean => tooFew(s) !== null || s.quota?.paused_until != null;
