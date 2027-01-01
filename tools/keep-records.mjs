// Shared by the importers: writes source files without overwriting manual edits.
import { createHash } from "node:crypto";
import { existsSync, mkdirSync, readFileSync, rmSync, writeFileSync } from "node:fs";
import path from "node:path";

const hash = (s) => createHash("sha256").update(s).digest("hex").slice(0, 16);
export const slug = (s) => s.normalize("NFKD").toLowerCase().replace(/[^a-z0-9]+/g, "-").replace(/^-+|-+$/g, "").slice(0, 48).replace(/-+$/, "");
export const readLock = (file) => (existsSync(file) ? JSON.parse(readFileSync(file, "utf8")) : {});

/**
 * Compares `made` ({ id, name, body } by key) with the existing files, and saves it if `write` is set. The
 * lock file contains the hashes of generated files.
 */
export function keep({ made, out, lockFile, raw, commit, write, all }) {
  const lock = readLock(lockFile);
  const next = {};
  const says = { new: [], changed: [], "edited by hand, left alone": [], gone: [] };
  if (write) mkdirSync(out, { recursive: true });
  for (const [key, r] of made) {
    const target = path.join(out, `${r.id}.yaml`);
    const old = lock.entries?.[key];
    const now = existsSync(target) ? readFileSync(target, "utf8").replaceAll("\r\n", "\n") : null;
    next[key] = { id: r.id, hash: hash(r.body) };
    if (now === r.body) continue;
    if (old && old.hash === hash(r.body)) {
      // Unchanged upstream, so the file was edited or removed on purpose.
      says["edited by hand, left alone"].push(r.name);
      continue;
    }
    if (old && now !== null && hash(now) !== old.hash) {
      says["edited by hand, left alone"].push(`${r.name} (and it changed in the list)`);
      next[key] = old;
      continue;
    }
    says[old ? "changed" : "new"].push(r.name);
    if (write) writeFileSync(target, r.body);
  }
  for (const [key, old] of Object.entries(lock.entries ?? {})) {
    if (made.has(key)) continue;
    const target = path.join(out, `${old.id}.yaml`);
    if (!existsSync(target)) continue;
    says.gone.push(old.id);
    if (hash(readFileSync(target, "utf8").replaceAll("\r\n", "\n")) !== old.hash) next[key] = old;
    else if (write) rmSync(target);
  }
  if (write) writeFileSync(lockFile, `${JSON.stringify({ commit, sha256: createHash("sha256").update(raw).digest("hex"), entries: Object.fromEntries(Object.entries(next).toSorted(([a], [b]) => (a < b ? -1 : 1))) }, null, 1)}\n`);
  for (const [what, names] of Object.entries(says)) if (names.length) console.log(`${what}: ${names.length}${names.length > 40 && !all ? "" : `\n    ${names.join(", ")}`}`);
}
