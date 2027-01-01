import type { Quota } from "@osint/client";

/** Requests per source and the remaining quota. */
export type Share = { source: string; name: string; requests: number; quota: Quota | null };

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
