// Collects the licences of everything bundled with the desktop app, for all systems together.
//
// node tools/notices.mjs           write packages/ui/src/notices.txt
// node tools/notices.mjs --check   fail if it is outdated
import { spawnSync } from "node:child_process";
import { existsSync, readdirSync, readFileSync, realpathSync, writeFileSync } from "node:fs";
import path from "node:path";

const root = path.join(import.meta.dirname, "..");
const target = path.join(root, "packages/ui/src/notices.txt");
const own = (name) => path.join(root, "tools", name);
const text = (file) => readFileSync(file, "utf8").replace(/^\uFEFF/, "").replaceAll("\r", "").split("\n").map((l) => l.trimEnd()).join("\n").trim();
const LICENCE = /^(un)?licen[cs]e|^copying|^notice|^copyright/i;

/** Packages without a licence file. Texts taken from their repositories. */
const LEFT_OUT = { "webview2-com": "licences/webview2-com.txt", "webview2-com-sys": "licences/webview2-com.txt", "alloc-stdlib": "licences/alloc-stdlib.txt", "ts-rs": "licences/ts-rs.txt", "murmurhash-js": "licences/murmurhash-js.txt", dlopen2: "licences/dlopen2.txt", "libappindicator-sys": "licences/libappindicator-sys.txt" };
// One repository with many packages.
for (const n of ["block2", "dispatch2", "objc2", "objc2-encode", "objc2-exception-helper", "objc2-app-kit", "objc2-core-foundation", "objc2-core-graphics", "objc2-foundation", "objc2-io-surface", "objc2-quartz-core", "objc2-uniform-type-identifiers", "objc2-web-kit"]) LEFT_OUT[n] = "licences/objc2.txt";

const parts = [];
const missing = [];
const add = (name, licence, texts, from) => {
  if (!texts.length) missing.push(`${name} (${licence}) ${from}`);
  parts.push({ name, licence, texts, from });
};

/** Licence files of a folder. For dual licences prefer MIT. */
function filesIn(dir, licence) {
  const all = readdirSync(dir, { withFileTypes: true }).filter((f) => f.isFile() && LICENCE.test(f.name) && !/\.(rs|py|js)$/.test(f.name)).map((f) => f.name).toSorted();
  const mit = /\bOR\b|\//.test(licence) && !/\bAND\b/.test(licence) ? all.filter((f) => /mit/i.test(f)) : [];
  return (mit.length ? mit : all).map((f) => path.join(dir, f));
}

