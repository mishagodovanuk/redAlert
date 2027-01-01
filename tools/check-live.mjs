// Runs the default sources against the real services in the desktop app (Windows only). Run manually and
// rarely. Uses only names meant for testing or documentation.
//
// Usage: node tools/check-live.mjs [output folder] [sources, e.g. "DNS,RDAP"]
import { readFileSync, writeFileSync } from "node:fs";
import path from "node:path";
import { openDesktop, sleep } from "./desktop-window.mjs";

const root = path.join(import.meta.dirname, "..");
const texts = JSON.parse(readFileSync(path.join(root, "packages/ui/src/i18n/en.json"), "utf8"));
const folder = process.argv[2];
const only = process.argv[3]?.split(",");
const q = JSON.stringify;
/** Value, sources and accepted outcomes. Everything else has to be reviewed by hand. */
const CASES = [
  ["domain", "example.com", { DNS: "found", RDAP: "found", "crt.sh": "found", "Wayback Machine": "any", "urlscan.io": "found" }],
  ["domain", "badssl.com", { DNS: "found", RDAP: "found", "crt.sh": "partly_done" }], // exceeds the result limit
  ["domain", "testphp.vulnweb.com", { DNS: "found", RDAP: "nothing_found", "crt.sh": "any" }],
  ["domain", "scanme.nmap.org", { DNS: "found", RDAP: "nothing_found", "crt.sh": "any" }],
  ["domain", "nothing.invalid", { DNS: "nothing_found", RDAP: "could_not_check" }],
  ["asn", "AS12654", { RDAP: "found", RIPEstat: "found" }], // RIPE RIS routing beacons
  ["ip", "84.205.64.1", { RIPEstat: "found" }], // one of the beacon prefixes
  ["ip", "45.33.32.156", { "Shodan InternetDB": "found", "urlscan.io": "any" }], // scanme.nmap.org
  ["ip", "192.0.2.1", { DNS: "nothing_found", RDAP: "any", RIPEstat: "nothing_found", "Shodan InternetDB": "nothing_found" }] // documentation range
];
const cases = CASES.map(([type, value, all]) => [type, value, Object.fromEntries(Object.entries(all).filter(([name]) => !only || only.includes(name)))]).filter(([, , all]) => Object.keys(all).length);
let failed = 0;
const check = (name, ok, more = "") => {
  if (!ok) failed++;
  console.log(`${ok ? "ok  " : "FAIL"} ${name} ${more}`);
};
const window = await openDesktop();
const { run, send, picture, logs } = window;
try {
  const shot = async (name) => folder && writeFileSync(path.join(folder, `${name}.png`), await picture());
  const until = async (js, ms = 8000) => {
    for (const end = Date.now() + ms; ; await sleep(80)) {
      const r = await run(js);
      if (r || Date.now() > end) return r;
    }
  };
  const api = async (op, args = {}) => {
    const a = await run(`window.__TAURI_INTERNALS__.invoke("call", { request: ${q({ op, args })} }).then(ok => ({ ok }), error => ({ error }))`);
    if (a.error) throw new Error(`${op}: ${q(a.error)}`);
    return a.ok.data;
  };
  const click = async (sel) => {
    if (!await until(`(() => { const e = document.querySelector(${q(sel)}); e?.click(); return !!e })()`)) throw new Error(`nothing to click at ${sel}`);
    await sleep(150);
  };
  const fill = async (sel, value) => {
    await until(`!!document.querySelector(${q(sel)})`);
    await run(`(() => { const e = document.querySelector(${q(sel)}); Object.getOwnPropertyDescriptor(Object.getPrototypeOf(e), "value").set.call(e, ${q(value)}); e.dispatchEvent(new Event(e.tagName === "SELECT" ? "change" : "input", { bubbles: true })) })()`);
    await sleep(80);
  };
  const press = async (key) => {
    if (!await until(`(() => { const e = [...document.querySelectorAll("button")].filter(e => e.getClientRects().length).findLast(e => e.innerText.trim().startsWith(${q(texts[key])})); e?.click(); return !!e })()`)) throw new Error(`no button "${texts[key]}"`);
  };
  const mouse = (type, [x, y], button) => send("Input.dispatchMouseEvent", { type, x, y, button, clickCount: 1 });
  const everything = async (op) => {
    const all = [];
    for (let after = null; ;) {
      const some = await api(op, { after });
      if (some.length === 0) return all;
      all.push(...some);
      after = some.at(-1).id;
    }
  };

  await until('document.querySelector("header#top")?.dataset.state === "ready"');
  await run('document.querySelectorAll(".nav")[4].click()');
  await fill("#language", "en");
  await run('document.querySelectorAll(".nav")[0].click()');
  const report = [];
  for (const [type, value, expected] of cases) {
    // Ambiguous values are added with an explicit type.
    await fill("input[name=case-name]", value.replaceAll(".", " "));
    await fill("input[name=starting-point]", value);
    await click("#start button[type=submit]");
    await until('!!document.querySelector(".graph canvas")');
    await sleep(900);
    const [start] = await api("entity.list", { after: null });
    check(`${value} is recognised`, start.type === type, start.type);
    for (const [source, right] of Object.entries(expected)) {
      // Start the first lookup from the context menu.
      const at = await run('(() => { const r = document.querySelector(".graph").getBoundingClientRect(); return [r.x + r.width / 2, r.y + r.height / 2] })()');
      const jobs = (await api("job.list", {})).jobs.length;
      if (source === Object.keys(expected)[0]) {
        await mouse("mouseMoved", at, "none");
        for (const t of ["mousePressed", "mouseReleased"]) await mouse(t, at, "right");
      } else {
        await click("#info .acts .main");
      }
      const chosen = await until(`(() => { const e = [...document.querySelectorAll("#menu .mi")].find(e => e.innerText.trim() === ${q(source)}); e?.click(); return !!e })()`);
      if (!chosen) { check(`${source} is in the menu of ${value}`, false); continue; }
      const begin = Date.now();
      let job;
      do { await sleep(300); job = (await api("job.list", {})).jobs[jobs]; } while (job?.state !== "done" && Date.now() - begin < 320_000);
      const more = [`${Date.now() - begin} ms, ${job?.results} results`, job?.instead_of && `${job.source_name} instead of ${job.instead_of}`, job?.problem, job?.detail].filter(Boolean).join(", ");
      check(`${source}: ${value}`, right === "any" ? job?.state === "done" : job?.outcome === right, `${job?.outcome} (${more})`);
    }
    await sleep(1500);
    const [entities, links] = [await everything("entity.list"), await everything("link.list")];
    const name = new Map(entities.map((e) => [e.id, `${e.type} ${e.display}`]));
    const details = await api("entity.get", { entity: start.id });
    report.push({ value, entities: entities.length, links: links.map((l) => `${name.get(l.from)} --${l.relation}--> ${name.get(l.to)}`), properties: details.claims.filter((c) => c.property).map((c) => `${c.source}: ${c.property} = ${c.value}`) });
    const shown = await run('document.querySelector("#act .num").innerText');
    check(`the graph of ${value} shows everything`, shown.replace(/\D*(\d+).*/s, "$1") === String(entities.length), shown.replaceAll("\n", " "));
    await shot(value);
    await press("case.close");
    await until('!!document.querySelector("#start")');
  }
  if (folder) writeFileSync(path.join(folder, "found.json"), JSON.stringify(report, null, 1));
  check("no errors in the window", logs.length === 0, logs.join("\n"));
} catch (e) {
  check("the check itself finished", false, String(e.stack ?? e));
} finally {
  await window.close();
}
process.exit(failed ? 1 : 0);
