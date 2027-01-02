// Helpers for source records, without side effects.
import type { Auth, Change, LimitRules, ListRules, LocalText, MappingRule, NameRule, Pages, PagesBy, SiteRules, SourceKind, SourceRecord, SourceRequest } from "@osint/client";
import type { Lang } from "../i18n";

/** In display order. */
export const KINDS: readonly SourceKind[] = ["http", "site", "dns", "phone", "list", "script", "link"];

export type Json = null | boolean | number | string | Json[] | { [key: string]: Json };

const LIMITS: LimitRules = { parallel: 1, retries: 3, results: 500, timeout_seconds: 30, largest_reply_mb: 10, keep_hours: 24 };

export const blankRequest = (id: string): SourceRequest => ({ id, types: [], method: "get", url: "", query: {}, headers: {}, take: {}, choose: false });
export const blankPages = (by: PagesBy): Pages => ({ by, start: 1, step: 1, next: by === "number" ? null : "$.next", most: 5 });
export const blankName = (): NameRule => ({ each: "$", value: "$.name", means: "name" });
export const blankRule = (): MappingRule =>
  ({ each: "$", value: "", change: [], type: "domain", verdict: false, relation: "related_to", reverse: false, confidence: "likely" });

export const blankSite = (): SiteRules => ({ page: "https://", found_texts: [], missing_texts: [], blocked_texts: [], moved_is_missing: false });

/** Merges values with defaults. */
const fill = <T extends object>(usual: Partial<T>, given: T | undefined): T => ({ ...usual, ...given }) as T;

/** The engine omits empty fields, but the form needs them. */
export function whole(r: SourceRecord): SourceRecord {
  const { input, requests, response, mapping, limits, dns, auth, list, site, phone, script } = r as { [K in keyof SourceRecord]?: SourceRecord[K] };
  return {
    ...r,
    schema: r.schema ?? 1,
    description: r.description ?? "",
    notes: r.notes ?? "",
    categories: r.categories ?? [],
    tags: r.tags ?? [],
    contact: r.contact ?? "passive",
    shares: r.shares ?? [],
    non_commercial: r.non_commercial ?? false,
    input: fill({ types: [], change: [], numbers: {}, params: {} }, input),
    requests: (requests ?? []).map((q) => ({ ...fill(blankRequest(q.id), q), ...(q.pages && { pages: fill({ start: 1, step: 1, most: 5, by: "number" }, q.pages) }) })),
    response: fill({ format: "json", columns: [], nothing_found: [], bad_key: [401, 403], rate_limited: [429], says: [] }, response),
    mapping: (mapping ?? []).map((m) => ({ ...fill({ change: [], verdict: false, reverse: false, confidence: "likely" }, m), ...(m.official && { official: fill({ change: [] }, m.official) }), ...(m.percent && { percent: fill({ change: [] }, m.percent) }) })),
    limits: fill(LIMITS, limits),
    ...(dns && { dns: fill({ servers: [] }, dns) }),
    ...(list && { list: { ...fill<ListRules>({ entries: [], compare: "name", types: {}, least: 80 }, list), names: (list.names ?? []).map((n) => fill({ each: "$", means: "name" }, n)) } }),
    ...(site && { site: fill(blankSite(), site) }),
    ...(phone && { phone: fill({ country: null }, phone) }),
    ...(script && { script: fill({ arguments: [], folder: null }, script) }),
    ...(auth && { auth: fill({ place: "header", optional: false }, auth) })
  };
}

/** Minimal record of a kind. */
export function blank(kind: SourceKind, name = ""): SourceRecord {
  // Defaults for lists of people and companies, which are far larger than replies.
  const list = kind === "list" && { response: { format: "csv" }, limits: { largest_reply_mb: 100 } };
  // Single retry, since there are many other sites.
  const site = kind === "site" && { limits: { retries: 1 } };
  // No retries: scripts may have side effects.
  const script = kind === "script" && { limits: { timeout_seconds: 300, retries: 0 } };
  const types = list ? ["person", "company"] : site ? ["username"] : kind === "phone" ? ["phone"] : ["domain"];
  const r = { schema: 1, name, kind, input: { types }, ...list, ...site, ...script } as unknown as SourceRecord;
  return asKind(whole(r), kind, {})[0];
}

/** Match details of a list entry. */
export const MATCH = "name_match";

/** Phone number type. */
export const NUMBER_TYPE = "number_type";

const ACCOUNT: MappingRule[] = [
  { ...blankRule(), id: "account", value: "$.page", type: "account", relation: "has_account", confidence: "possible" },
  { ...blankRule(), value: "$.site", type: null, relation: null, property: "site", from: "account", confidence: "possible" }
];

/** Default mapping for phone numbers. */
const NUMBER: MappingRule[] = (["country", NUMBER_TYPE] as const).flatMap((property) => [false, true].map((assumed): MappingRule => ({
  // If the country was not part of the number, country and type are only assumptions.
  ...blankRule(), each: `$[?@.assumed == ${assumed}]`, value: property === "country" ? "$.country" : "$.type", type: null, relation: null, property, confidence: assumed ? "possible" : "likely"
})));

