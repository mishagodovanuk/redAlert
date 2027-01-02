// Selection of pack updates.
import type { Offer } from "@osint/client";

/** Ids are only unique within a kind. */
export const keyOf = (o: Pick<Offer, "of" | "id">) => `${o.of}:${o.id}`;

/** Selected fields by key. Unedited entries are updated as a whole. */
export type Chosen = ReadonlyMap<string, ReadonlySet<string>>;

/** Preselects harmless updates. New hosts and edited entries need a decision. */
export const atFirst = (offers: Offer[]): Chosen =>
  new Map(offers.filter((o) => o.kind !== "edited" && !o.new_hosts.length).map((o) => [keyOf(o), new Set<string>()]));

/** Sources a recipe asks that are neither in the library nor chosen. */
export const lacking = (o: Offer, chosen: Chosen) => o.missing.filter((id) => !chosen.has(keyOf({ of: "source", id })));

export const taking = (offers: Offer[], chosen: Chosen) => offers.flatMap((o) => {
  const fields = chosen.get(keyOf(o));
  if (!fields || (o.kind === "edited" && !fields.size)) return [];
  return [{ of: o.of, id: o.id, base: o.base, fields: o.kind === "edited" ? [...fields] : null }];
});
