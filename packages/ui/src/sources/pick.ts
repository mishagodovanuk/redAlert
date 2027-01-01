// Derives a mapping rule from a value clicked in the reply.
import type { MappingRule, SourceRecord } from "@osint/client";
import { blankRule } from "./record";

/** Path of keys and indexes. */
export type Way = readonly (string | number)[];

const named = (s: string) => (/^[A-Za-z_][A-Za-z0-9_]*$/.test(s) ? `.${s}` : `['${s.replace(/[\\']/g, "\\$&")}']`);
const holds = (v: unknown): v is object => typeof v === "object" && v !== null;

/** JSON paths of the rows, and of the value within a row. */
export function pathsOf(data: unknown, way: Way): Pick<MappingRule, "each" | "value"> {
  let at = data;
  let row = 0;
  const steps = way.map((s, i) => {
    const inside = Array.isArray(at) ? at : null;
    at = holds(at) ? (at as Record<string | number, unknown>)[s] : undefined;
    // The innermost array with more than one item is the list of rows.
    if (inside && inside.length > 1 && holds(at)) row = i + 1;
    if (typeof s === "string") return named(s);
    // Arrays of arrays: the index is a column.
    return !holds(at) && typeof way[i - 1] === "number" ? `[${s}]` : "[*]";
  });
  return { each: `$${steps.slice(0, row).join("")}`, value: `$${steps.slice(row).join("")}` };
}

/** Property name derived from the field name. */
export function factName(way: Way): string {
  const last = way.findLast((s) => typeof s === "string" && s !== "#text") ?? "value";
  return String(last).replace(/([a-z0-9])([A-Z])/g, "$1_$2").toLowerCase().replace(/[^\p{L}\p{N}]+/gu, "_").replace(/^_+|_+$/g, "") || "value";
}

/** Adds a rule, replacing an empty one. */
export function withRule(r: SourceRecord, request: string, paths: Pick<MappingRule, "each" | "value">, makes: Pick<MappingRule, "type" | "property">): SourceRecord {
  const rule: MappingRule = { ...blankRule(), ...paths, ...makes, relation: makes.type ? "related_to" : null, request: r.requests.length > 1 ? request : null };
  return { ...r, mapping: [...r.mapping.filter((m) => m.value !== ""), rule] };
}
