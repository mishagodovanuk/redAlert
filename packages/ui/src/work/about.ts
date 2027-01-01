// Guesses the entity a browser page is about, as a preselection.
import type { EntityRow } from "@osint/client";
import type { Visit } from "../app/state";

const hostOf = (page: string) => URL.parse(page)?.hostname.replace(/^www\./, "") ?? "";

/** The entity it was opened for, the only selected one, or the one matching the page. */
export function aboutPage(page: string, entities: Iterable<EntityRow>, selected: ReadonlySet<number>, visits: readonly Visit[]): number | null {
  const all = [...entities];
  const there = new Set(all.map((e) => e.id));
  const host = hostOf(page);
  const opened = visits.find((v) => host !== "" && hostOf(v.page) === host && there.has(v.entity));
  if (opened) return opened.entity;
  const [one, more] = [...selected].filter((id) => there.has(id));
  if (one !== undefined && more === undefined) return one;
  return (all.find((e) => e.type === "url" && e.value === page) ?? all.find((e) => e.type === "domain" && e.value === host))?.id ?? null;
}
