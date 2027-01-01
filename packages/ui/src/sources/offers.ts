// Selection of pack updates.
import type { Offer } from "@osint/client";

/** Selected fields per source. Unedited sources are updated as a whole. */
export type Chosen = ReadonlyMap<string, ReadonlySet<string>>;

/** Preselects harmless updates. New hosts and edited sources need a decision. */
export const atFirst = (offers: Offer[]): Chosen =>
  new Map(offers.filter((o) => o.kind !== "edited" && !o.new_hosts.length).map((o) => [o.source, new Set<string>()]));

export const taking = (offers: Offer[], chosen: Chosen) => offers.flatMap((o) => {
  const fields = chosen.get(o.source);
  if (!fields || (o.kind === "edited" && !fields.size)) return [];
  return [{ source: o.source, base: o.base, fields: o.kind === "edited" ? [...fields] : null }];
});