const OF_KIND = ["link", "dns", "requests", "auth", "list", "site", "phone", "script", "mapping"] as const;
export type Parked = Partial<Pick<SourceRecord, (typeof OF_KIND)[number]>>;
const USED: Record<SourceKind, readonly (typeof OF_KIND)[number][]> = { http: ["requests", "auth", "mapping"], dns: ["dns", "mapping"], link: ["link"], list: ["requests", "auth", "list", "mapping"], site: ["requests", "auth", "site", "mapping"], phone: ["phone", "mapping"], script: ["script", "auth"] };

/** Converts a record to another kind. Returns the removed parts as well, so switching back loses nothing. */
export function asKind(r: SourceRecord, kind: SourceKind, parked: Parked): [SourceRecord, Parked] {
  const fresh: Parked = {
    link: "https://",
    dns: { records: ["A"], servers: [] },
    requests: [{ ...blankRequest("main"), url: "https://" }],
    site: blankSite(),
    phone: { country: null },
    script: { program: "", arguments: [], folder: null },
    mapping: kind === "site" ? ACCOUNT : kind === "phone" ? NUMBER : [kind === "list" ? { ...blankRule(), each: "$.entries[*]", value: "$.match.text", type: null, relation: null, property: MATCH } : blankRule()],
    list: { entries: [], compare: r.input.types.some((x) => x === "person" || x === "company") ? "name" : "value", names: [blankName()], types: {}, least: 80 },
    auth: null
  };
  const all: Record<string, unknown> = { ...fresh, ...parked };
  for (const f of OF_KIND) {
    const v = r[f];
    if (v && (!Array.isArray(v) || v.length)) all[f] = v;
  }
  // Scripts get the key through stdin. The original setting is kept for switching back.
  if (r.kind === "script" && r.auth && parked.auth) all.auth = { ...r.auth, place: parked.auth.place, name: parked.auth.name ?? null };
  const next: Record<string, unknown> = { ...r, kind, link: null, dns: null, list: null, site: null, phone: null, script: null, requests: [], auth: null, mapping: [] };
  for (const f of USED[kind]) next[f] = all[f];
  if (kind === "script" && next.auth) next.auth = { ...(next.auth as Auth), place: "header", name: null };
  return [next as unknown as SourceRecord, all as Parked];
}

// ---- Field access by path, as in the engine: requests[0].url

const steps = (path: string) => path.split(/[.[\]]+/).filter(Boolean);

export function read(from: unknown, path: string): unknown {
  let v = from;
  for (const s of steps(path)) v = v === null || v === undefined ? undefined : (v as Record<string, unknown>)[s];
  return v;
}

/** Immutable update, keeps the identity of everything else. */
export function write<T>(into: T, path: string, value: unknown): T {
  const put = (v: unknown, [first, ...rest]: string[]): unknown => {
    if (first === undefined) return value;
    const next = put((v as Record<string, unknown> | null | undefined)?.[first], rest);
    if (Array.isArray(v)) return v.with(Number(first), next);
    return { ...(v as object), [first]: next };
  };
  return put(into, steps(path)) as T;
}

/** One argument per line. Only empty lines are dropped. */
export const linesOf = (text: string) => text.split(/\r?\n/).filter((x) => x.trim() !== "");

/** First field matching a flaw. */
export const covers = (field: string, flaw: string) => flaw === field || flaw.startsWith(`${field}.`) || flaw.startsWith(`${field}[`);

export const TABS = ["general", "input", "request", "auth", "list", "response", "mapping", "limits"] as const;
export type Tab = (typeof TABS)[number];
export const tabsOf = (kind: SourceKind): Tab[] =>
  kind === "script" ? ["general", "input", "request", "auth", "limits"] : kind === "list" ? [...TABS] : kind === "http" || kind === "site" ? TABS.filter((x) => x !== "list") : kind === "dns" || kind === "phone" ? ["general", "input", "request", "mapping", "limits"] : ["general", "input", "request"];
export function tabOf(field: string): Tab {
  const first = steps(field)[0] ?? "";
  if (first === "link" || first === "dns" || first === "phone" || first === "script" || first === "requests") return "request";
  if (field === "site.page") return "request";
  if (first === "site") return "response";
  if (first === "fallback") return "limits";
  if (first === "shares") return "input";
  return (TABS as readonly string[]).includes(first) ? (first as Tab) : "general";
}

// ---- Comparison