/** Copyright headers of C files, deduplicated. */
function inCode(dir) {
  const found = new Set();
  for (const f of readdirSync(dir, { recursive: true, withFileTypes: true })) {
    if (!f.isFile() || !/\.[ch]$/.test(f.name)) continue;
    for (const [comment] of readFileSync(path.join(f.parentPath, f.name), "latin1").matchAll(/\/\*(?:(?!\*\/)[^])*?Permission is hereby granted(?:(?!\*\/)[^])*\*\//g)) {
      found.add(comment.slice(2, -2).replaceAll("\r", "").split("\n").map((l) => l.replace(/^\s*\*{1,2} ?/, "").trimEnd()).join("\n").trim());
    }
  }
  return [...found].toSorted();
}

// ---- Rust

const packages = new Map();
const seen = new Set();
for (const platform of ["x86_64-pc-windows-msvc", "x86_64-unknown-linux-gnu", "aarch64-apple-darwin"]) {
  const r = spawnSync("cargo", ["metadata", "--format-version", "1", "--locked", "--filter-platform", platform], { cwd: root, encoding: "utf8", maxBuffer: 1 << 28 });
  if (r.status !== 0) throw new Error(r.stderr || "cargo metadata failed");
  const meta = JSON.parse(r.stdout);
  for (const p of meta.packages) packages.set(p.id, p);
  const nodes = new Map(meta.resolve.nodes.map((n) => [n.id, n]));
  const visited = new Set();
  const visit = (id) => {
    const p = packages.get(id);
    // Skip build-only dependencies.
    if (visited.has(id) || p.targets.every((t) => t.kind.includes("proc-macro") || t.kind.includes("custom-build"))) return;
    visited.add(id);
    seen.add(id);
    for (const d of nodes.get(id).deps) if (d.dep_kinds.some((k) => k.kind === null)) visit(d.pkg);
  };
  visit(meta.packages.find((p) => p.name === "osint-desktop" && !p.source).id);
}
// A build dependency for Cargo, but its C code is linked into the app.
for (const p of packages.values()) if (p.name === "sqlite3mc-src") seen.add(p.id);
for (const id of seen) {
  const p = packages.get(id);
  if (!p.source) continue;
  const dir = path.dirname(p.manifest_path);
  const files = filesIn(dir, p.license);
  if (p.name === "sqlite3mc-src") files.push(...filesIn(path.join(dir, "sqlite3mc"), "MIT"));
  let texts = files.map(text);
  if (p.name === "sqlite3mc-src") texts.push(...inCode(path.join(dir, "sqlite3mc")), "SQLite itself is in the public domain.");
  if (!texts.length && LEFT_OUT[p.name]) texts = [text(own(LEFT_OUT[p.name]))];
  if (p.name === "webview2-com-sys") texts.push(text(own("licences/webview2-loader.txt")));
  // The MPL requires a link to the source.
  if (/MPL/.test(p.license) && !texts.length) texts = ["Mozilla Public License 2.0, see https://www.mozilla.org/MPL/2.0/"];
  add(`${p.name} ${p.version}`, p.license, texts, `https://crates.io/crates/${p.name}/${p.version.replace(/\+.*/, "")}`);
}

// ---- JavaScript

const js = new Set();
const visitJs = (from, name) => {
  let dir = from;
  while (!existsSync(path.join(dir, "node_modules", name, "package.json"))) {
    if (dir === path.dirname(dir)) throw new Error(`${name} is not installed`);
    dir = path.dirname(dir);
  }
  const at = realpathSync(path.join(dir, "node_modules", name));
  if (js.has(at)) return;
  js.add(at);
  const p = JSON.parse(readFileSync(path.join(at, "package.json"), "utf8"));
  if (!at.startsWith(path.join(root, "packages"))) add(`${p.name} ${p.version}`, p.license, LEFT_OUT[p.name] ? [text(own(LEFT_OUT[p.name]))] : filesIn(at, p.license).map(text), `https://www.npmjs.com/package/${p.name}/v/${p.version}`);
  for (const d of Object.keys(p.dependencies ?? {})) visitJs(at, d);
};
for (const d of Object.keys(JSON.parse(readFileSync(path.join(root, "packages/ui/package.json"), "utf8")).dependencies)) visitJs(path.join(root, "packages/ui"), d);

// ---- Data and toolchain

add("OSINT Framework", "MIT", [text(own("osint-framework/LICENSE.txt"))], "https://github.com/lockfale/OSINT-Framework");
add("Sherlock (list of sites)", "MIT", [text(own("sherlock/LICENSE.txt"))], "https://github.com/sherlock-project/sherlock");
add("libphonenumber (numbering plans)", "Apache-2.0", [text(own("licences/libphonenumber.txt"))], "https://github.com/google/libphonenumber");
add("Natural Earth", "Public domain", ["Made with Natural Earth. Free vector and raster map data @ naturalearthdata.com. All versions are in the public domain."], "https://www.naturalearthdata.com/about/terms-of-use/");
const rust = spawnSync("rustc", ["--print", "sysroot"], { cwd: root, encoding: "utf8" }).stdout.trim();
add("Rust standard library", "MIT OR Apache-2.0", [`Copyright (c) The Rust Project Contributors\n\n${text(path.join(rust, "share/doc/rust/licenses/MIT.txt"))}`], "https://github.com/rust-lang/rust");

// ---- Output, each licence text once

if (missing.length) throw new Error(`no licence text for\n${missing.join("\n")}`);
const byText = Map.groupBy(parts.flatMap((p) => [...new Set(p.texts)].map((t) => ({ t, p }))), (x) => x.t);
const order = (a, b) => (a < b ? -1 : a > b ? 1 : 0);
const line = "=".repeat(72);
const list = parts.map((p) => `${p.name} (${p.licence})\n  ${p.from}`).toSorted(order);
const texts = [...byText].map(([t, users]) => ({ t, names: users.map((u) => u.p.name).toSorted(order) })).toSorted((a, b) => order(a.names[0], b.names[0]) || order(a.t, b.t));
const out = `OSINT Graph is built with the work of others. Thank you.\n\n${list.join("\n")}\n\n${texts.map((x) => `${line}\n${x.names.join(", ")}\n${line}\n\n${x.t}\n`).join("\n")}`;

if (process.argv.includes("--check")) {
  if (!existsSync(target) || readFileSync(target, "utf8").replaceAll("\r", "") !== out) {
    console.error("packages/ui/src/notices.txt is out of date: run node tools/notices.mjs");
    process.exit(1);
  }
  console.log(`licences of ${parts.length} parts are listed`);
} else {
  writeFileSync(target, out);
  console.log(`${parts.length} parts, ${texts.length} texts, ${Math.round(out.length / 1024)} KB`);
}
