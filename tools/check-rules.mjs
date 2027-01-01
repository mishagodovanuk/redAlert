// Checks rules that the compilers can't: crate dependencies, no provider names in Rust, add-on permissions.
import { execFileSync } from "node:child_process";
import { readdirSync, readFileSync } from "node:fs";
import path from "node:path";

const root = path.join(import.meta.dirname, "..");
const ADAPTERS = ["osint-store", "osint-library", "osint-platform", "osint-plugins", "osint-kinds", "osint-files", "osint-browser"];
const SHELL = ["osint-api", "osint-engine", ...ADAPTERS]; // engine: only for wiring at startup
const MAY_USE = {
  "osint-model": [],
  "osint-engine": ["osint-model"],
  "osint-api": ["osint-engine", "osint-model"],
  ...Object.fromEntries(ADAPTERS.map((a) => [a, ["osint-engine", "osint-model"]])),
  // Single SQLite build shared by all databases.
  "osint-sqlite": [],
  ...Object.fromEntries(["osint-store", "osint-library"].map((a) => [a, ["osint-engine", "osint-model", "osint-sqlite"]])),
  "osint-cli": SHELL,
  "osint-desktop": SHELL
};
const NOT_IN_CORE = /^(tauri|rusqlite|reqwest|hickory|wry)/; // technology stays in adapters and shells
const PROVIDERS = /crt\.?sh|cert ?spotter|virus ?total|shodan|ripestat|geolite|maxmind|urlscan|abuseipdb|abuse\.ch|urlhaus|threatfox|malwarebazaar|gleif|companies ?house|wikidata|sherlock|wayback|gravatar|bluesky|mastodon|\bofac\b/i;

const problems = [];
const meta = JSON.parse(execFileSync("cargo", ["metadata", "--no-deps", "--format-version", "1"], { cwd: root, encoding: "utf8", maxBuffer: 1 << 26 }));
for (const p of meta.packages) {
  const allowed = MAY_USE[p.name];
  if (!allowed) {
    problems.push(`${p.name}: new crate, add it to MAY_USE in tools/check-rules.mjs`);
    continue;
  }
  for (const d of p.dependencies) {
    if (d.name.startsWith("osint-") && !allowed.includes(d.name)) problems.push(`${p.name} must not use ${d.name}`);
    if (["osint-model", "osint-engine", "osint-api"].includes(p.name) && NOT_IN_CORE.test(d.name)) problems.push(`${p.name} must not use ${d.name}: put it behind a port`);
  }
}
const SKIP = new Set(["target", "node_modules", "gen", "dist"]);
function walk(dir, ext) {
  return readdirSync(dir, { withFileTypes: true }).flatMap((e) => {
    const f = path.join(dir, e.name);
    if (e.isDirectory()) return SKIP.has(e.name) ? [] : walk(f, ext);
    return ext.test(e.name) ? [f] : [];
  });
}
function scan(files, pattern, why) {
  for (const f of files) {
    for (const [i, line] of readFileSync(f, "utf8").split("\n").entries()) {
      if (pattern.test(line)) problems.push(`${path.relative(root, f)}:${i + 1} ${why}`);
    }
  }
}
scan([...walk(path.join(root, "crates"), /\.rs$/), ...walk(path.join(root, "apps"), /\.rs$/)], PROVIDERS, "names a provider: sources are data");
scan(walk(path.join(root, "packages/ui/src"), /\.tsx?$/), /@tauri-apps/, "uses Tauri directly: go through the client");

// Source categories are translated.
const texts = ["en", "uk"].map((l) => [l, JSON.parse(readFileSync(path.join(root, `packages/ui/src/i18n/${l}.json`), "utf8"))]);
const categories = new Set(walk(path.join(root, "sources"), /\.yaml$/).flatMap((f) => {
  const [, line] = /^categories: \[(.*)\]$/m.exec(readFileSync(f, "utf8")) ?? [];
  if (!line) problems.push(`${path.relative(root, f)}: no categories on one line`);
  return (line ?? "").split(/[,/]/).map((c) => c.trim().replace(/^"|"$/g, ""));
}));
for (const c of categories) for (const [l, all] of texts) if (c && !(`category.${c}` in all)) problems.push(`${l}.json has no name for the category "${c}"`);

// Add-on: minimal permissions, both languages, no remote code.
const addon = path.join(root, "addon");
const about = JSON.parse(readFileSync(path.join(addon, "manifest.json"), "utf8"));
const may = [...about.permissions].sort().join();
if (may !== "activeTab,nativeMessaging,scripting") problems.push(`the add-on asks for other rights: ${may}`);
for (const more of ["host_permissions", "optional_permissions", "optional_host_permissions", "content_scripts", "externally_connectable", "web_accessible_resources"]) if (more in about) problems.push(`the add-on must not have ${more}`);
const said = ["en", "uk"].map((l) => JSON.parse(readFileSync(path.join(addon, "_locales", l, "messages.json"), "utf8")));
const [inEn, inUk] = said.map((all) => Object.keys(all).sort().join());
if (inEn !== inUk) problems.push("the add-on does not say the same in both languages");
const parts = walk(addon, /\.(js|html|json)$/).filter((f) => !f.includes("_locales")).map((f) => [f, readFileSync(f, "utf8")]);
for (const [f, text] of parts) {
  if (/innerHTML|insertAdjacentHTML|\beval\(|new Function|fetch\(|XMLHttpRequest|WebSocket|chrome\.storage/.test(text)) problems.push(`${path.relative(root, f)} does more than hand over a page`);
}
for (const key of Object.keys(said[0])) if (!parts.some(([, text]) => new RegExp(`["_]${key}(?:"|__)`).test(text))) problems.push(`no part of the add-on says "${key}"`);

if (problems.length > 0) {
  console.error(problems.join("\n"));
  process.exit(1);
}
console.log(`rules hold for ${meta.packages.length} crates`);
