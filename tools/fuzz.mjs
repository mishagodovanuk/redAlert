// Runs all fuzz targets in parallel.
//
// Usage: pnpm fuzz [seconds]
//
// Requires `rustup toolchain install nightly` and `cargo install cargo-fuzz`.
import { execFileSync, spawn } from "node:child_process";
import { rmSync, mkdirSync, readdirSync, readFileSync, writeFileSync } from "node:fs";
import path from "node:path";

const root = path.join(import.meta.dirname, "..");
/** Target and maximum input length. */
const TARGETS = { values: 300, reply: 20_000, formats: 4000, command: 2000, record: 8000, pieces: 300, steps: 2000, case: 6000, table: 3000, list: 8000, files: 6000, graph: 12_000, script: 3000, browser: 3000 };
const seconds = Number(process.argv[2] ?? 60);
const fuzz = ["+nightly", "fuzz"];
const SAFE = ["--sanitizer", "none"]; // workspace forbids unsafe code

/** Seed corpus from the fixtures. */
function seeds() {
  const read = (...p) => readFileSync(path.join(root, ...p));
  const list = (dir) => readdirSync(path.join(root, dir), { recursive: true }).filter((f) => /\.\w+$/.test(f)).sort();
  const sources = list("sources").filter((f) => f.endsWith(".yaml"));
  const asking = sources.filter((f) => !/[\\/]/.test(f)); // keep in sync with RECORDS in fuzz/src/lib.rs
  const first = (n, body) => Buffer.concat([Buffer.from([n]), Buffer.from(body)]);
  const texts = ["www.example.com", "*.приклад.укр", "xn--e1afmkfd.xn--j1amh", "192.0.2.1", "::ffff:192.0.2.1", "2001:db8::/32", "192.0.2.0/24", "AS64500", "https://user@www.example.com:444/a/../b?c=d#e", "Ім’я.o'x@Example.com", "@some_name", "+380 (44) 123-45-67", "CVE-2026-12345", "d41d8cd98f00b204e9800998ecf8427e", "АБВ Ltd\nlei:x\n5299 00", "\u200Ba\u0301 b"];
  const replies = list("fixtures").filter((f) => f.endsWith(".json")).map((f) => read("fixtures", f));
  const row = [1, null, "a", "b", "user", null, 3, null, null, 0, null];
  const claim = { maker: "user", confidence: "likely", fetched_at: 5 };
  const exported = {
    details: { purpose: "Why", out_of_scope: "", review: 86400000 },
    entities: [
      { id: 1, type: "domain", value: "a.example", display: "a.example", claims: [claim, { ...claim, maker: "source", run: 1, reply: 1, property: "score", value: "1", verdict: true, from: 1, to: 2 }], tags: ["t"], notes: [{ text: "=n", at: 1 }] },
      { id: 2, type: "person", value: "?s:ivan", display: "Ivan", claims: [{ maker: "user", fetched_at: 1 }] },
      { id: 3, type: "person", value: "x:7", display: "Ivan", deleted: true, claims: [claim] }
    ],
    links: [{ id: 1, from: 1, to: 2, relation: "knows", claims: [claim] }],
    runs: [{ id: 1, source: "a", source_name: "A", revision: 1, origin: "o", input: 1, started: 1, finished: 2, outcome: "partly_done", problem: "cancelled" }, { id: 2, source: "a", source_name: "A", revision: 1, started: 1 }, { id: 3, source: "b", source_name: "B", revision: 1, input: 1, page: "https://a.example/", started: 1, finished: 1, outcome: "nothing_found" }],
    merges: [{ kept: 2, merged: 3, reason: "r", at: 1 }],
    graphs: [{ name: "", positions: [{ entity: 1, x: 0.5, y: -1, pinned: false }] }, { name: "B", positions: [] }],
    captures: [{ entity: 1, page: "https://a.example/", title: "T", at: 5, way: "browser", picture: 2, text: 1, hash: "a".repeat(64) }],
    replies: [{ id: 1, text: "{}" }, { id: 2, base64: "iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAYAAAAfFcSJAAAADUlEQVR42mNk+M9QDwADhgGAWjR9awAAAABJRU5ErkJggg==" }]
  };
  const step = (table, id, r) => ["insert", "delete"].map((what) => ({ do: what, table, id, row: r }));
  return {
    values: texts.flatMap((t) => Array.from({ length: 17 }, (_, n) => first(n, t))),
    reply: replies.flatMap((r) => Array.from({ length: asking.length * 3 }, (_, n) => first(n, r))),
    formats: [
      "a;b\r\n1;\"x;\"\"y\"\r\n", "a,b\n1,2\n", '{"a":1}\n\n[2]\n', "\uFEFFone\ntwo",
      '<?xml version="1.0"?><!DOCTYPE a [<!ENTITY e "x">]><r xmlns:d="u"><d:i id="1">a &amp; &#65; &e;<![CDATA[<b>]]></d:i><i/></r>',
      '<!doctype html><meta charset="windows-1251"><table><tr><td>1<td>2</table><p class=a>b<script>1<2</script><svg><a xlink:href="x"/></svg><template><b>c'
    ],
    command: [
      "curl https://api.example.com/v1/example.com?key=1", "curl -X POST 'https://a.example/x' -H 'Accept: a/b' --data-raw '{\"q\":\"example.com\"}'",
      "curl -G https://a.example -d q=example.com --data-urlencode 'b=c d' -sSLu me:secret", 'curl.exe ^"https://a.example/^" ^\r\n  -H ^"A: b^" -k', "curl $'https://a.example/\\u0041\\x41' --json '[1]' \\\n --max-time=5"
    ],
    record: ["sources", "recipes", "rules"].flatMap((dir) => list(dir).filter((f) => f.endsWith(".yaml")).map((f) => read(dir, f))),
    pieces: ["2026-12-29T10:00:00.5+02:00", "1995-08-14", "808372800", "$..a[?@.b=='x']", "$[0][*]", "^(?:AS)?(.+)$", "https://{{input.value}}.a.example:8080/x?y={{param.z}}", "{{server}}domain/{{input.value}}", "Tue, 29 Dec 2026 10:00:00 GMT", "120"],
    steps: [
      [...step("claims", 1, row), ...step("notes", 1, [1, "text", 0]), ...step("tags", 1, [1, "tag"])],
      [...step("graphs", 2, ["two"]), ...step("graph_items", 1, [1, 1, 0.5, -1.5, 0]), ...step("merges", 1, [1, 2, "same", 0])],
      [{ do: "mark", mark: "entity_deleted", id: 1, on: true }, { do: "mark", mark: "run_withdrawn", id: 1, on: false }, { do: "rename", graph: 1, from: "a", to: "b" }]
    ].flatMap((all) => [all, ...all.map((s) => [s])]).map((s) => JSON.stringify(s)),
    case: [exported, { ...exported, runs: [], replies: [], links: [], merges: [] }, { entities: [], links: [] }].map((c) => JSON.stringify(c)),
    script: [
      [{ type: "ready", protocol: 1 }, { type: "entity", id: 1, kind: "ip", value: "192.0.2.1", relation: "resolves_to", valid_from: "2026-01-02", properties: { port: [22, 443], open: true } }, { type: "property", of: "input", name: "note", value: 5 }, { type: "done" }],
      [{ type: "entity", id: "c", kind: "company", value: "Example Ltd", register: "gb", number: 123, relation: "registered_by", reverse: true, share: "25-50", confidence: "possible" }, { type: "entity", id: "p", kind: "person", value: "Іван Прикладенко" }, { type: "link", from: "p", to: "c", relation: "owns", share: "75%", valid_to: "2025" }],
      [{ type: "log", text: "hi" }, { type: "entity", kind: "phone", value: "+380441234567" }, { type: "error", code: "rate_limited", text: "later", retry_after: 60 }]
    ].map((all) => all.map((m) => `${JSON.stringify(m)}\n`).join("")),
    browser: [
      { op: "hello" }, { op: "other" },
      { op: "page", page: "https://a.example/b?c=d#e", title: "A <b> title", picture: exported.replies[1].base64, text: "One\nІм’я\u202E two", selected: false },
      { op: "page", page: "http://xn--e1afmkfd.xn--j1amh/", title: "", picture: null, text: "a@example.com", selected: true },
      { op: "page", page: "file:///c:/x", title: "", picture: null, text: "x", selected: false }
    ].map((said) => JSON.stringify({ protocol: 1, said })),
    files: list("fixtures/files").map((f) => read("fixtures/files", f)),
    graph: list("fixtures/graphs").map((f) => read("fixtures/graphs", f)),
    list: ["Олексій Прикладенко", "Primertorg LLC", "CVE-2026-99001"].flatMap((name) => ["us.xml", "un.xml", "eu.xml", "exploited.json"].flatMap((f) => [0, 1, 2, 3].map((n) => first(n, Buffer.concat([Buffer.from(`${name}\n`), read("fixtures/lists", f)]))))),
    table: ["type,value,relation,to\ndomain,a.example,owns,192.0.2.1\n", "\uFEFFSite;Owner\na.example;'=1\n\"b\n.example\";x\n", "a.example\n192.0.2.1\nJohn Smith\n", "value\tofficial\ttype\tconfidence\ttags\tnote\nACME\tlei:52\tmaltego.Organization\tlikely\ta,b;c\t@x\n"]
  };
}

