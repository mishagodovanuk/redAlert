// Checks the username sources against the real sites. Run manually and rarely.
//
// About three requests per site: a known project account (tools/sherlock/known.json) and a random name. No
// retries.
//
// Usage: node tools/check-sites.mjs [--count] [sites, e.g. "GitHub,Trello"]
import { spawn } from "node:child_process";
import { mkdirSync, mkdtempSync, readFileSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import path from "node:path";

const root = path.join(import.meta.dirname, "..");
const read = (f) => JSON.parse(readFileSync(path.join(root, "tools/sherlock", f), "utf8"));
const { about: _, ...known } = read("known.json");
const ids = read("lock.json").entries;
const args = process.argv.slice(2);
const only = args.find((a) => !a.startsWith("--"))?.split(",");
const sites = Object.keys(known).filter((k) => !only || only.includes(k));
const nobody = () => `zq${Array.from({ length: 10 }, () => "bcdfghjkmnpqrstvwxz"[Math.floor(Math.random() * 19)]).join("")}`;
console.log(`${sites.length} sites, about ${sites.length * 3} requests`);
if (args.includes("--count")) process.exit();

/** Runs operations in the CLI with a temporary library. */
function engine(operations) {
  const folder = mkdtempSync(path.join(tmpdir(), "osint-sites-"));
  return new Promise((done, failed) => {
    const p = spawn(path.join(root, "target/debug/osint-cli"), ["--cases", folder], { env: { ...process.env, OSINT_KEYS: "session" }, stdio: ["pipe", "pipe", "inherit"] });
    let out = "";
    p.stdout.on("data", (d) => { out += d; });
    p.on("error", failed);
    p.on("close", () => {
      rmSync(folder, { recursive: true, force: true });
      done(out.trim().split("\n").map((l) => JSON.parse(l)));
    });
    p.stdin.end(`${operations.map((o) => JSON.stringify(o)).join("\n")}\n`);
  });
}

const records = (await engine(sites.map((k) => ({ op: "source.get", args: { source: ids[k].id } })))).map((a) => a.data.record);
const test = (i, value) => ({ op: "source.test", args: { record: { ...records[i], limits: { ...records[i].limits, retries: 0 } }, type: "username", value } });
const parts = [0, 1, 2, 3].map((n) => sites.map((_, i) => i).filter((i) => i % 4 === n));
const answers = [];
await Promise.all(parts.filter((p) => p.length).map(async (part) => {
  const got = await engine(part.flatMap((i) => [test(i, known[sites[i]]), test(i, nobody())]));
  part.forEach((i, n) => { answers[i] = got.slice(2 * n, 2 * n + 2).map((a) => a.data ?? { outcome: "error", problem: JSON.stringify(a), replies: [] }); });
}));
const short = (r) => [r.outcome, r.problem, r.detail, r.replies.map((x) => x.status).join("+")].filter(Boolean).join(" ");
let good = 0;
sites.forEach((k, i) => {
  const [there, none] = answers[i];
  const ok = there.outcome === "found" && none.outcome === "nothing_found";
  if (ok) good++;
  console.log(`${ok ? "ok  " : none.outcome === "found" ? "WRONG HIT" : "look"} ${k}: ${known[k]}: ${short(there)}; nobody: ${short(none)}`);
});
mkdirSync(path.join(root, "target"), { recursive: true });
writeFileSync(path.join(root, "target/sites.json"), JSON.stringify(Object.fromEntries(sites.map((k, i) => [k, answers[i]])), null, 1));
console.log(`${good} of ${sites.length} answer rightly to both; every answer is in target/sites.json`);
