// Converts the Sherlock site list into username check sources.
//
// node tools/import-sherlock.mjs [data.json]           show changes
// node tools/import-sherlock.mjs [data.json] --write   update sources/sherlock/ and sources/off.json
//
// Downloads the version pinned in review.json if no file is given. Doesn't contact the sites. Manual
// decisions are in review.json.
import { readFileSync, writeFileSync } from "node:fs";
import path from "node:path";
import { fileURLToPath } from "node:url";
import { keep, readLock, slug } from "./keep-records.mjs";

const root = path.join(import.meta.dirname, "..");
const here = path.join(root, "tools/sherlock");
const lockFile = path.join(here, "lock.json");
const MAPPING = [
  "mapping:",
  "  - { id: account, each: $, value: $.page, type: account, relation: has_account, confidence: possible }",
  "  - { each: $, value: $.site, property: site, from: account, confidence: possible }"
];
/** Allowed headers. The others fake a browser or a consent. */
const HONEST = new Set(["accept-language", "x-requested-with"]);
const NAME = "{{input.value}}";
/** Valid characters of a host label. */
const IN_A_HOST = "^[a-zA-Z0-9][a-zA-Z0-9-]*$";

const q = (s) => JSON.stringify(s);
const row = (list) => `[${list.map(q).join(", ")}]`;
const list = (x) => (x === undefined ? [] : [x].flat());
const filled = (x) => typeof x === "string" ? x.replaceAll("{}", NAME) : Array.isArray(x) ? x.map(filled) : x && typeof x === "object" ? Object.fromEntries(Object.entries(x).map(([k, v]) => [k, filled(v)])) : x;

/** Converts a site to YAML. Throws for unknown options. */
export function record(key, site, review, category) {
  const ways = list(site.errorType);
  const strange = ways.filter((w) => !["status_code", "message", "response_url"].includes(w));
  if (strange.length || !ways.length) throw new Error(`${key}: unknown way to tell: ${strange}`);
  const name = review.names[key] ?? key;
  const page = filled(site.url);
  const ask = filled(review.ask[key] ?? site.urlProbe ?? site.url);
  const pattern = review.patterns[site.regexCheck] ?? site.regexCheck ?? (new URL(site.url.replace("{}", "x-name-x")).host.includes("x-name-x") ? IN_A_HOST : undefined);
  const headers = Object.entries(site.headers ?? {}).filter(([h]) => HONEST.has(h.toLowerCase()));
  const says = ways.includes("message") ? list(site.errorMsg) : [];
  if (ways.includes("message") && !says.length) throw new Error(`${key}: no text to look for`);
  const blocked = review.blocked[key] ?? [];
  const missing = says.filter((t) => !blocked.includes(t)).map(filled);
  // These always mean "not found".
  const codes = [...list(site.errorCode), ...list(review.codes[key])].filter((c) => c !== 404 && c !== 410);
  const lines = [
    "schema: 1", `name: ${q(name)}`, "kind: site",
    "description:", `  en: ${q(`Checks whether ${name} has a page with this username.`)}`, `  uk: ${q(`Перевіряє, чи є на ${name} сторінка з цим нікнеймом.`)}`,
    `categories: ${row([`Usernames/${category}`])}`, `website: ${q(site.urlMain)}`, "contact: passive",
    "input:", "  types: [username]"
  ];
  if (pattern) lines.push(`  pattern: ${q(pattern)}`);
  lines.push("requests:", "  - id: main", `    url: ${q(ask)}`);
  // HEAD is not enough, the body is needed to detect captchas.
  if (site.request_method === "POST") lines.push("    method: post");
  if (headers.length) lines.push(`    headers: { ${headers.map(([k, v]) => `${q(k)}: ${q(v)}`).join(", ")} }`);
  if (site.request_payload) lines.push("    body:", `      json: ${JSON.stringify(filled(site.request_payload))}`);
  if (codes.length) lines.push("response:", `  nothing_found: [${codes.join(", ")}]`);
  lines.push("site:", `  page: ${q(page)}`);
  if (missing.length) lines.push(`  missing_texts: ${row(missing)}`);
  if (blocked.length) lines.push(`  blocked_texts: ${row(blocked)}`);
  if (ways.includes("response_url")) lines.push("  moved_is_missing: true");
  lines.push(...MAPPING, "limits:", "  per_second: 1");
  if (review.per_minute[key]) lines.push(`  per_minute: ${review.per_minute[key]}`);
  lines.push("  retries: 1");
  return { name, body: `${lines.join("\n")}\n` };
}

/** All sites by key, plus everything that needs a manual review. */
export function build(sites, review, lock) {
  const category = new Map(Object.entries(review.categories).flatMap(([c, keys]) => keys.map((k) => [k, c])));
  const left = new Map(Object.entries(review.leave_out).flatMap(([why, keys]) => keys.map((k) => [k, why])));
  const decided = [...category.keys(), ...left.keys(), ...review.on, ...Object.keys(review.names), ...Object.keys(review.blocked), ...Object.keys(review.ask), ...Object.keys(review.codes), ...Object.keys(review.per_minute)];
  const look = [...new Set(decided)].filter((k) => !(k in sites)).map((k) => `decided, but not in the list: ${k}`);
  const made = new Map();
  const ids = new Set(Object.values(lock.entries ?? {}).map((x) => x.id));
  for (const [key, site] of Object.entries(sites)) {
    if (left.has(key)) continue;
    const c = category.get(key);
    if (!c) {
      look.push(`new, give it a category or leave it out: ${key} ${site.urlMain}${site.isNSFW ? " (adults only)" : ""}`);
      continue;
    }
    if (site.isNSFW && c !== "Adults only") look.push(`for adults only, but in "${c}": ${key}`);
    let id = lock.entries?.[key]?.id;
    if (!id) {
      const base = `site-${slug(review.names[key] ?? key)}`;
      id = base;
      for (let n = 2; ids.has(id); n++) id = `${base}-${n}`;
      ids.add(id);
    }
    made.set(key, { id, ...record(key, site, review, c) });
  }
  const off = [...made].filter(([k]) => !review.on.includes(k)).map(([, r]) => r.id).toSorted();
  for (const k of review.on) if (["Adults only", "Sensitive"].includes(category.get(k))) look.push(`must not be on from the start: ${k}`);
  return { made, off, look };
}

async function main(args) {
  const review = JSON.parse(readFileSync(path.join(here, "review.json"), "utf8"));
  const file = args.find((a) => !a.startsWith("--"));
  let raw;
  if (file) raw = readFileSync(file, "utf8");
  else {
    const from = `https://raw.githubusercontent.com/sherlock-project/sherlock/${review.commit}/sherlock_project/resources/data.json`;
    const reply = await fetch(from);
    if (!reply.ok) throw new Error(`${from}: ${reply.status}`);
    raw = await reply.text();
  }
  const { $schema: _, ...sites } = JSON.parse(raw);
  const { made, off, look } = build(sites, review, readLock(lockFile));
  const write = args.includes("--write") && !look.length;
  keep({ made, out: path.join(root, "sources/sherlock"), lockFile, raw, commit: review.commit, write, all: args.includes("--all") });
  if (write) writeFileSync(path.join(root, "sources/off.json"), `${JSON.stringify(off, null, 1)}\n`);
  for (const l of look) console.log(l);
  console.log(`${made.size} sites, ${made.size - off.length} of them on from the start${write ? "" : look.length ? "; nothing was written, decide about these first" : "; nothing was written, add --write"}`);
}

if (process.argv[1] === fileURLToPath(import.meta.url)) await main(process.argv.slice(2));
