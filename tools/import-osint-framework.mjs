// Converts the OSINT Framework directory into link sources.
//
// node tools/import-osint-framework.mjs [arf.json]           show changes
// node tools/import-osint-framework.mjs [arf.json] --write   update sources/osint-framework/
//
// Downloads the version pinned in review.json if no file is given. Manual decisions are in review.json.
// Records edited by hand are not overwritten.
import { readFileSync } from "node:fs";
import path from "node:path";
import { keep, readLock, slug } from "./keep-records.mjs";

const root = path.join(import.meta.dirname, "..");
const here = path.join(root, "tools/osint-framework");
const out = path.join(root, "sources/osint-framework");
const args = process.argv.slice(2);
const review = JSON.parse(readFileSync(path.join(here, "review.json"), "utf8"));
const byKey = (table) => Object.fromEntries(Object.entries(table).filter(([k]) => k).map(([k, v]) => [keyOf(`https://${k}`), v]));
for (const table of ["names", "types", "links", "moved"]) review[table] = byKey(review[table]);
const lockFile = path.join(here, "lock.json");
const lock = readLock(lockFile);

/** Key in review.json: normalised URL. */
export function keyOf(url) {
  const m = /^https?:\/\/(?:www\.)?([^/?#]+)([^#]*)(#q=.*)?/i.exec(url.trim());
  return m ? (m[1].replace(/:443$/, "") + m[2] + (m[3] ?? "")).toLowerCase().replace(/\/(?=$|\?)/, "").replace(/\?$/, "") : url.trim().toLowerCase();
}

const EXACT = {
  domain: ["domain", "domain name", "website", "hostname", "host", "email domain", "target domain", "fqdn", "domain url", "website domain", "hosts", "ch or li domain name"],
  ip: ["ip", "ip address", "ipv4 address", "target ip"],
  asn: ["asn", "as number", "autonomous system"],
  netblock: ["cidr block", "ip range", "prefix", "ipv6 cidr block"],
  url: ["url", "website url", "shortened url", "web page url", "target page url", "webpage", "page url", "phishing url", "image url", "suspicious url", "direct image url", "url or webpage", "archived url"],
  email: ["email", "email address", "full email address", "gmail address", "sample email address"],
  username: ["username", "github username", "twitter username", "twitter/x username", "instagram username", "reddit username", "tiktok username", "pinterest username", "threads username", "mastodon username", "x username", "flickr username"],
  phone: ["phone number", "phone", "mobile number", "us/canada phone number", "telephone number", "phone number in e.164 format"],
  person: ["person name", "full name", "first and last name", "registrant name", "officer name", "first name or surname", "person", "individual", "individual name", "politician name", "inventor name", "founder name", "investor name", "name of a person", "employee name", "donor name"],
  company: ["company name", "company", "business name", "organization", "organization name", "company info", "company information", "business"],
  address: ["address", "physical address", "street address"],
  location: ["coordinates", "location query", "place name", "location"],
  file_hash: ["file hash", "hash", "md5 hash", "sha-1 hash", "sha256 hash", "hash value", "md5", "sha-256", "sha1"],
  vulnerability: ["cve", "cve id"],
  malware: ["malware family", "malware name", "family name"]
};
const TYPE = new Map(Object.entries(EXACT).flatMap(([t, all]) => all.map((x) => [x, t])));
const ORDER = Object.keys(EXACT);
const PEOPLE = /^(People Search Engines|Telephone Numbers|Public Records|Compliance)/;

/** Only unambiguous phrases. Everything else needs a decision in review.json. */
export function typesIn(text, category) {
  const found = new Set();
  const plain = String(text ?? "").toLowerCase().replace(/\([^)]*\)/g, "");
  for (const part of plain.split(/,|;|\bor\b|\band\/or\b|\band\b/)) {
    const p = part.trim().replace(/^(?:an?|the|optional|known|target|public) /, "").replace(/[.]$/, "");
    const one = p.replace(/addresses$/, "address").replace(/hashes$/, "hash").replace(/companies$/, "company").replace(/(?<!s)s$/, "");
    const t = TYPE.get(p) ?? TYPE.get(one);
    if (t) found.add(t);
    else if (p === "name" && PEOPLE.test(category)) found.add("person");
  }
  // "Person or entity name" and "first and last name" are covered by the patterns above.
  if (/\b(person|individual) (or|and) (entity|business|organization) name/.test(plain)) for (const t of ["person", "company"]) found.add(t);
  if (/\bfirst and last name/.test(plain)) found.add("person");
  return ORDER.filter((t) => found.has(t));
}

const MARKS = /\s*\((?:T|M|D|R|R\$)\)/g;
const text = (s) => (typeof s === "string" ? s.replace(/\s+/g, " ").trim() : "");
const sentence = (s) => (/[.!?]$/.test(s) ? s : `${s}.`);
const outOf = new Map(Object.entries(review.leave_out).flatMap(([why, keys]) => keys.map((k) => [/^[A-Z].*\/$|^javascript:$/.test(k) ? k : keyOf(`https://${k}`), why])));
const used = new Set();
function decided(table, key) {
  if (table[key] === undefined) return undefined;
  used.add(key);
  return table[key];
}

function categoryOf(p) {
  const two = p.slice(0, 2).join("/");
  const c = review.categories[two];
  if (c) return c;
  const top = review.categories[p[0]] ?? p[0];
  return p.length < 2 ? top : `${top}/${p[1]}`;
}

function* entries(node, p = []) {
  for (const c of node.children ?? []) {
    if (c.children) yield* entries(c, [...p, c.name]);
    else yield { path: p, ...c };
  }
}

function build(list) {
  const left = new Map();
  const drop = (why, e) => left.set(why, [...(left.get(why) ?? []), e.name]);
  const groups = new Map();
  for (const e of entries(list)) {
    const key = keyOf(e.url);
    const where = `${e.path.join("/")}/`;
    const rule = [...outOf.keys()].find((k) => k === key || (k.endsWith("/") && where.startsWith(k)) || (k === "javascript:" && !/^https?:/i.test(e.url)));
    if (rule) {
      used.add(rule);
      drop(outOf.get(rule), e);
    } else if (e.deprecated) drop("is marked as outdated in the list", e);
    else if (e.status === "down" || e.status === "defunct") drop("is marked as down in the list", e);
    else groups.set(key, [...(groups.get(key) ?? []), e]);
  }
  const ids = new Set(Object.values(lock.entries ?? {}).map((x) => x.id));
  const made = new Map();
  for (const [key, all] of groups) {
    // Merge duplicates: take the most complete entry with all categories.
    const e = all.toSorted((a, b) => Number(!!b.description) - Number(!!a.description))[0];
    const linked = decided(review.links, key);
    const name = decided(review.names, key) ?? text(e.name.replace(MARKS, ""));
    const local = all.every((x) => x.localInstall) || (/\(T\)/.test(e.name) && /^(github|gitlab)\.com/.test(key));
    const types = linked ? linked.slice(1) : decided(review.types, key) ?? (local ? [] : [...new Set(all.flatMap((x) => typesIn(x.input, x.path[0])))].toSorted((a, b) => ORDER.indexOf(a) - ORDER.indexOf(b)));
    const unknown = !/^(passive|active)$/i.test(e.opsec ?? "");
    const active = /^active$/i.test(e.opsec ?? "") || (unknown && types.length > 0 && e.opsec);
    const tags = [];
    if (local && !linked) tags.push("to install");
    if (e.googleDork || /\(D\)/.test(e.name)) tags.push("search engine");
    if (e.pricing?.startsWith("free/") || e.pricing === "freemium") tags.push("partly paid");
    else if (e.pricing === "free" || e.pricing === "paid") tags.push(e.pricing);
    if (e.registration || /\(R/.test(e.name)) tags.push("needs an account");
    if (e.invitationOnly) tags.push("by invitation");
    if (e.api) tags.push("can be automated");
    if (e.status === "degraded") tags.push("unreliable");
    const input = text(e.input);
    const notes = [
      text(e.bestFor) && `Best for: ${sentence(text(e.bestFor))}`,
      input && !/^(n\/a|unknown|none|no input)/i.test(input) && `Takes: ${sentence(input)}`,
      text(e.opsecNote) && `Who notices: ${sentence(text(e.opsecNote))}`
    ].filter(Boolean).join("\n");
    let id = lock.entries?.[key]?.id;
    if (!id) {
      id = slug(name) || slug(key);
      if (ids.has(id)) id = slug(`${id}-${key.split(/[/?]/)[0]}`);
      for (let n = 2, base = id; ids.has(id); n++) id = `${base}-${n}`;
      ids.add(id);
    }
    const link = linked?.[0] ?? decided(review.moved, key) ?? e.url.trim().replace(/^(https:\/\/[^/]+):443/, "$1").replace(/#\*$/, "").replace(/\?$/, "");
    made.set(key, { id, name, description: text(e.description), categories: [...new Set(all.map((x) => categoryOf(x.path)))], tags, website: linked && link.includes("{{") ? `${new URL(e.url).origin}/` : null, notes, contact: active ? "active" : "passive", types, link });
  }
  return { made, left };
}

const q = (s) => JSON.stringify(s);
const row = (list) => `[${list.map(q).join(", ")}]`;
function yaml(r) {
  const lines = ["schema: 1", `name: ${q(r.name)}`, "kind: link"];
  if (r.description) lines.push("description:", `  en: ${q(r.description)}`);
  lines.push(`categories: ${row(r.categories)}`);
  if (r.tags.length) lines.push(`tags: ${row(r.tags)}`);
  if (r.website) lines.push(`website: ${q(r.website)}`);
  if (r.notes) lines.push("notes:", `  en: ${q(r.notes)}`);
  lines.push(`contact: ${r.contact}`, "input:", `  types: [${r.types.join(", ")}]`, `link: ${q(r.link)}`);
  return `${lines.join("\n")}\n`;
}

const file = args.find((a) => !a.startsWith("--"));
let raw;
if (file) raw = readFileSync(file, "utf8");
else {
  const from = `https://raw.githubusercontent.com/lockfale/OSINT-Framework/${review.commit}/public/arf.json`;
  const reply = await fetch(from);
  if (!reply.ok) throw new Error(`${from}: ${reply.status}`);
  raw = await reply.text();
}
const { made, left } = build(JSON.parse(raw));
const write = args.includes("--write");
const all = args.includes("--all");

for (const [why, names] of left) console.log(`left out, ${why}: ${names.length}${all ? `\n    ${names.join(", ")}` : ""}`);
keep({ made: new Map([...made].map(([key, r]) => [key, { ...r, body: yaml(r) }])), out, lockFile, raw, commit: file ? undefined : review.commit, write, all });
const twice = Object.entries(Object.groupBy(made.values(), (r) => r.name.toLowerCase())).filter(([, all]) => all.length > 1);
for (const [name, all] of twice) console.log(`same name: ${name}: ${all.map((r) => r.link).join("  ")}`);
const known = [...outOf.keys(), ...Object.keys(review.links), ...Object.keys(review.types), ...Object.keys(review.names), ...Object.keys(review.moved)].filter((k) => k && !used.has(k));
if (known.length) console.log(`decisions about entries that are not in the list: ${known.join(", ")}`);
const typed = [...made.values()].filter((r) => r.types.length);
console.log(`${made.size} sources, ${typed.length} of them take a value, ${typed.filter((r) => r.link.includes("{{")).length} open the page for it${write ? "" : "; nothing was written, add --write"}`);
if (args.includes("--types")) for (const r of made.values()) console.log(`${r.types.join("+") || "-"} | ${r.name} | ${/Takes: (.*)/.exec(r.notes)?.[1] ?? ""}`);