for (const [target, all] of Object.entries(seeds())) {
  const dir = path.join(root, "fuzz", "corpus", target);
  mkdirSync(dir, { recursive: true });
  for (const old of readdirSync(dir)) if (/^seed-\d+$/.test(old)) rmSync(path.join(dir, old));
  for (const [i, seed] of all.entries()) writeFileSync(path.join(dir, `seed-${i}`), seed);
}
execFileSync("cargo", [...fuzz, "build", ...SAFE], { cwd: root, stdio: "inherit" });

const runs = Object.entries(TARGETS).map(([target, longest]) => new Promise((done) => {
  const limits = [`-max_total_time=${seconds}`, "-timeout=10", "-rss_limit_mb=2048", `-max_len=${longest}`, "-print_final_stats=1"];
  const p = spawn("cargo", [...fuzz, "run", ...SAFE, target, "--", ...limits], { cwd: root });
  let text = "";
  for (const s of [p.stdout, p.stderr]) s.on("data", (d) => (text = (text + d).slice(-20_000)));
  p.on("close", (code) => {
    const count = /number_of_executed_units: (\d+)/.exec(text)?.[1] ?? "?";
    const cover = [...text.matchAll(/cov: (\d+)/g)].at(-1)?.[1] ?? "?";
    console.log(`${code === 0 ? "ok  " : "FAIL"} ${target}: ${count} inputs, ${cover} places reached`);
    if (code !== 0) console.log(text.slice(-3000));
    done(code === 0);
  });
}));
if ((await Promise.all(runs)).includes(false)) process.exit(1);