/** Canonical JSON: sorted keys, without empty fields. */
function plain(v: unknown, exact = false): Json {
  if (v === null || v === undefined || typeof v !== "object") return (v ?? null) as Json;
  if (Array.isArray(v)) return v.map((x) => plain(x, exact));
  const out: { [k: string]: Json } = {};
  for (const [k, x] of Object.entries(v).toSorted(([a], [b]) => (a < b ? -1 : 1))) {
    // `null` is significant inside a JSON body.
    if (exact || (x !== null && x !== undefined)) out[k] = plain(x, exact || k === "json");
  }
  return out;
}
export const same = (a: SourceRecord, b: SourceRecord) => JSON.stringify(plain(whole(a))) === JSON.stringify(plain(whole(b)));

export type Difference = { field: string; before: string | null; after: string | null };

export const compare = (a: SourceRecord, b: SourceRecord) => differences(whole(a), whole(b));

export function differences(a: unknown, b: unknown): Difference[] {
  const leaves = (v: Json, at: string, out: Map<string, string>) => {
    if (v === null || typeof v !== "object") out.set(at, typeof v === "string" ? v : JSON.stringify(v));
    else if (Array.isArray(v)) v.forEach((x, i) => leaves(x, `${at}[${i}]`, out));
    else for (const [k, x] of Object.entries(v)) leaves(x, at ? `${at}.${k}` : k, out);
    return out;
  };
  const before = leaves(plain(a), "", new Map());
  const after = leaves(plain(b), "", new Map());
  return [...new Set([...before.keys(), ...after.keys()])]
    .filter((k) => before.get(k) !== after.get(k))
    .map((field) => ({ field, before: before.get(field) ?? null, after: after.get(field) ?? null }));
}

// ---- Keys in fields

export type Moved = { record: SourceRecord; secret: string; auth: Pick<Auth, "place" | "name"> };

/** Value a flaw refers to. Header names may contain dots, so the path alone is ambiguous. */
export function valueAt(r: SourceRecord, field: string): unknown {
  const m = /^requests\[(\d+)\]\.(headers|query|body\.form)\.(.+)$/.exec(field);
  if (!m) return read(r, field);
  return (read(r, `requests[${m[1]}].${m[2]}`) as Record<string, unknown> | undefined)?.[m[3] as string];
}

/** Extracts a key from a header or parameter. `null` for other fields, where its extent is unknown. */
export function takeSecret(r: SourceRecord, field: string): Moved | null {
  const m = /^requests\[(\d+)\]\.(headers|query)\.(.+)$/.exec(field);
  if (!m || r.auth) return null;
  const [, at, where, name] = m as unknown as [string, string, "headers" | "query", string];
  const request = r.requests[Number(at)];
  const value = request?.[where][name];
  if (!value || value.includes("{{")) return null;
  const { [name]: _, ...rest } = request[where];
  const record = write(r, `requests[${at}].${where}`, rest);
  const bearer = where === "headers" && name.toLowerCase() === "authorization" ? /^bearer\s+(.+)$/i.exec(value)?.[1] : undefined;
  if (bearer) return { record, secret: bearer, auth: { place: "bearer", name: null } };
  return { record, secret: value, auth: { place: where === "headers" ? "header" : "query", name } };
}

// ---- Misc

/** Requested language, then English, then any. */
export function textIn(text: LocalText | undefined, lang: Lang): string {
  if (!text) return "";
  return typeof text === "string" ? text : (text[lang] ?? text.en ?? Object.values(text)[0] ?? "");
}

export const STEPS = ["trim", "lowercase", "strip_www", "strip_wildcard", "trim_dot", "split_lines", "split", "extract", "replace", "sha256", "date", "default"] as const;
export type Step = (typeof STEPS)[number];
export const stepOf = (c: Change): Step => (typeof c === "string" ? c : (Object.keys(c)[0] as Step));
export function newStep(s: Step): Change {
  switch (s) {
    case "split": return { split: "," };
    case "extract": return { extract: "" };
    case "replace": return { replace: { find: "", with: "" } };
    case "default": return { default: "" };
    default: return s;
  }
}

/** True if both have the same name in any language, ignoring case. */
export function sameName(a: LocalText, b: LocalText): boolean {
  const all = (x: LocalText) => (typeof x === "string" ? [x] : Object.values(x)).map((n) => (n ?? "").trim().toLowerCase());
  const names = all(a);
  return all(b).some((n) => names.includes(n));
}

/** Best guess for the name in YAML that cannot be read. */
export const nameIn = (yaml: string) => /^name:\s*(.+)$/m.exec(yaml)?.[1]?.trim().slice(0, 100);

/** Multi-document YAML. */
export const documents = (text: string) => text.split(/^---[ \t]*\r?$/m).filter((d) => d.replace(/^\s*#.*$/gm, "").trim());

export const DNS_TYPES = ["A", "AAAA", "MX", "NS", "TXT", "CNAME", "SOA", "CAA", "PTR"];

/** Example values, all from ranges reserved for documentation. */
export const EXAMPLES: Record<string, string> = {
  domain: "example.com", ip: "192.0.2.1", asn: "AS64496", netblock: "192.0.2.0/24", url: "https://example.com/page", email: "info@example.com", username: "example", phone: "+442079460000"
};
