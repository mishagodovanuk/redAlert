// End-to-end test of the desktop app (Windows only). Uses a local test server, no internet access.
//
// Usage: node tools/check-desktop.mjs [screenshot folder] [--load]
//
// --load also measures a case with 10,000 entities and 20,000 links.
import { spawnSync } from "node:child_process";
import { mkdirSync, mkdtempSync, readdirSync, readFileSync, realpathSync, rmSync, writeFileSync } from "node:fs";
import { createServer } from "node:http";
import os from "node:os";
import path from "node:path";
import { DatabaseSync } from "node:sqlite";
import { deflateSync, inflateSync } from "node:zlib";
import { openDesktop, sleep } from "./desktop-window.mjs";
import { off, pack, recipes as allRecipes, rules as allRules, sources, testKey } from "./pack.mjs";

const root = path.join(import.meta.dirname, "..");
const read = (file) => JSON.parse(readFileSync(path.join(root, file), "utf8"));
const load = process.argv.includes("--load");
const shots = process.argv.slice(2).find((a) => !a.startsWith("--"));
const texts = { en: read("packages/ui/src/i18n/en.json"), uk: read("packages/ui/src/i18n/uk.json") };
const cases = read("crates/api/contract-cases.json");
const q = JSON.stringify;
let failed = 0;
const check = (name, ok, more = "") => {
  if (!ok) failed++;
  const line = `${name}${ok ? "" : ` ${typeof more === "string" ? more : q(more)}`}`;
  console.log(`${ok ? "ok  " : "FAIL"} ${line}`);
  if (!ok && process.env.GITHUB_ACTIONS) console.log(`::error::${line.replaceAll("%", "%25").replaceAll("\r", "").replaceAll("\n", "%0A")}`);
};
const covers = (a, e) => {
  if (Array.isArray(e)) return Array.isArray(a) && a.length === e.length && e.every((v, i) => covers(a[i], v));
  if (e && typeof e === "object") return !!a && typeof a === "object" && Object.entries(e).every(([k, v]) => covers(a[k], v));
  return a === e;
};

/** Test server. */
const asked = [];
/** 256x256 checkerboard tile. */
const tile = Buffer.from("iVBORw0KGgoAAAANSUhEUgAAAQAAAAEACAIAAADTED8xAAAECElEQVR42u3TQQ2AMBREwUqqJCShAzsI4MyJBAWo6HLYSSpg0v1v7Nv0vNo3fIEngHmc16L3PvfSt07O3+AXAL8ABMAvAAPwC8AA/AIwAL8ADMAvAAPwC8AA/AIwAL8ADMAvAAPwC8AA/AIwAL8ADMAvAAPwC8AA/AIwAL8ADMAvAAPwC8AA/AIwAL8ADMAvAAPwC8AA/AIwAL8ADMAvAAfELwAHxC8AB8T/VwA+iL/TLwB+AQiAXwAG4BeAAfgFYAB+ARiAXwAG4BeAAfgFYAB+ARiAXwAG4BeAAfgFYAB+ARiAXwAG4BeAAfgFYAB+ARiAXwAG4BeAAfgFYAB+ARiAXwAG4BeAAfgFYAB+ARiAXwAOiF8ADohfAA6IXwAOiF8ADog/G4AP4u/0C4BfAALgF4AB+AVgAH4BGIBfAAbgF4AB+AVgAH4BGIBfAAbgF4AB+AVgAH4BGIBfAAbgF4AB+AVgAH4BGIBfAAbgF4AB+AVgAH4BGIBfAAbgF4AB+AVgAH4BGIBfAAbgF4AD4heAA+IXgAPiF4AD4heAA+LPBuCD+Dv9AuAXgAD4BWAAfgEYgF8ABuAXgAH4BWAAfgEYgF8ABuAXgAH4BWAAfgEYgF8ABuAXgAH4BWAAfgEYgF8ABuAXgAH4BWAAfgEYgF8ABuAXgAH4BWAAfgEYgF8ABuAXgAH4BeCA+AXggPgF4ID4BeCA+AXggPizAfgg/k6/APgFIAB+ARiAXwAG4BeAAfgFYAB+ARiAXwAG4BeAAfgFYAB+ARiAXwAG4BeAAfgFYAB+ARiAXwAG4BeAAfgFYAB+ARiAXwAG4BeAAfgFYAB+ARiAXwAG4BeAAfgFYAB+ATggfgE4IH4BOCB+ATggfgE4IP5sAD6Iv9MvAH4BCIBfAAbgF4AB+AVgAH4BGIBfAAbgF4AB+AVgAH4BGIBfAAbgF4AB+AVgAH4BGIBfAAbgF4AB+AVgAH4BGIBfAAbgF4AB+AVgAH4BGIBfAAbgF4AB+AVgAH4BGIBfAA6IXwAOiF8ADohfAA6IXwAOiD8bgA/i7/QLgF8AAuAXgAH4BWAAfgEYgF8ABuAXgAH4BWAAfgEYgF8ABuAXgAH4BWAAfgEYgF8ABuAXgAH4BWAAfgEYgF8ABuAXgAH4BWAAfgEYgF8ABuAXgAH4BWAAfgEYgF8ABuAXgAPiF4AD4heAA+IXgAPiF4AD4s8G4IP4O/0C4BeAAPgFYAB+ARiAXwAG4BeAAfgFYAB+ARiAXwAG4BeAAfgFYAB+ARiAXwAG4BeAAfgFYAB+ARiAXwAG4BeAAfgFYAB+ARiAXwAG4BeAAfgFYAB+ARiAXwAG4BeAAfgF4ID4BeCA+AXggPgF4ID4BeCA+EP+D/vZXzQesCAAAAAAAElFTkSuQmCC", "base64");
let tilesWork = true;
/** Questions about tiles that were answered with "not changed". */
let unchanged = 0;
let listWorks = true;
/** Current reply of the changing source, `null` for an outage. */
/** Runs in the page. WCAG 2.2: 2.5.8 (24 px targets) and 1.4.3 (contrast of text). */
function weak() {
  const scope = document.querySelector("dialog[open]") ?? document;
  const told = (e) => `${e.tagName.toLowerCase()}${e.id ? `#${e.id}` : ""}${typeof e.className === "string" && e.className ? `.${e.className.trim().split(/\s+/).join(".")}` : ""}`;
  const seen = (e) => e.checkVisibility({ opacityProperty: true, visibilityProperty: true }) && e.getBoundingClientRect().width > 0;
  const out = [];
  for (const e of scope.querySelectorAll("button, a[href], input, select, textarea, summary, [role=tab]")) {
    if (!seen(e) || e.closest("p") || e.matches("label input, .pin")) continue;
    const r = e.getBoundingClientRect();
    if (r.width < 23.5 || r.height < 23.5) out.push(`small: ${told(e)} ${Math.round(r.width)}x${Math.round(r.height)}`);
  }
  for (const e of document.querySelectorAll("#top button")) if (seen(e) && e.getBoundingClientRect().right > innerWidth + 1) out.push(`cut: ${told(e)}`);
  const rgb = (c) => { const [r, g, b, a = 1] = c.match(/[\d.]+/g).map(Number); return [r, g, b, a]; };
  const light = (c) => c.slice(0, 3).map((v) => { const x = v / 255; return x <= 0.04045 ? x / 12.92 : ((x + 0.055) / 1.055) ** 2.4; }).reduce((n, x, i) => n + x * [0.2126, 0.7152, 0.0722][i], 0);
  const behind = (e) => { for (let p = e; p; p = p.parentElement) { const c = rgb(getComputedStyle(p).backgroundColor); if (c[3] === 1) return c; if (c[3] > 0) return null; } return null; };
  const walk = document.createTreeWalker(scope === document ? document.body : scope, NodeFilter.SHOW_TEXT);
  while (walk.nextNode()) {
    const e = walk.currentNode.parentElement;
    if (!walk.currentNode.data.trim() || !seen(e) || e.closest(":disabled, [aria-busy=true], svg, option, .graph, .over") || e.closest("label:has(:disabled)")) continue;
    let faint = 1;
    for (let p = e; p; p = p.parentElement) faint *= Number(getComputedStyle(p).opacity);
    const s = getComputedStyle(e);
    const back = behind(e);
    const ink = rgb(s.color);
    if (!back || !ink || ink[3] === 0) continue;
    const mixed = ink.slice(0, 3).map((v, i) => v * faint * ink[3] + back[i] * (1 - faint * ink[3]));
    const [a, b] = [light(mixed), light(back)].sort((x, y) => y - x);
    const size = parseFloat(s.fontSize);
    const least = size >= 24 || (size >= 18.66 && Number(s.fontWeight) >= 700) ? 3 : 4.5;
    const ratio = (a + 0.05) / (b + 0.05);
    if (ratio < least) out.push(`weak: ${told(e)} ${ratio.toFixed(1)} ${document.documentElement.dataset.theme}`);
  }
  return [...new Set(out)];
}

let moves = { hosts: ["mail.moves.example", "old.moves.example"], registrar: "One Names Ltd", entry: "https://register.example/entry/7" };
const provider = createServer((req, res) => {
  asked.push(req.url);
  if (req.url.startsWith("/hang")) return;
  if (req.url === "/watch.csv") {
    res.statusCode = listWorks ? 200 : 503;
    return res.end(listWorks ? "number;name;also;born;country\n7;Oleksiy PRYKLADENKO;Maksym PRIKLADNY;1971-03-12;Ukraine\n8;Zrazok Handels GmbH;;;Germany\n" : "");
  }
  if (req.url.startsWith("/tile/")) {
    res.setHeader("etag", '"one"');
    const same = req.headers["if-none-match"] === '"one"';
    if (tilesWork && same) unchanged++;
    res.statusCode = !tilesWork ? 503 : same ? 304 : 200;
    return res.end(tilesWork && !same ? tile : "");
  }
  if (req.url.startsWith("/people/")) return res.end(req.url === "/people/olena_p" ? "<h1>Olena</h1> joined, in 2020" : "<h1>No such person, sorry</h1>");
  if (req.url.startsWith("/everybody/")) return res.end("<h1>Please sign in</h1>");
  res.setHeader("content-type", "application/json");
  if (req.url.startsWith("/moves")) {
    if (!moves) res.statusCode = 403;
    return res.end(moves ? q(moves) : "");
  }
  if (req.url.startsWith("/register")) {
    const all = Array.from({ length: 12 }, (_, i) => ({ number: `N${i}`, name: `Harbour ${i ? `Goods ${i}` : "Lane"} Ltd`, city: i % 2 ? "Rotterdam" : "Hamburg" }));
    const one = all.find((c) => req.url === `/register/${c.number}`);
    return res.end(q(one ? { ...one, parent: { number: "P1", name: "Harbour Holding PLC" } } : { hits: req.url.includes("nobody") ? [] : all }));
  }
  const n = req.url.startsWith("/many") ? 9999 : req.url.startsWith("/thousand") ? 1000 : 12;
  res.end(q({ hosts: Array.from({ length: n }, (_, i) => ({ name: `h${i}.example.com` })) }));
});
await new Promise((r) => provider.listen(0, "127.0.0.1", r));
const here = `http://127.0.0.1:${provider.address().port}`;

let window;
try {
  window = await openDesktop();
  const { run, picture, logs, send, answer, pickFolder, data } = window;
  /** Default window size, independent of the screen. */
  const usualSize = () => send("Emulation.setDeviceMetricsOverride", { width: 1280, height: 800, deviceScaleFactor: 0, mobile: false });
  await usualSize();
  /** Controls without a name, small targets and weak text, by screen. */
  const unusable = new Map();
  const CONTROLS = new Set(["button", "link", "textbox", "searchbox", "combobox", "checkbox", "radio", "tab", "menuitem", "slider", "listbox", "dialog"]);
  const audit = async (name) => {
    const { nodes } = await send("Accessibility.getFullAXTree");
    const found = nodes.filter((n) => !n.ignored && CONTROLS.has(n.role?.value) && !n.name?.value?.trim()).map((n) => `no name: ${n.role.value}`);
    found.push(...await run(`(${weak})()`));
    for (const f of found) if (!unusable.has(f)) unusable.set(f, name);
  };
  const shot = async (name) => {
    await audit(name);
    if (shots) writeFileSync(path.join(shots, `${name}.png`), await picture());
  };
  const until = async (js, ms = 8000) => {
    const end = Date.now() + ms;
    let last;
    do { last = await run(js); if (last) return last; await sleep(60); } while (Date.now() < end);
    return last;
  };
  /** Waits until an expression gives the same value twice, 300 ms apart. */
  const still = async (js) => {
    let last;
    for (let i = 0; i < 30; i++) {
      const now = q(await run(js));
      if (now === last) return;
      last = now;
      await sleep(300);
    }
  };
  const invoke = (request) => run(`window.__TAURI_INTERNALS__.invoke("call", { request: ${q(request)} }).then(ok => ({ ok }), error => ({ error }))`);
  const api = async (op, args) => {
    const a = await invoke(args ? { op, args } : { op });
    if (a.error) throw new Error(`${op}: ${q(a.error)}`);
    return a.ok.data;
  };
  const ready = () => until('document.querySelector("header#top")?.dataset.state === "ready"');

  // UI helpers. Labels are looked up in the language file, so a missing translation fails as well.
  let lang = "en";
  const label = (key) => {
    if (!(key in texts[lang])) throw new Error(`no text ${key}`);
    return texts[lang][key].split("{")[0].trim();
  };
  const seen = 'e => e.getClientRects().length > 0 && !e.disabled';
  const press = async (key) => {
    const ok = await until(`(() => { const e = [...document.querySelectorAll("button, [role=menuitem]")].filter(${seen}).findLast(e => e.innerText.trim().startsWith(${q(label(key))})); e?.click(); return !!e })()`, 4000);
    if (!ok) throw new Error(`no button "${label(key)}"`);
    await sleep(150);
  };
  /** Opens the context menu of a table row. */
  const menuOf = async (name) => {
    await click("#views button", 1);
    const found = `[...document.querySelectorAll(".rows-table .tr")].find(e => e.innerText.trim().startsWith(${q(name)}))`;
    if (!await until(`!!${found}`)) throw new Error(`${name} is not in the table`);
    await run(`(() => { const e = ${found}; const r = e.getBoundingClientRect(); e.dispatchEvent(new MouseEvent("contextmenu", { bubbles: true, cancelable: true, clientX: r.x + 40, clientY: r.y + 10 })) })()`);
    if (!await until('!!document.querySelector("#menu")')) throw new Error("no menu");
  };
  const click = async (sel, n = 0) => {
    if (!await until(`(() => { const e = [...document.querySelectorAll(${q(sel)})].filter(${seen})[${n}]; e?.click(); return !!e })()`, 4000)) throw new Error(`nothing to click at ${sel}`);
    await sleep(150);
  };
  const fill = async (sel, value) => {
    const ok = await until(`(() => { const e = document.querySelector(${q(sel)}); if (!e) return false; Object.getOwnPropertyDescriptor(Object.getPrototypeOf(e), "value").set.call(e, ${q(value)}); e.dispatchEvent(new Event(e.tagName === "SELECT" ? "change" : "input", { bubbles: true })); return true })()`, 4000);
    if (!ok) throw new Error(`no field ${sel}`);
    await sleep(60);
  };
  const says = (sel, text) => until(`document.querySelector(${q(sel)})?.innerText.includes(${q(text)})`, 6000);
  // Recipes and rules are between sources and keys.
  const page = (n) => click(".nav", n > 1 ? n + 2 : n);
  const recipes = () => click(".nav", 2);
  const rules = () => click(".nav", 3);
  const key = async (code, k, modifiers = 0, windowsVirtualKeyCode = 0) => {
    for (const type of ["keyDown", "keyUp"]) await send("Input.dispatchKeyEvent", { type, code, key: k, modifiers, windowsVirtualKeyCode });
    await sleep(200);
  };
  const count = async () => { const i = await api("case.info"); return [i.entities, i.links]; };
  const openCase = async (name) => {
    await until(`[...document.querySelectorAll(".caserow .clip")].some(e => e.innerText === ${q(name)})`);
    await click(".caserow .open", await run(`[...document.querySelectorAll(".caserow .clip")].findIndex(e => e.innerText === ${q(name)})`));
  };
  const look = async (to, theme) => {
    await page(3);
    await fill("#language", to);
    await fill("select:not(#language)", theme);
    lang = to;
  };
  const step = async (name, what) => {
    try {
      const r = await what();
      check(name, r === undefined || r === true, r);
      if (r !== undefined && r !== true) await shot(`failed-${name.replace(/\W+/g, "-").slice(0, 40)}`);
    } catch (e) {
      check(name, false, String(e));
      await shot(`failed-${name.replace(/\W+/g, "-").slice(0, 40)}`);
      await run('document.querySelectorAll("dialog[open]").forEach(d => d.close())').catch(() => {});
    }
  };

  check("the window reaches the engine", await ready());
  for (const c of cases) {
    const a = await invoke(c.request);
    check(`contract: ${c.name}`, c.ok ? covers(a.ok, c.ok) : covers(a.error, c.error), a);
  }
  const denied = await run('window.__TAURI_INTERNALS__.invoke("plugin:event|emit", { event: "x", payload: 1 }).then(() => "allowed", () => "denied")');
  check("the window may not use anything but our commands", denied === "denied", denied);
  const opened = await run('window.__TAURI_INTERNALS__.invoke("open_page", { source: "none", input: { type: "domain", value: "x" }, page: "link", url: "https://example.com" }).then(() => "opened", () => "refused")');
  check("the window cannot open an address of its own choice", opened === "refused", opened);
  const out = await run('fetch("https://example.com/").then(() => "allowed", () => "blocked")');
  check("the window cannot reach the internet itself", out === "blocked", out);
  const inline = await run('new Promise(r => { const s = document.createElement("script"); s.textContent = "window.__bad = 1"; document.body.append(s); setTimeout(() => r(window.__bad ? "ran" : "blocked"), 100); })');
  check("injected scripts do not run", inline === "blocked", inline);

  await run("location.reload()").catch(() => {});
  await sleep(500);
  await ready();
  await look("en", "light");

  await step("a source is made, tested and saved", async () => {
    await page(1);
    await click("#new-source");
    await fill("input[name=new-name]", "Myhosts");
    await press("new.go");
    await click("#tab-request");
    await fill('input[name="requests[0].url"]', "nonsense");
    await click("#save");
    if (!await until('document.activeElement.name === "requests[0].url"')) return "the wrong field was not shown";
    await fill('input[name="requests[0].url"]', `${here}/find`);
    await press("edit.query_add");
    await fill('[data-field="requests[0].query"] .rw input.key', "q");
    await fill('[data-field="requests[0].query"] .rw input:not(.key)', "{{input.value}}");
    await click("#tab-mapping");
    await fill('input[name="mapping[0].each"]', "$.hosts[*]");
    await fill('input[name="mapping[0].value"]', "$.name");
    await fill('input[name="mapping[0].relation"]', "covers");
    await click("#save");
    if (!await until('!document.querySelector("#unsaved")')) return "not saved";
    await fill('input[name="test-value"]', "example.com");
    await click("#run-test");
    await press("ask.review");
    if (asked.length) return "a local address was asked without approval";
    await press("local.allow");
    if (!await says("#report", "h11.example.com")) return "the test did not find the hosts";
    await shot("editor-light");
    if (!await until('[...document.querySelectorAll("#report .leaf button")].some(b => b.innerText === "h0.example.com")')) return "the reply has no values to click";
    await run('[...document.querySelectorAll("#report .leaf button")].find(b => b.innerText === "h0.example.com").click()');
    await until('document.querySelector(".use select[name=use-type]")?.value === "domain"');
    await shot("pick");
    await click(".use button[type=submit]");
    if (!await until('document.querySelector(\'input[name="mapping[1].each"]\')?.value === "$.hosts[*]" && document.querySelector(\'input[name="mapping[1].value"]\').value === "$.name"')) return "a click on a value made no rule";
    return asked[0] === "/find?q=example.com" || asked;
  });
  await step("a key in a header is noticed, and unsaved work is not lost", async () => {
    await click("#tab-request");
    await press("edit.headers_add");
    await fill('[data-field="requests[0].headers"] .rw input.key', "X-Api-Key");
    await fill('[data-field="requests[0].headers"] .rw input:not(.key)', "abc123def456ghi789");
    await click("#save");
    if (!await until('!!document.querySelector("dialog[open]")')) return "the key was not noticed";
    await key("Escape", "Escape", 0, 27);
    await page(0);
    if (!await until('!!document.querySelector("dialog[open]") && !!document.querySelector("#unsaved")')) return "left without asking";
    await click("dialog[open] button[type=submit]");
  });
  await step("a command becomes a source", async () => {
    await page(1);
    await click("#new-source");
    await click("input[name=from][value=curl]");
    await fill("textarea[name=curl]", "wget https://api.example.com");
    await press("new.go");
    if (!await says("body", label("new.curl_bad"))) return "an unreadable command was not explained";
    await fill("textarea[name=curl]", "curl -k 'https://api.example.com/hosts?domain=example.com' -H 'Accept: application/json'");
    await fill("input[name=curl-value]", "example.com");
    await shot("new-curl");
    await press("new.go");
    await click("#tab-request");
    const url = await until('document.querySelector(\'input[name="requests[0].url"]\')?.value');
    const got = await run('({ value: document.querySelector("input[name=test-value]").value, query: document.querySelector(\'[data-field="requests[0].query"] .rw input:not(.key)\').value })');
    if (url !== "https://api.example.com/hosts" || got.value !== "example.com" || got.query !== "{{input.value}}") return { url, ...got };
    await fill('select[name="requests[0].pages"]', "number");
    if (!await until('!!document.querySelector(\'[name="requests[0].pages.most"]\')')) return "no fields for pages";
    await shot("pages");
    await page(0);
    if (!await until('!!document.querySelector("dialog[open]")')) return "left without asking";
    await click("dialog[open] button[type=submit]");
  });
  const find = async (name) => (await api("source.list", {})).find((s) => s.name === name);
  await step("a source is changed and rolled back", async () => {
    const { id } = await find("Myhosts");
    await page(1);
    await fill("input[name=find-sources]", "Myhosts");
    await until('document.querySelectorAll(".stable .tr").length === 1');
    await click('.sname button[class=clip]', await run('[...document.querySelectorAll(".sname button")].findIndex(e => e.innerText === "Myhosts")'));
    await fill('input[name="name"]', "Myhosts two");
    await click("#save");
    await until('!document.querySelector("#unsaved")');
    await press("edit.history");
    await click("dialog[open] input[type=radio]", 1);
    await sleep(300);
    await shot("history");
    await click("dialog[open] button[type=submit]");
    await until('!document.querySelector("dialog[open]")');
    const now = (await api("source.get", { source: id })).row;
    return now.name === "Myhosts" || now;
  });

  await step("what the words of a reply mean can be edited", async () => {
    await page(1);
    await fill("input[name=find-sources]", "URLhaus");
    await until('[...document.querySelectorAll(".sname button")].some(e => e.innerText === "URLhaus")');
    await click('.sname button[class=clip]', await run('[...document.querySelectorAll(".sname button[class=clip]")].findIndex(e => e.innerText === "URLhaus")'));
    await click("#tab-response");
    const rules = () => run('document.querySelectorAll(\'[data-field="response.says"] .maprow\').length');
    await until('!!document.querySelector(\'[name="response.says[3].matches"]\')');
    if (await rules() !== 4) return "the rules are not shown";
    await fill('input[name="response.says[0].matches"]', "(");
    await click('[data-field="response.says"] > button');
    if (!await until('!!document.querySelector(\'[name="response.says[4].matches"]\')')) return "no rule was added";
    await click("#save");
    if (!await until('document.activeElement.name === "response.says[0].matches"')) return "the wrong pattern was not shown";
    await shot("says");
    await fill('input[name="response.says[0].matches"]', "^ok$");
    await click('[data-field="response.says"] .maprow button', 4);
    return await until('document.querySelectorAll(\'[data-field="response.says"] .maprow\').length === 4 && !document.querySelector("#unsaved")') || "undoing every change still counts as unsaved";
  });

  await look("uk", "dark");
  await step("many sources stay easy to find", async () => {
    const all = await api("source.list", {});
    await page(1);
    await fill("input[name=find-sources]", "");
    await click(".branch .fold", await run('[...document.querySelectorAll(".branch")].filter(e => e.querySelector(".fold")).findIndex(e => e.innerText.startsWith("Домени"))'));
    await click(".cat.part", await until('[...document.querySelectorAll(".cat.part")].findIndex(e => e.innerText.startsWith("Сертифікати"))'));
    const some = all.filter((s) => s.categories.includes("Domains/Certificates")).length;
    if (!some || !await until(`document.querySelectorAll(".stable .tr").length === ${some}`)) return `not ${some} certificate sources`;
    await shot("tree-uk");
    await click(".cat");
    const took = await run(`new Promise(done => { const e = document.querySelector("input[name=find-sources]"); const from = performance.now(); Object.getOwnPropertyDescriptor(HTMLInputElement.prototype, "value").set.call(e, "сертиф"); e.dispatchEvent(new Event("input", { bubbles: true })); requestAnimationFrame(() => requestAnimationFrame(() => done(Math.round(performance.now() - from)))); })`);
    console.log(`     a search through ${all.length} sources took ${took} ms`);
    if (!await until('document.querySelectorAll(".stable .tr").length > 1 && document.querySelector(".stable").innerText.includes("Myhosts") === false')) return "nothing found by category name";
    const plain = all.find((s) => s.kind === "link" && !s.fills_in && !s.inputs.length && s.contact === "passive");
    await fill("input[name=find-sources]", plain.name);
    const at = await until(`1 + [...document.querySelectorAll(".sname button")].findIndex(e => e.innerText === ${q(plain.name)})`);
    await click(".stable .tr [aria-haspopup=menu]", at - 1);
    await press("library.open_page");
    if (!await says("dialog[open]", "http")) return "the address was not shown";
    await shot("page-uk");
    await press("cancel");
    await fill("input[name=find-sources]", "");
    return took < 500 || `slow: ${took} ms`;
  });
  await step("updates of default sources are shown, chosen and taken", async () => {
    const all = sources();
    const { row, record } = await api("source.get", { source: "dns" });
    await api("source.update", { source: "dns", base: row.revision, record: { ...record, name: "Мій DNS" } });
    const next = async (id, change) => {
      const { record: r } = await api("source.get", { source: id });
      return api("source.yaml", { record: change({ ...r, name: r.name }) });
    };
    all.dns = await next("dns", (r) => ({ ...r, name: "DNS", website: "https://dns.example/" }));
    all.rdap = await next("rdap", (r) => ({ ...r, tags: ["швидке"] }));
    all.crtsh = await next("crtsh", (r) => ({ ...r, requests: r.requests.map((x) => ({ ...x, url: "https://moved.example/" })) }));
    all["new-page"] = "schema: 1\nname: Нова сторінка\nkind: link\ninput: {types: []}\nlink: https://example.com/\n";
    const give = (text) => run(`(() => { const d = new DataTransfer(); d.items.add(new File([${q("")} + ${q(text)}], "a.pack")); const e = document.querySelector("input[name=pack]"); e.files = d.files; e.dispatchEvent(new Event("change", { bubbles: true })) })()`);
    await click("#updates");
    if (!await until(`document.querySelector("dialog[open]")?.innerText.includes(${q(label("updates.none"))})`, 20000)) return "not up to date at first";
    await shot("updates-none-uk");
    const moreRecipes = { ...allRecipes(), "new-recipe": "name: Новий рецепт\ninput: [domain]\nsteps:\n  - sources: [new-page, not-here]\n" };
    const moreRules = { ...allRules(), "new-rule": "name: {en: New rule, uk: Нове правило}\ntypes: [domain]\ncommon: {types: [ip]}\nat_least: 2\n" };
    moreRecipes["threat-check"] = moreRecipes["threat-check"].replace(/^name: .*$/m, "name: Threat check 2");
    const good = pack({ number: 2, made: "2027-01-01", sources: all, recipes: moreRecipes, rules: moreRules, off: off() }, testKey(7));
    await give(good.replace("moved.example", "other.example"));
    if (!await says("body", label("error.bad_signature"))) return "an altered pack was taken";
    const from = Date.now();
    await give(good);
    if (!await until(`document.querySelector("dialog[open]")?.innerText.includes("moved.example")`, 20000)) return "the changes are not shown";
    console.log(`     reading a pack of ${Object.keys(all).length} sources took ${Date.now() - from} ms`);
    await shot("updates-uk");
    const on = await run('[...document.querySelectorAll(".offer > label input")].map(e => e.parentElement.innerText.trim().split("\\n")[0] + ":" + e.checked)');
    if (!await says("dialog[open]", "Threat check 2")) return "the changed recipe is not shown";
    await click(".offer summary");
    const lacks = await run('[...document.querySelectorAll(".offer .many label")].find(e => e.innerText.includes("Новий рецепт"))?.innerText');
    if (!lacks?.includes("not-here") || lacks.includes("new-page")) return `of the new recipe: ${lacks}`;
    await run('document.querySelector(".offer .many").scrollIntoView()');
    await shot("updates-new-uk");
    const field = await run('[...document.querySelectorAll(".offer td label")].findIndex(e => e.innerText.trim() === "website")');
    await click(".offer td label", field);
    await click("dialog[open] button[type=submit]");
    if (!await until('!document.querySelector("dialog[open]")')) return "not taken";
    const names = [...(await api("recipe.list")).map((r) => r.recipe.name), ...(await api("rule.list")).map((r) => r.rule.name.uk ?? r.rule.name)];
    if (!["Threat check 2", "Новий рецепт", "Нове правило"].every((n) => names.includes(n))) return `taken: ${names}`;
    for (const [op, id] of [["recipe", "new-recipe"], ["rule", "new-rule"]]) {
      await api(`${op}.delete`, { id });
      await api(`${op}.purge`, { id });
    }
    const now = Object.fromEntries(await Promise.all(["dns", "rdap", "crtsh", "new-page"].map(async (source) => [source, (await api("source.get", { source })).record])));
    const right = now.dns.name === "Мій DNS" && now.dns.website === "https://dns.example/" && q(now.rdap.tags) === q(["швидке"]) && !q(now.crtsh).includes("moved.example") && now["new-page"].name === "Нова сторінка";
    return right || [on, now.dns.name, now.dns.website, now.rdap.tags];
  });
  await step("deleting, restoring and exporting sources", async () => {
    await page(1);
    await fill("input[name=find-sources]", "Myhosts");
    await until('document.querySelectorAll(".stable .tr").length === 1');
    await click(".stable .tr input[type=checkbox]");
    await shot("library-uk");
    await click(".bulk .danger");
    if (!await until('document.querySelectorAll(".stable .tr").length === 0')) return "not deleted";
    await click("#trash");
    await shot("trash-uk");
    await click(".stable .tr [aria-haspopup=menu]");
    await press("library.restore");
    await until('document.querySelectorAll(".stable .tr").length === 0');
    await click(".cat");
    await fill("input[name=find-sources]", "Myhosts");
    if (!await until('document.querySelectorAll(".stable .tr").length === 1')) return "not restored";
    await click(".stable .tr input[type=checkbox]", 1);
    if (!(await until("document.querySelectorAll('.stable .tr input')[1].checked"))) return "not switched on";
    await click(".stable .tr [aria-haspopup=menu]");
    await press("library.export");
    const text = await until('document.querySelector("dialog[open] textarea")?.value');
    await press("close");
    await press("library.import");
    await fill("dialog[open] textarea", text.replace("name: Myhosts", "name: Myhosts again"));
    await press("library.import");
    if (!await says("dialog[open] table", "Myhosts again")) return "not imported";
    await shot("import-uk");
    await press("close");
    const row = await find("Myhosts again");
    return row?.enabled === false || row;
  });
  await step("categories are renamed for all their sources", async () => {
    const { id } = await find("Myhosts again");
    await fill("input[name=find-sources]", "Myhosts again");
    await until('document.querySelectorAll(".stable .tr").length === 1');
    await click(".stable .tr [aria-haspopup=menu]");
    await press("library.to_category");
    await fill("dialog[open] input[name=category]", "Мої");
    await click("dialog[open] button[type=submit]");
    await until('!document.querySelector("dialog[open]")');
    await click(".cat", await until('[...document.querySelectorAll(".cat")].findIndex(e => e.innerText.startsWith("Мої")) || 0'));
    await click(".head [aria-haspopup=menu]");
    await press("library.rename");
    await fill("dialog[open] input[name=category]", "Наші");
    await click("dialog[open] button[type=submit]");
    await until('!document.querySelector("dialog[open]")');
    const c = (await api("source.get", { source: id })).row.categories;
    return c.includes("Наші") && !c.includes("Мої") || c;
  });
  await step("the keys page says where to get a key, and what it is for", async () => {
    // Created by the contract tests.
    const left = (await api("credential.list")).credentials.find((c) => c.name === "abuse.ch");
    if (left) await api("credential.delete", { credential: left.id });
    await page(2);
    if (!await says("#keys", "ThreatFox")) return "the sources that wait are not named";
    const rows = await run('[...document.querySelectorAll(".waits b")].map(e => e.innerText)');
    if (new Set(rows).size !== rows.length || !rows.includes("abuse.ch")) return rows;
    await shot("keys-uk");
    await click(".waits button", await run('[...document.querySelectorAll(".waits button")].findIndex(e => e.ariaLabel.startsWith(' + q(label("keys.get")) + ') && e.ariaLabel.includes("abuse.ch"))'));
    if (!await says("dialog[open]", "https://auth.abuse.ch/")) return "the page is not shown before it opens";
    await key("Escape", "Escape", 0, 27);
    return await until('!document.querySelector("dialog[open]")');
  });
  await step("a key can be tried out, and a source that is down proves nothing", async () => {
    const record = {
      name: "Myscore", kind: "http", input: { types: ["domain"] }, shares: ["domain"], requests: [{ id: "main", url: "https://127.0.0.1:9/{{input.value}}" }],
      auth: { credential: "Myscore key", place: "bearer", sample: { type: "domain", value: "example.com" } },
      mapping: [{ each: "$", value: "$.score", property: "abuse_score", verdict: true }]
    };
    // The shared value can't be the test value.
    const flaws = (await api("source.check", { record })).map((f) => f.field);
    if (flaws.join() !== "auth.sample.type") return flaws;
    record.shares = [];
    const { row } = await api("source.add", { record });
    await api("source.enable", { source: row.id, on: true });
    await api("credential.add", { name: "Myscore key", secret: "abcdefgh12345", hosts: ["https://127.0.0.1:9"] });
    await page(1);
    await page(2);
    // The test button appears after the sources have loaded.
    await until('document.querySelectorAll(`#keys table button[aria-label$=": Myscore key"]`).length === 3');
    await click('#keys table button[aria-label$=": Myscore key"]');
    const ok = await says("#keys table", label("keys.unclear"));
    await shot("key-test-uk");
    const { credentials } = await api("credential.list");
    await api("credential.delete", { credential: credentials.find((c) => c.name === "Myscore key").id });
    return ok || "no word about the test";
  });
  await step("a key is added, used by name and deleted", async () => {
    await page(2);
    await click("#new-key");
    await fill("input[name=key-name]", "Проба");
    await fill("input[name=key-secret]", "abcdefgh12345");
    await fill("textarea[name=key-hosts]", "https://api.example.com");
    await shot("key-uk");
    await click("dialog[open] button[type=submit]");
    if (!await says("#keys table", "Проба")) return "not added";
    if ((await run("document.documentElement.outerHTML")).includes("abcdefgh12345")) return "the key is still in the window";
    await click('#keys table .danger[aria-label*="Проба"]');
    await click("dialog[open] button[type=submit]");
    return await until('!document.querySelector("#keys table")?.innerText.includes("Проба")');
  });
  await step("the proxy setting is checked, saved and removed", async () => {
    await page(3);
    await fill("input[name=proxy]", "ftp://nowhere");
    await click("#save-proxy");
    if (!await until('!!document.querySelector("form small.err")')) return "a wrong address was taken";
    await fill("input[name=proxy]", "socks5://127.0.0.1:9");
    await click("#save-proxy");
    await shot("settings-uk");
    await sleep(200);
    const on = await api("network.get");
    await fill("input[name=proxy]", "");
    await click("#save-proxy");
    await sleep(200);
    const off = await api("network.get");
    return !!on.proxy && !off.proxy || [on, off];
  });

  await step("a case starts with a first entity", async () => {
    await page(0);
    if (await run('!!document.querySelector("#work")')) await press("case.close");
    await fill("input[name=case-name]", "Перевірка");
    await fill("input[name=starting-point]", "example.com");
    await click("#start button[type=submit]");
    await until('!!document.querySelector(".graph canvas")');
    await sleep(700);
    const n = await count();
    return n[0] === 1 || n;
  });
  const middle = () => run('(() => { const r = document.querySelector(".graph").getBoundingClientRect(); return [r.x + r.width / 2, r.y + r.height / 2] })()');
  const mouse = async (type, [x, y], button = "none") => { await send("Input.dispatchMouseEvent", { type, x, y, button, clickCount: type === "mouseMoved" ? 0 : 1 }); await sleep(60); };
  await step("a lookup is started from the graph, with evidence", async () => {
    const at = await middle();
    await mouse("mouseMoved", at);
    await mouse("mousePressed", at, "right");
    await mouse("mouseReleased", at, "right");
    if (!await until('!!document.querySelector("#menu")')) return "no menu on the graph";
    await shot("menu-uk");
    const marked = await run('Object.fromEntries([...document.querySelectorAll("#menu > .mrow .mi")].filter(e => e.querySelector(".tag")).map(e => [e.querySelector(".clip").innerText, [...e.querySelectorAll(".tag")].map(x => x.innerText)]))');
    if (marked.VirusTotal?.join() !== label("menu.needs_key") || marked.Myscore?.join() !== label("menu.needs_key")) return marked;
    const groups = await run('document.querySelectorAll("#menu .mi[aria-expanded]").length');
    if (groups < 5) return `only ${groups} groups of pages`;
    await click("#menu .mi[aria-expanded]", 3);
    if (!await until('!!document.querySelector("#menu .sub .mi")')) return "the group did not open";
    const out = await run('(() => { const r = document.querySelector("#menu").getBoundingClientRect(); return r.top < 0 || r.bottom > innerHeight })()');
    if (out) return "the menu leaves the window";
    await shot("menu-group-uk");
    const n = await run('[...document.querySelectorAll("#menu .mi")].findIndex(e => e.innerText.trim() === "Myhosts")');
    await click("#menu .mi", n);
    if (!await until('document.querySelector("#act").innerText.includes("Myhosts:")')) return "the lookup did not finish";
    await sleep(700);
    await shot("graph-uk");
    const c = await count();
    const [e] = (await api("entity.search", { text: "h3.example.com" }));
    const one = e && await api("entity.get", { entity: e.id });
    return c[0] === 13 && c[1] === 12 && !!one || [c, e];
  });
  await step("undo and redo with the keyboard", async () => {
    await run("document.activeElement.blur()");
    await key("KeyZ", "я", 2, 90);
    await until('document.querySelector("#act .num").innerText.includes("1")');
    await sleep(300);
    const a = await count();
    await key("KeyY", "н", 2, 89);
    await sleep(400);
    const b = await count();
    return a[0] === 1 && b[0] === 13 || [a, b];
  });
  await step("a type is dropped on the graph", async () => {
    const [x, y] = await middle();
    await run(`(() => { const d = new DataTransfer(); const p = document.querySelector('[data-type=email]'); p.dispatchEvent(new DragEvent("dragstart", { bubbles: true, dataTransfer: d })); const g = document.querySelector(".graph"); g.dispatchEvent(new DragEvent("drop", { bubbles: true, cancelable: true, dataTransfer: d, clientX: ${x - 150}, clientY: ${y - 120} })) })()`);
    await fill("dialog[open] textarea", "Info@Example.com");
    await click("dialog[open] button[type=submit]");
    await until('!document.querySelector("dialog[open]")');
    const [e] = await api("entity.search", { text: "example.com" }).then((l) => l.filter((e) => e.type === "email"));
    return !!e || "not added";
  });
  await step("the table and the command bar", async () => {
    await click("#views button", 1);
    if (!await says(".rows-table", "h3.example.com")) return "no table";
    await shot("table-uk");
    await key("KeyK", "л", 2, 75);
    if (!await until('!!document.querySelector("dialog[open] input, #commands input")')) return "no command bar";
    await key("Escape", "Escape", 0, 27);
    await click("#views button", 0);
  });
  const onGraph = () => run('Number(document.querySelector("#act .num").innerText.match(/\\d+/)[0])');
  const tabs = () => run('[...document.querySelectorAll("#graphs [role=tab]")].map(e => e.innerText)');
  const chosen = () => run('document.querySelector("#graphs [aria-selected=true]")?.innerText');
  const toMain = async () => { await click("#graphs [role=tab]", 0); await sleep(300); };
  await step("a second graph holds only what is put into it", async () => {
    const all = await onGraph();
    await fill("input[name=find-type]", "");
    await click("[data-type=email]");
    await click("#new-graph");
    await fill("input[name=graph-name]", "Пошта");
    await shot("new-graph-uk");
    await click("dialog[open] button[type=submit]");
    if (!await until('!document.querySelector("dialog[open]") && document.querySelectorAll("#graphs [role=tab]").length === 2')) return "no second graph";
    await sleep(400);
    const inside = await onGraph();
    if (await chosen() !== "Пошта" || inside !== 1) return ["wrong graph", inside];
    await toMain();
    return await onGraph() === all || "the main graph changed";
  });
  await step("entities are put into a graph, looked up there and taken out", async () => {
    await press("tool.none");
    await click("#views button", 1);
    const at = await until('1 + [...document.querySelectorAll(".rows-table .tr")].findIndex(e => e.innerText.trim().startsWith("example.com"))');
    if (!at) return "not in the table";
    await run(`(() => { const e = document.querySelectorAll(".rows-table .tr")[${at - 1}]; const r = e.getBoundingClientRect(); e.dispatchEvent(new MouseEvent("contextmenu", { bubbles: true, cancelable: true, clientX: r.x + 40, clientY: r.y + 10 })) })()`);
    await press("graphs.put");
    const { id } = (await api("graph.list")).at(-1);
    await fill("dialog[open] select[name=graph]", String(id));
    await click("dialog[open] button[type=submit]");
    await until('!document.querySelector("dialog[open]")');
    await click("#views button", 0);
    await click("#graphs [role=tab]", 1);
    await sleep(500);
    if (await onGraph() !== 2) return ["not put in", await onGraph()];
    // Results are added to the graph the lookup was started from.
    await click("[data-type=domain]");
    await click("#info .acts .main");
    await click("#menu .mi", await run('[...document.querySelectorAll("#menu .mi")].findIndex(e => e.innerText.trim() === "Myhosts")'));
    if (!await until('document.querySelector("#act .num").innerText.startsWith("14")', 6000)) return ["the results did not arrive", await run('document.querySelector("#act .num").innerText')];
    await shot("second-graph-uk");
    const before = await count();
    await click("[data-type=email]");
    await run("document.activeElement.blur()");
    await key("Delete", "Delete", 0, 46);
    await sleep(400);
    const after = await count();
    if (await onGraph() !== 13 || q(before) !== q(after)) return ["taking out touched the case", before, after];
    await key("KeyZ", "я", 2, 90);
    await sleep(500);
    return await onGraph() === 14 || "undo did not bring it back";
  });
  await step("a graph is renamed, deleted and brought back", async () => {
    await click("#edit-graph");
    await fill("dialog[open] input[name=graph-name]", "Пошта й домени");
    await click("dialog[open] button[type=submit]");
    await sleep(300);
    if (!(await tabs()).includes("Пошта й домени")) return await tabs();
    await click("#edit-graph");
    await shot("edit-graph-uk");
    await click("#delete-graph");
    await sleep(500);
    if ((await tabs()).length !== 1) return "not deleted";
    await press("tool.undo");
    await sleep(400);
    const back = await api("graph.positions", { graph: (await api("graph.list")).at(-1).id });
    return (await tabs()).length === 2 && back.length === 14 || [await tabs(), back.length];
  });
  await step("notes and tags show on the graph and in the table", async () => {
    await toMain();
    const [e] = await api("entity.search", { text: "h3.example.com" });
    const [f] = await api("entity.search", { text: "info@example.com" });
    for (const [op, args] of [["note.add", { entity: e.id, text: "Примітка" }], ["tag.set", { entities: [f.id], tag: "важливе", on: true }], ["note.add", { entity: f.id, text: "Ще" }]]) await api(op, args);
    await press("case.close");
    await openCase("Перевірка");
    await until('!!document.querySelector(".graph canvas")');
    await sleep(800);
    await shot("badges-uk");
    await click("#views button", 1);
    const row = await until('[...document.querySelectorAll(".rows-table .tr")].find(e => e.innerText.toLowerCase().includes("info@"))?.innerText');
    await shot("table-badges-uk");
    await click("#views button", 0);
    return row.includes("1 нотатка") && row.includes("1 мітка") || row;
  });
  await step("the bars stay on one line in a small window", async () => {
    await send("Emulation.setDeviceMetricsOverride", { width: 1280, height: 760, deviceScaleFactor: 0, mobile: false });
    await click("#graphs [role=tab]", 1);
    await sleep(600);
    await shot("small-uk");
    const tall = await run('["#top", "#tools", "#tabs"].map(s => Math.round(document.querySelector(s).getBoundingClientRect().height))');
    await toMain();
    await usualSize();
    await sleep(300);
    return tall.every((h) => h < 60) || tall;
  });
  await step("panels hide, come back and change their width", async () => {
    await click("#tabs .panel", 0);
    await click("#tabs .panel", 1);
    if (await run('!!document.querySelector("#pal, #side")')) return "still there";
    await sleep(300);
    await shot("no-panels-uk");
    await click("#tabs .panel", 0);
    await click("#tabs .panel", 1);
    const width = () => run('document.querySelector("#side").getBoundingClientRect().width');
    const [x, y, w] = await run('(() => { const r = document.querySelector(".split.right").getBoundingClientRect(); return [r.x, r.y + 300, document.querySelector("#side").getBoundingClientRect().width] })()');
    await mouse("mousePressed", [x, y], "left");
    await send("Input.dispatchMouseEvent", { type: "mouseMoved", x: x - 60, y, button: "left", buttons: 1 });
    await mouse("mouseReleased", [x - 60, y], "left");
    const wide = await width();
    await run('document.querySelector(".split.right").focus()');
    for (let i = 0; i < 2; i++) await key("ArrowRight", "ArrowRight", 0, 39);
    const less = await width();
    return Math.abs(wide - w - 60) < 2 && Math.abs(wide - less - 32) < 2 || [w, wide, less];
  });
  await look("en", "light");
  await page(0);
  await sleep(700);
  await shot("graph-light");
  await step("closing and opening the case keeps it", async () => {
    const before = [await count(), await api("graph.positions", {})];
    await press("case.close");
    await openCase("Перевірка");
    await until('!!document.querySelector(".graph canvas")');
    const after = [await count(), await api("graph.positions", {})];
    return q(before) === q(after) || "something is different";
  });

  await step("what others can see is asked about first, and each verdict stands by itself", async () => {
    const add = async (name, each, shares) => {
      const record = {
        name, kind: "http", input: { types: ["domain"] }, shares, requests: [{ id: "main", url: `${here}/judge/{{input.value}}` }],
        mapping: [{ each, value: "$.name", property: "threat_label", verdict: true }]
      };
      const { row } = await api("source.add", { record });
      await api("source.allow_local", { source: row.id, addresses: [here] });
      await api("source.enable", { source: row.id, on: true });
      return row.id;
    };
    const empty = await add("Knowsnothing", "$.none[*]", []);
    await add("Judge", "$.hosts[0]", ["domain"]);
    await page(2); // reloads the sources
    await sleep(800);
    await page(0);
    await click("#views button", 1);
    const at = await until('1 + [...document.querySelectorAll(".rows-table .tr")].findIndex(e => e.innerText.trim().startsWith("example.com"))');
    if (!at) return "not in the table";
    await run(`(() => { const e = document.querySelectorAll(".rows-table .tr")[${at - 1}]; const r = e.getBoundingClientRect(); e.dispatchEvent(new MouseEvent("contextmenu", { bubbles: true, cancelable: true, clientX: r.x + 40, clientY: r.y + 10 })) })()`);
    await until('!!document.querySelector("#menu")');
    const nth = await run('[...document.querySelectorAll("#menu .mi")].findIndex(e => e.innerText.startsWith("Judge"))');
    if (nth < 0) return "not in the menu";
    if (!await run(`document.querySelectorAll("#menu .mi")[${nth}].innerText.includes(${q(label("source.shared"))})`)) return "not marked";
    const before = asked.length;
    await click("#menu .mi", nth);
    if (!await says("dialog[open] .warn", "Judge")) return "no warning";
    await shot("shared-warning");
    if (await run('document.activeElement?.innerText') !== label("cancel")) return "the safe answer has no focus";
    if (asked.length !== before) return "asked before the answer";
    await click("dialog[open] button[type=submit]");
    if (!await until('document.querySelector("#act").innerText.includes("Judge:")')) return "the lookup did not finish";
    const [e] = await api("entity.search", { text: "example.com" });
    await api("run.start", { source: empty, entity: e.id });
    if (!await says("#verdicts", "h0.example.com")) return "no verdict";
    if (!await says("#verdicts", "Knowsnothing") || !await says("#verdicts", label("verdict.text"))) return "nothing found is not explained";
    await shot("verdicts");
  });

  await step("what is left of a limit is shown before a lookup that needs more", async () => {
    const record = {
      name: "Counted", kind: "http", input: { types: ["domain"] }, requests: [{ id: "main", url: `${here}/judge/{{input.value}}` }],
      mapping: [{ each: "$.hosts[0]", value: "$.name", property: "threat_label" }], limits: { per_minute: 60, per_day: 1 }
    };
    const { row } = await api("source.add", { record });
    await api("source.allow_local", { source: row.id, addresses: [here] });
    await api("source.enable", { source: row.id, on: true });
    const [e] = await api("entity.search", { text: "example.com" });
    await api("run.start", { source: row.id, entity: e.id });
    if (!await until('document.querySelector("#act").innerText.includes("Counted:")')) return "the lookup did not finish";
    await page(2);
    await sleep(800);
    await page(0);
    const at = await until('1 + [...document.querySelectorAll(".rows-table .tr")].findIndex(e => e.innerText.trim().startsWith("example.com"))');
    if (!at) return "not in the table";
    await run(`(() => { const e = document.querySelectorAll(".rows-table .tr")[${at - 1}]; const r = e.getBoundingClientRect(); e.dispatchEvent(new MouseEvent("contextmenu", { bubbles: true, cancelable: true, clientX: r.x + 40, clientY: r.y + 10 })) })()`);
    await until('!!document.querySelector("#menu")');
    const nth = await run('[...document.querySelectorAll("#menu .mi")].findIndex(e => e.innerText.startsWith("Counted"))');
    if (nth < 0) return "not in the menu";
    await click("#menu .mi", nth);
    if (!await says("dialog[open] .warn", "Counted")) return "no warning";
    if (!await says("#left", label("run.left_day").replace("{left}", "0").replace("{limit}", "1"))) return "the numbers are not shown";
    await shot("limit-left");
    await click("dialog[open] button[type=button]");
    return await until('!document.querySelector("dialog[open]")');
  });

  await step("a company is found by name, picked by the user and then looked up", async () => {
    const company = { type: "company", official: { register: "test_register", number: "$.number" } };
    const record = {
      name: "Harbour register", kind: "http", input: { types: ["company"] },
      requests: [
        { id: "search", choose: true, url: `${here}/register`, query: { name: "{{input.value}}" } },
        { id: "one", register: "test_register", url: `${here}/register/{{input.number}}` }
      ],
      mapping: [
        { id: "hit", request: "search", each: "$.hits[*]", value: "$.name", ...company },
        { request: "search", each: "$.hits[*]", value: "$.city", from: "hit", property: "city" },
        { request: "one", each: "$", value: "$.city", property: "city" },
        { request: "one", each: "$.parent", value: "$.name", relation: "subsidiary_of", ...company }
      ]
    };
    const { row } = await api("source.add", { record });
    await api("source.enable", { source: row.id, on: true });
    await page(2);
    await sleep(800);
    await page(0);
    await click("#views button", 1);
    const lookUp = async (name) => {
      await api("entity.add", { type: "company", value: name });
      await page(3);
      await page(0);
      await press("case.close");
      await openCase("Перевірка");
      await click("#views button", 1);
      const at = await until(`1 + [...document.querySelectorAll(".rows-table .tr")].findIndex(e => e.innerText.trim().startsWith(${q(name)}))`);
      if (!at) return false;
      await run(`(() => { const e = document.querySelectorAll(".rows-table .tr")[${at - 1}]; const r = e.getBoundingClientRect(); e.dispatchEvent(new MouseEvent("contextmenu", { bubbles: true, cancelable: true, clientX: r.x + 40, clientY: r.y + 10 })) })()`);
      await until('!!document.querySelector("#menu")');
      const nth = await run('[...document.querySelectorAll("#menu .mi")].findIndex(e => e.innerText.startsWith("Harbour register"))');
      if (nth < 0) return false;
      await click("#menu .mi", nth);
      return true;
    };
    if (!await lookUp("Harbour")) return "not in the menu";
    if (!await says("dialog[open] .warn", label("problem.local_address"))) return "a new local address is not asked about";
    await press("ask.review");
    await press("local.allow");
    if (!await until('document.querySelectorAll(".cands li").length === 12')) return "the companies are not listed";
    const before = await count();
    await fill("dialog [name=find-candidate]", "rotterdam goods 3");
    if (!await until('document.querySelectorAll(".cands li").length === 1')) return "the list is not narrowed";
    await click(".cands input");
    await fill("dialog [name=find-candidate]", "");
    await shot("choose");
    if (q(before) !== q(await count())) return "something was saved before the answer";
    await click("dialog[open] button[type=submit]");
    if (!await says("#act", "Harbour register:")) return "the picked one is not looked up";
    const rows = await until(`(() => { const t = document.querySelector(".rows-table")?.innerText ?? ""; return t.includes("Harbour Holding PLC") && t.includes("Harbour Goods 3 Ltd") && t })()`);
    if (!rows) return "the parent company is not shown";
    if (rows.includes("Goods 4")) return "others were added";
    await shot("chosen");
    if (!await lookUp("Nobody nobody")) return "not in the menu again";
    if (!await until('document.querySelector("dialog[open] #none-of-them") && !document.querySelector(".cands")')) return "nobody found is not said";
    await shot("choose-nobody");
    await click("#none-of-them");
    if (!await says("#toast", "Nobody nobody") && !await says("#toast", "Harbour register")) return "not noted";
    await api("source.delete", { source: row.id });
  });

  await step("a list is downloaded, searched here, and says why a name fits", async () => {
    asked.length = 0;
    await page(1);
    await click("#new-source");
    await fill("input[name=new-name]", "Harbour watchlist");
    await click('input[name=kind][value="list"]');
    await press("new.go");
    await click("#tab-request");
    await fill('input[name="requests[0].url"]', `${here}/watch.csv`);
    if (await run('!!document.querySelector(\'[data-field="requests[0].pages"]\')')) return "a list has no pages";
    await click("#tab-list");
    await fill('input[name="list.born"]', "$.born");
    await fill('input[name="list.country"]', "$.country");
    await click('[data-field="list.names"] ~ button, #edf section.maprow ~ button');
    await fill('input[name="list.names[1].value"]', "$.also");
    await fill('select[name="list.names[1].means"]', "alias");
    await click("#save");
    if (!await until('!document.querySelector("#unsaved")')) return "not saved";
    if (!await says("#saved-list", label("list.none"))) return "a list is there before anybody asked for it";
    if (asked.length) return "downloaded without being asked";
    const { id } = (await api("source.list", {})).find((s) => s.name === "Harbour watchlist");
    await click("#update-list");
    await press("ask.review");
    if (asked.length) return "a local address was asked without approval";
    await press("local.allow");
    if (!await says("#saved-list", texts[lang]["list.saved"].other?.replace("{count}", "2") ?? "2")) return "the list was not downloaded";
    listWorks = false;
    await click("#update-list");
    // Retries after up to 1, 2 and 4 seconds.
    if (!await until(`document.querySelector("#saved-list")?.innerText.includes(${q(label("list.failed_kept"))})`, 15000)) return "a failed update is not said";
    if (!await says("#saved-list", "2")) return "the old list is gone";
    await shot("list");
    listWorks = true;
    const { record, row } = await api("source.get", { source: id });
    const named = { type: "person", official: { register: "watchlist", number: "$.entry.number" }, relation: "possible_match", confidence: "possible" };
    record.mapping = [
      { id: "hit", each: "$.entries[*]", value: "$.name", ...named },
      { each: "$.entries[*]", value: "$.match.text", from: "hit", property: "name_match" },
      { each: "$.entries[*]", value: "$.names[1].name", from: "hit", property: "other_name" },
      { each: "$.entries[*]", value: "$.countries[*]", from: "hit", property: "country" }
    ];
    await api("source.update", { source: id, base: row.revision, record });
    asked.length = 0;
    const added = await api("entity.add", { type: "person", value: "Максим Прикладний" });
    await api("job.wait", { job: (await api("run.start", { source: id, entity: added.entities[0] }))[0] });
    await page(2);
    await page(0);
    await press("case.close");
    await openCase("Перевірка");
    await click("#views button", 1);
    const nth = await until('1 + [...document.querySelectorAll(".rows-table .tr")].findIndex(e => e.innerText.includes("PRYKLADENKO"))');
    if (!nth) return "the listed person is not shown";
    await click(".rows-table .tr", nth - 1);
    if (!await says("#possible", label("match.possible"))) return "it is not said that this is only possible";
    const why = await run('document.querySelector("#info").innerText');
    for (const k of ["match.alias", "match.other_spelling"]) if (!why.includes(label(k))) return `the reason ${k} is missing`;
    if (asked.length > 1 || asked.some((u) => u !== "/watch.csv")) return asked;
    await shot("match");
    // By another name, and with letters that cannot be compared.
    const other = (await api("entity.add", { type: "person", value: "Zoriana Nevidoma" })).entities[0];
    await api("property.add", { entity: other, name: "other_name", value: "Μαξίμ Πρικλάντνι" });
    await api("property.add", { entity: other, name: "other_name", value: "Maksym Prykladnyi" });
    const unread = (await api("entity.add", { type: "person", value: "محمد المثالي" })).entities[0];
    await api("job.wait", { job: (await api("run.start", { source: id, entity: other }))[0] });
    await page(0);
    await press("case.close");
    await openCase("Перевірка");
    for (const [to, theme] of [["uk", "dark"], ["en", "light"]]) {
      await look(to, theme);
      await page(0);
      await click("#views button", 1);
      const at = await until('1 + [...document.querySelectorAll(".rows-table .tr")].findIndex(e => e.innerText.includes("PRYKLADENKO"))');
      await click(".rows-table .tr", at - 1);
      if (!await says("#info", label("match.other_name"))) return "it is not said that another name fitted";
      await shot(`match-other-${to}`);
      // The list of jobs is empty after the case was closed.
      await api("job.wait", { job: (await api("run.start", { source: id, entity: unread }))[0] });
      await click("#act button");
      if (!await says("#jobs", label("problem.name_not_read"))) return "it is not said that the name could not be compared";
      await shot(`match-unread-${to}`);
      await click("#jobs button");
    }
    await look("uk", "dark");
    await api("source.delete", { source: id });
  });

  await step("a site check finds an account, and a site that finds everybody is not believed", async () => {
    asked.length = 0;
    await page(1);
    await click("#new-source");
    await fill("input[name=new-name]", "Harbour people");
    await click('input[name=kind][value="site"]');
    await shot("site-new");
    await press("new.go");
    await click("#tab-request");
    if (await run('!!document.querySelector(\'[data-field="requests[0].pages"]\')')) return "a site check has no pages";
    await fill('input[name="site.page"]', `${here}/people`);
    await fill('input[name="requests[0].url"]', `${here}/people/{{input.value}}`);
    await click("#save");
    if (!await says("#edf", label("flaw.no_value"))) return "a page that is the same for everybody is taken";
    await fill('input[name="site.page"]', `${here}/people/{{input.value}}`);
    await click("#tab-response");
    await fill('textarea[name="site.missing_texts"]', "no such person, sorry\nnobody here");
    await click("#save");
    if (!await until('!document.querySelector("#unsaved")')) return "not saved";
    await fill('input[name="test-value"]', "olena_p");
    await click("#run-test");
    await press("ask.review");
    if (asked.length) return "a local address was asked without approval";
    await press("local.allow");
    if (!await says("#report", `${here}/people/olena_p`)) return "the account is not found";
    if (!await says("#report", label("test.nobody"))) return "the second question is not shown";
    await shot("site-en");
    if (asked.length !== 2 || asked[0] !== "/people/olena_p" || asked[1].includes("olena")) return asked;
    const { id } = (await api("source.list", {})).find((s) => s.name === "Harbour people");
    const { record } = await api("source.get", { source: id });
    if (q(record.site.missing_texts) !== q(["no such person, sorry", "nobody here"])) return record.site;
    await click("#tab-response");
    await fill('textarea[name="site.missing_texts"]', "");
    await click("#tab-request");
    await fill('input[name="requests[0].url"]', `${here}/everybody/{{input.value}}`);
    await click("#save");
    if (!await until('!document.querySelector("#unsaved")')) return "not saved again";
    await click("#run-test");
    if (!await says("#report", label("problem.finds_anything"))) return "a site that finds everybody is believed";
    await shot("site-everybody");
    await look("uk", "dark");
    await page(1);
    await click(".cat"); // an earlier step may have left a category selected
    await fill("input[name=find-sources]", "Harbour people");
    await until('document.querySelectorAll(".stable .tr").length === 1');
    await click(".sname button[class=clip]");
    await click("#tab-response");
    await until('!!document.querySelector(\'textarea[name="site.missing_texts"]\')');
    await shot("site-uk");
    await click("#tab-request");
    await shot("site-uk-request");
    await page(1);
    await fill("input[name=find-sources]", "");
    await look("en", "light");
    await api("source.delete", { source: id });
    await page(0);
  });

  await step("a server that is named in a username is asked only after a yes", async () => {
    // The host doesn't exist, and nothing is sent in this step.
    const name = "olena@guild.example";
    const { entities: [entity] } = await api("entity.add", { type: "username", value: name });
    const again = async () => {
      await page(0);
      await press("case.close");
      await openCase("Перевірка");
    };
    await again();
    for (const [lang, theme] of [["en", "light"], ["uk", "dark"]]) {
      await look(lang, theme);
      await page(0);
      await menuOf(name);
      await click('[data-source="mastodon-profile"] .mi');
      for (const key of ["run.value_host", "run.active"]) if (!await says("dialog[open]", label(key))) return [lang, "the question does not say", key];
      await shot(`profile-question-${lang}`);
      await press("cancel");
    }
    await look("en", "light");
    await page(0);
    await api("entity.delete", { entities: [entity] });
    await again();
  });

  await step("a phone number is read on this computer, and nobody is asked", async () => {
    // Numbers reserved for fiction.
    const number = "+442079460000";
    const short = "02079460000";
    const entities = [];
    for (const value of [number, short]) entities.push(...(await api("entity.add", { type: "phone", value })).entities);
    const again = async () => {
      await page(0);
      await press("case.close");
      await openCase("Перевірка");
    };
    await again();
    asked.length = 0;
    const lookUp = async (value) => {
      await menuOf(value);
      await click('[data-source="phone-number"] .mi');
      await sleep(600);
    };
    await lookUp(number);
    if (await run('!!document.querySelector("dialog[open]")')) return "it asks although nobody learns about it";
    for (const [lang, theme, country] of [["en", "light", "United Kingdom (GB)"], ["uk", "dark", "Велика Британія (GB)"]]) {
      await look(lang, theme);
      await page(0);
      await menuOf(number);
      await key("Escape", "Escape", 0, 27);
      await run(`[...document.querySelectorAll(".rows-table .tr")].find(e => e.innerText.trim().startsWith(${q(number)})).click()`);
      for (const text of [country, label("property.number_type"), label("number_type.fixed_line")]) if (!await until(`document.body.innerText.includes(${q(text)})`, 4000)) return [lang, "not shown", text];
      await shot(`phone-${lang}`);
    }
    await look("en", "light");
    await page(0);
    await lookUp(short);
    if (!await until(`document.body.innerText.includes(${q(label("problem.needs_country"))})`, 4000)) return "a number without a code is not explained";
    await shot("phone-short");
    await page(1);
    await click("#new-source");
    await fill("input[name=new-name]", "Numbers at home");
    await click('input[name=kind][value="phone"]');
    await shot("phone-new");
    await press("new.go");
    await click("#tab-request");
    await fill('input[name="phone.country"]', "XX");
    await click("#save");
    if (!await until('!!document.querySelector("#unsaved")') || (await api("source.list", {})).some((s) => s.name === "Numbers at home")) return "a country that does not exist is taken";
    await fill('input[name="phone.country"]', "GB");
    await click("#save");
    if (!await until('!document.querySelector("#unsaved")')) return "not saved";
    await fill('input[name="test-value"]', short);
    await click("#run-test");
    if (!await says("#report", number)) return "the full number is not found";
    if (!await says("#report", label("confidence.possible")) || await run(`document.querySelector("#report").innerText.includes(${q(label("confidence.likely"))})`)) return "an assumed country looks too certain";
    await shot("phone-editor");
    if (asked.length) return asked;
    const { id } = (await api("source.list", {})).find((s) => s.name === "Numbers at home");
    await api("source.delete", { source: id });
    await page(0);
    await api("entity.delete", { entities });
    await again();
  });

  await step("a script starts from a template in a folder picked in the dialog of the system", async () => {
    // The dialog returns the long form of the path.
    const home = realpathSync.native(mkdtempSync(path.join(os.tmpdir(), "osint-template-")));
    const files = ["main.py", "osint_script.py", "source.yaml"];
    let id;
    try {
      for (const [to, theme] of [["en", "light"], ["uk", "dark"]]) {
        const folder = path.join(home, `Мої скрипти ${to}`);
        mkdirSync(folder);
        await look(to, theme);
        await page(1);
        await click("#new-source");
        await fill("input[name=new-name]", "From a template");
        await click('input[name=kind][value="script"]');
        await press("new.go");
        await click("#tab-request");
        const start = async (picked) => {
          await click("#script-template");
          if (!picked) await shot(`template-${to}`);
          await press("script.template_folder");
          pickFolder(texts[to]["ask.folder_title"], picked);
        };
        await start("");
        await sleep(500);
        if (!await run('!!document.querySelector("dialog[open]")') || readdirSync(folder).length) return [to, "cancelling does something"];
        await press("cancel");
        await start(folder);
        if (!await says("#template-state", files.join(", "))) return [to, "it does not say what was saved", await run('document.querySelector("#template-state").innerText')];
        if (readdirSync(folder).toSorted().join() !== files.join()) return [to, "other files were saved", readdirSync(folder)];
        const fields = await run('[...document.querySelectorAll(\'[name="script.folder"], [name="script.program"], [name="script.arguments"]\')].map(e => e.value)');
        if (fields[0] !== folder || !fields[1] || fields[2] !== "main.py") return [to, "the fields are not filled in", fields];
        await shot(`template-saved-${to}`);
        await click("#save");
        if (!await says("#script-state", label("script.not_allowed"))) return [to, "a template may run although nobody said so"];
        ({ id } = (await api("source.list", {})).find((s) => s.name === "From a template"));
        await click("#script-allow");
        answer(texts[to]["ask.title"], texts[to]["ask.yes"]);
        if (!await says("#script-state", label("script.allowed"))) return [to, "a yes changes nothing"];
        await fill('input[name="test-value"]', "test.localhost");
        await click("#run-test");
        if (!await until('!!document.querySelector("#report")?.innerText.trim()')) return [to, "the test says nothing"];
        if (await says("#report", label("problem.script_not_allowed").slice(0, 20), 1500)) return [to, "the test may not run"];
        await shot(`template-test-${to}`);
        writeFileSync(path.join(folder, "main.py"), "# mine");
        await start(folder);
        if (!await says("#template-state", label("script.template_taken").split("{")[0])) return [to, "it does not say that files are there"];
        if (readFileSync(path.join(folder, "main.py"), "utf8") !== "# mine") return [to, "a file was overwritten"];
        await shot(`template-taken-${to}`);
        await api("source.delete", { source: id });
        id = undefined;
        await page(0);
      }
    } finally {
      if (id) await api("source.delete", { source: id });
      rmSync(home, { recursive: true, force: true });
    }
  });
  await step("a script runs only after a yes in a window of the system, and not after it was changed", async () => {
    const folder = mkdtempSync(path.join(os.tmpdir(), "osint-script-"));
    // Follows docs/scripts.md.
    const main = (extra) => writeFileSync(path.join(folder, "main.mjs"), `
      import { createInterface } from "node:readline";
      const say = (m) => console.log(JSON.stringify(m));
      for await (const line of createInterface({ input: process.stdin })) {
        const m = JSON.parse(line);
        if (m.type === "hello") say({ type: "ready", protocol: 1 });
        if (m.type !== "run") continue;
        console.error("asked for " + m.input.value);
        say({ type: "entity", id: "a", kind: "domain", value: "${extra}." + m.input.value, relation: "subdomain", properties: { note: "made up" } });
        say({ type: "done" });
        break;
      }
      process.exit();
    `);
    main("first");
    const file = (name) => shots ? path.join(path.resolve(shots), `${name}.png`) : "";
    const { entities: [domain] } = await api("entity.add", { type: "domain", value: "script.example" });
    let id;
    try {
      for (const [to, theme] of [["en", "light"], ["uk", "dark"]]) {
        await look(to, theme);
        await page(1);
        await click("#new-source");
        await fill("input[name=new-name]", "My script");
        await click('input[name=kind][value="script"]');
        if (to === "en") await shot("script-new");
        await press("new.go");
        await click("#tab-request");
        if (!await says(".permission", label("script.save_first"))) return "a script that is not saved can be allowed";
        await fill('input[name="script.folder"]', folder);
        await fill('input[name="script.program"]', to === "en" ? "no-such-program" : process.execPath);
        await fill('textarea[name="script.arguments"]', "main.mjs");
        await click("#save");
        if (to === "en") {
          if (!await says(".permission", label("script.no_program"))) return "a program that does not exist is not reported";
          await shot("script-no-program");
          await fill('input[name="script.program"]', process.execPath);
          await click("#save");
        }
        if (!await says("#script-state", label("script.not_allowed"))) return [to, "it may run although nobody said so"];
        ({ id } = (await api("source.list", {})).find((s) => s.name === "My script"));
        await fill('input[name="test-value"]', "script.example");
        await click("#run-test");
        if (!await says("#report", label("problem.script_not_allowed").slice(0, 20))) return [to, "a test runs without a permission"];
        await shot(`script-editor-${to}`);
        // Closing the dialog means "no", which is also the default button.
        for (const [button, name] of [["", ""], [label("ask.no"), `script-question-${to}`]]) {
          await click("#script-allow");
          const said = answer(texts[to]["ask.title"], button, name && file(name));
          if (!said.text.includes(folder) || !said.text.includes("main.mjs")) return [to, "the question does not say what it is about", said];
          const at = ["ask.no", "ask.yes"].map((k) => said.buttons.indexOf(texts[to][k]));
          if (at[0] < 0 || at[1] < at[0]) return [to, "the first button, which Enter presses, does not mean no", said.buttons];
          await sleep(500);
          if ((await api("script.look", { source: id })).allowed) return [to, "a no is taken as a yes", button];
        }
        await click("#script-allow");
        answer(texts[to]["ask.title"], texts[to]["ask.yes"]);
        if (!await says("#script-state", label("script.allowed"))) return [to, "a yes changes nothing"];
        await click("#run-test");
        if (!await says("#report", "first.script.example")) return [to, "the test finds nothing", await run('document.querySelector("#report").innerText')];
        if (!await says("#report", "asked for script.example")) return [to, "the notes of the script are missing"];
        await shot(`script-test-${to}`);
        if (to === "en") {
          await page(0);
          await press("case.close");
          await openCase("Перевірка");
          await menuOf("script.example");
          await click(`[data-source="${id}"] .mi`);
          if (!await until('[...document.querySelectorAll(".rows-table .tr")].some(e => e.innerText.trim().startsWith("first.script.example"))')) return "a lookup finds nothing";
          await shot("script-found");
          await page(1);
        }
        main("second");
        if ((await api("script.look", { source: id })).allowed) return [to, "a changed script may still run"];
        await run('window.dispatchEvent(new Event("focus"))');
        if (to === "uk") {
          await click("#run-test");
          if (!await says("#report", label("problem.script_not_allowed").slice(0, 20))) return "a changed script runs";
          await run('[...document.querySelectorAll("#report button")].at(0).click()');
          if (!await says("#script-state", label("script.changed"))) return "the change is not shown";
          await run('document.querySelector(".permission").scrollIntoView()');
          await shot("script-changed-uk");
        }
        main("first");
        await api("source.delete", { source: id });
        id = undefined;
        await page(0);
      }
    } finally {
      if (id) await api("source.delete", { source: id });
      rmSync(folder, { recursive: true, force: true });
    }
    const found = (await api("entity.search", { text: "first.script.example", limit: 5 })).map((e) => e.id);
    await api("entity.delete", { entities: [domain, ...found] });
    await page(0);
    await press("case.close");
    await openCase("Перевірка");
  });

  await step("a username is checked on many sites at once, and only after a yes", async () => {
    // Real sites, but nothing is sent in this step.
    const sites = (await api("source.list", {})).filter((s) => s.kind === "site");
    const on = sites.filter((s) => s.enabled).length;
    if (sites.length < 500 || on < 20 || on > 40) return ["site checks", sites.length, on];
    const name = "made_up_olena";
    const { entities: [entity] } = await api("entity.add", { type: "username", value: name });
    const again = async () => { // changes made directly through the engine only show up now
      await page(0);
      await press("case.close");
      await openCase("Перевірка");
    };
    await page(2); // reloads the sources
    await sleep(800);
    await again();
    await menuOf(name);
    if (!await run(`document.querySelector("#sites").innerText.includes("${on}")`)) return "the number of sites is wrong";
    if (await run('[...document.querySelectorAll("#menu > .mrow")].some(e => e.innerText.startsWith("Codeberg"))')) return "every site stands in the menu";
    await press("menu.sites_some");
    if (!await until('document.querySelectorAll("#menu [data-group]").length > 3')) return "no groups of sites";
    if (await run('!!document.querySelector("[data-group*=Adults], [data-group*=Sensitive]")')) return "sensitive sites are on";
    await shot("sites-menu");
    await click("#sites");
    if (!await says("dialog[open]", label("run.sites"))) return "no question first";
    if (await run('document.querySelector("dialog[open] h2").innerText.length') > 90) return "the title names every site";
    if (!await run('!!document.querySelector("#hosts:not([open])")')) return "the addresses are not folded away";
    await shot("sites-question");
    await press("cancel");
    if (await run(`[...document.querySelectorAll("#act .job")].some(e => e.innerText.includes("GitHub"))`)) return "a site was asked without a yes";
    await menuOf(name);
    await press("menu.sites_more");
    if (!await until('document.querySelector("#library select")?.value === "site"')) return "the other sites are not shown";
    await until('document.querySelectorAll(".stable .tr").length > 5');
    if (await run('document.querySelectorAll("aside .cat.part, aside .part").length') < 10) return "the groups of sites are not shown";
    await shot("sites-more");
    await press("library.clear");
    await click(".cat");
    await look("uk", "dark");
    await page(0);
    await menuOf(name);
    await press("menu.sites_some");
    await shot("sites-menu-uk");
    await click("#sites");
    await until('!!document.querySelector("dialog[open]")');
    await shot("sites-question-uk");
    await press("cancel");
    await look("en", "light");
    await page(0);
    await api("entity.delete", { entities: [entity] });
    await again();
  });

  await step("two that may be the same are compared, and only the user joins or parts them", async () => {
    await press("case.close");
    await api("case.create", { name: "Схожі" });
    const add = async (type, value, number, facts) => {
      const { entities: [entity] } = await api("entity.add", { type, value, official: { register: "register", number } });
      for (const [name, v] of Object.entries(facts)) await api("property.add", { entity, name, value: v, confidence: "likely" });
      return entity;
    };
    const one = await add("person", "Олексій Прикладенко", "1", { born: "1971", country: "UA", occupation: "Капітан" });
    const two = await add("person", "Aleksei PRIKLADENKO", "LISTED-22", { born: "1971-03-12", country: "ua", other_name: "Зразок Тестенко" });
    const three = await add("person", "Zrazok TESTENKO", "LISTED-33", { country: "UA" });
    const harbour = await add("company", "Вигадана Гавань", "77", {});
    for (const from of [one, two]) await api("link.add", { from, to: harbour, relation: "director_of", confidence: "likely" });
    await api("case.close");
    const pairs = 'document.querySelectorAll("#info > .way").length';
    for (const [to, theme] of [["uk", "dark"], ["en", "light"]]) {
      await look(to, theme);
      await page(0);
      if (!await run('!!document.querySelector("#work")')) await openCase("Схожі");
      await until('!!document.querySelector("#work")');
      await sleep(500);
      await run('document.querySelector("#side .back") && document.activeElement?.blur(); 1');
      await key("Escape", "Escape", 0, 27);
      await click("#same-button");
      if (!await until(`${pairs} === 2`)) return ["pairs", await run(pairs)];
      const text = await run('document.querySelector("#info").innerText');
      for (const k of ["same.caution", "match.other_spelling", "match.born_same", "same.same_neighbour", "same.alias", "same.other_number"]) {
        if (!text.includes(label(k))) return `"${label(k)}" is not said`;
      }
      await shot(`same-${to}`);
      // Common values are highlighted.
      await click("#info > .way .acts button", 0);
      if (!await until('document.querySelectorAll("dialog .compare tbody tr").length >= 6')) return "nothing is compared";
      if (await run('document.querySelectorAll("dialog .compare b").length') !== 4) return ["marked as the same", await run('[...document.querySelectorAll("dialog .compare b")].map(e => e.innerText)')];
      if (await run('document.querySelector("dialog").scrollWidth > document.querySelector("dialog").clientWidth + 1')) return "the comparison is cut off";
      await shot(`compare-${to}`);
      // The second one is kept, and the case has one entity less.
      const count = (await api("entity.list", { after: null })).length;
      await click("dialog input[name=keep]", 1);
      await click("dialog button[type=submit]");
      if (!await until(`!document.querySelector("dialog") && ${pairs} === 1`)) return "the next pair is not shown";
      if ((await api("entity.list", { after: null })).length !== count - 1) return "both are still there";
      const kept = await api("entity.get", { entity: two });
      if (kept.merges[0]?.merged !== one || !kept.merges[0].reason) return kept.merges;
      // The entity itself shows the hint.
      await run(`document.querySelector("#info > .way .lrow").click()`);
      if (!await says("#maybe-same", label("same.compare"))) return "the entry says nothing";
      if (!await says("#info", label("details.merged"))) return "it does not say what was merged";
      await shot(`maybe-same-${to}`);
      await press("details.unmerge");
      if (!await until('!document.querySelector("#info").innerText.includes(' + q(label("details.merged")) + ')')) return "not separated";
      if ((await api("entity.list", { after: null })).length !== count) return "one is missing";
      await click("#side .back");
      if (!await until(`${pairs} === 2`)) return "it is not suggested again";
      // Mark the other pair as different.
      await click("#info > .way:nth-of-type(2) .acts button", 1);
      await fill("input[name=line]", "Another birth date");
      await click(".line button[type=submit]");
      if (!await until(`${pairs} === 1 && !!document.querySelector("#apart")`)) return "not kept apart";
      await click("#apart > summary");
      if (!await says("#apart", "Another birth date")) return "the reason is gone";
      await shot(`apart-${to}`);
      const { apart } = await api("same.list");
      if (apart.length !== 1 || ![apart[0].one, apart[0].other].includes(three)) return apart;
      await click("#apart .acts button");
      if (!await until(`${pairs} === 2 && !document.querySelector("#apart")`)) return "it cannot be suggested again";
    }
    await press("case.close");
    await openCase("Перевірка");
    await until('!!document.querySelector("#work")');
  });

  await step("a common username is warned about, and accounts that name each other wait for the user", async () => {
    await press("case.close");
    await api("case.create", { name: "Записи" });
    const add = async (type, value) => (await api("entity.add", { type, value })).entities[0];
    await add("username", "john.smith");
    await add("username", "sunfish_ada");
    const one = await add("account", "https://guild.example/@sunfish_ada");
    const two = await add("account", "https://code.example/sunfish_ada");
    const third = await add("account", "https://photo.example/sunfish_ada");
    for (const [from, to] of [[one, two], [two, one], [one, third]]) await api("link.add", { from, to, relation: "lists", confidence: "confirmed" });
    await api("case.close");
    const choose = async (name) => {
      await click("#views button", 1);
      const row = `[...document.querySelectorAll(".rows-table .tr")].find(e => e.innerText.trim().startsWith(${q(name)}))`;
      if (!await until(`!!${row}`)) throw new Error(`${name} is not in the table`);
      await run(`${row}.click()`);
      await until(`document.querySelector("#info h2")?.innerText === ${q(name)}`);
      await sleep(300);
    };
    for (const [to, theme] of [["uk", "dark"], ["en", "light"]]) {
      await look(to, theme);
      await page(0);
      if (!await run('!!document.querySelector("#work")')) await openCase("Записи");
      await until('!!document.querySelector("#work")');
      await choose("sunfish_ada");
      if (await run('!!document.querySelector("#common-name")')) return "a rare username is called common";
      await choose("john.smith");
      if (!await says("#common-name", label("common.so"))) return "a common username is not warned about";
      await shot(`common-${to}`);
      await menuOf("john.smith");
      await click("#sites"); // declined before anything is sent
      if (!await says("dialog[open] #common-name", label("common.so"))) return "the question does not warn";
      await shot(`common-question-${to}`);
      await press("cancel");
      await choose("https://code.example/sunfish_ada");
      if (!await says("#maybe-owner", label("owner.each_other")) || !await says("#maybe-owner", label("confidence.likely"))) return "the account says nothing";
      await shot(`owner-${to}`);
      await key("Escape", "Escape", 0, 27);
      await click("#same-button");
      // The third one is only listed, so there is one pair.
      if (!await until('document.querySelectorAll("#owners-of-accounts .way").length === 1')) return "not one pair";
      await shot(`owners-of-accounts-${to}`);
      await click("#owners-of-accounts .acts button", 1);
      await fill("input[name=line]", "Two friends");
      await click(".line button[type=submit]");
      if (!await until('!document.querySelector("#owners-of-accounts") && !!document.querySelector("#apart")')) return "not kept apart";
      await click("#apart > summary");
      await click("#apart .acts button");
      if (!await until('!!document.querySelector("#owners-of-accounts")')) return "it cannot be suggested again";
      await click("#owners-of-accounts .acts button", 0);
      if (!await until('!document.querySelector("#owners-of-accounts")')) return "a yes changes nothing";
      const made = (await api("entity.get", { entity: one })).links.find((l) => l.relation === "same_owner");
      if (made?.support.confidence !== "confirmed" || (await api("entity.list", { after: null })).length !== 5) return ["the link", made];
      await api("link.delete", { link: made.id });
      await press("case.close");
    }
    await openCase("Перевірка");
    await until('!!document.querySelector("#work")');
  });

  await step("who owns whom stands from top to bottom, with shares, circles and what is over", async () => {
    await press("case.close");
    await api("case.create", { name: "Власники" });
    const add = async (type, value, number) => (await api("entity.add", { type, value, official: { register: "register", number } })).entities[0];
    const olena = await add("person", "Олена Зразок", "1");
    const fund = await add("company", "Sample Fund With a Very Long Name That Needs Two Lines", "2");
    const holding = await add("company", "Вигаданий Холдинг", "3");
    const harbour = await add("company", "Harbour Goods", "4");
    const north = await add("company", "Harbour North", "5");
    const south = await add("company", "Harbour South", "6");
    const top = await add("company", "Top of All", "7");
    const former = await add("person", "Former Owner", "8");
    const owned = (from, to, relation, share, period) => api("link.add", { from, to, relation, confidence: "likely", ...(share && { share }), ...(period && { period }) });
    await owned(holding, olena, "controlled_by", "25-50", { from: Date.UTC(2016, 3, 6) });
    await owned(holding, fund, "owned_by", "33.6");
    await owned(harbour, holding, "subsidiary_of");
    await owned(harbour, top, "ultimate_parent");
    await owned(harbour, former, "owned_by", "100", { from: Date.UTC(2010, 0, 1), to: Date.UTC(2016, 0, 1) });
    await owned(north, harbour, "owned_by", "100");
    await owned(south, harbour, "owned_by", "12.5");
    await owned(holding, south, "owned_by", "5");
    await api("case.close");
    const cards = '[...document.querySelectorAll(".chain .card")]';
    const shares = '[...document.querySelectorAll(".chain .share")].map(e => e.innerText.trim())';
    const y = (name) => run(`${cards}.find(e => e.innerText.includes(${q(name)}))?.getBoundingClientRect().top ?? null`);
    for (const [to, theme] of [["uk", "dark"], ["en", "light"]]) {
      await look(to, theme);
      await page(0);
      if (!await run('!!document.querySelector("#work")')) await openCase("Власники");
      await until('!!document.querySelector("#work")');
      await sleep(400);
      await press("view.owners");
      if (!await until(`${cards}.length >= 6`)) return ["cards", await run(`${cards}.length`)];
      // Starts with the best connected entity, others can be selected.
      await run(`(() => { const s = document.querySelector("select[name=owners-about]"); s.value = "${harbour}"; s.dispatchEvent(new Event("change", { bubbles: true })); })()`);
      if (!await until('document.querySelector(".card.middle")?.innerText.includes("Harbour Goods")')) return "it is not in the middle";
      await until(`${cards}.length === 7`);
      const order = [];
      for (const n of ["Sample Fund", "Вигаданий", "Harbour Goods", "Harbour North"]) order.push(await y(n));
      if (order.some((v, i) => v === null || (i && v <= order[i - 1]))) return ["not from top to bottom", order];
      const text = (await run(shares)).join("|");
      const wanted = to === "uk" ? ["25–50\u00a0%", "33,6\u00a0%", "12,5\u00a0%", "↻ 5\u00a0%", label("owners.in_the_end")] : ["25–50%", "33.6%", "12.5%", "↻ 5%", label("owners.in_the_end")];
      for (const w of wanted) if (!text.includes(w)) return [`"${w}" is missing`, text];
      if (!await says(".owners .about", label("owners.circles")) || !await says(".owners .about", label("owners.skipped"))) return "circles are not explained";
      if (await run(`${cards}.some(e => e.innerText.includes("Former Owner"))`)) return "what is over shows";
      // No overlapping cards or labels.
      const hidden = await run(`(() => { const r = [...document.querySelectorAll(".chain .card, .chain .share")].map(e => [e.innerText, e.getBoundingClientRect()]); return r.flatMap(([a, p], i) => r.slice(i + 1).filter(([, s]) => p.left < s.right - 1 && s.left < p.right - 1 && p.top < s.bottom - 1 && s.top < p.bottom - 1).map(([b]) => a + " / " + b)); })()`);
      if (hidden.length) return hidden;
      await shot(`owners-${to}`);
      await click("input[name=owners-past]");
      if (!await until(`${cards}.length === 8 && document.querySelectorAll(".chain .share.past").length === 1`)) return "what is over does not show";
      await shot(`owners-past-${to}`);
      // Arrow keys move between cards, Enter shows the details.
      await run('document.querySelector(".card.middle").focus(); 1');
      await key("ArrowUp", "ArrowUp", 0, 38);
      const up = await run('document.activeElement?.innerText ?? ""');
      if (!up || up.includes("Harbour Goods")) return ["the arrow key goes nowhere", up];
      // Shares show their source.
      await run(`[...document.querySelectorAll(".chain .share")].find(e => e.innerText.includes("33")).click()`);
      if (!await says("#info", label("property.share")) || !await says("#info", to === "uk" ? "33,6" : "33.6%")) return "the share has no evidence";
      await run(`${cards}.find(e => e.innerText.includes("Harbour South")).click()`);
      if (!await until('!!document.querySelector("#owners-centre")') || !await until('!!document.querySelector("#owners-open")')) return "it cannot be put into the middle";
      await click("#owners-centre");
      if (!await until('document.querySelector(".card.middle")?.innerText.includes("Harbour South")')) return "another does not come into the middle";
      if (await run('document.querySelector("#center").scrollWidth > document.querySelector("#center").clientWidth + 1')) return "the page is cut off";
      await press("view.graph");
    }
    // Share entered by the user. Invalid input is rejected without losing it.
    await press("view.table");
    await until('document.querySelectorAll(".rows-table .tr").length === 8');
    const pick = (name, ctrlKey) => run(`[...document.querySelectorAll(".rows-table .tr")].find(e => e.innerText.includes(${q(name)})).dispatchEvent(new MouseEvent("click", { bubbles: true, ctrlKey: ${ctrlKey} }))`);
    await pick("Harbour North", false);
    await pick("Former Owner", true);
    await press("many.link");
    if (await run('!!document.querySelector("dialog input[name=share]")')) return "a share is asked for where none can be";
    await run('(() => { const s = document.querySelector("dialog select[name=relation-kind]"); s.value = "owned_by"; s.dispatchEvent(new Event("change", { bubbles: true })); })()');
    await fill("dialog input[name=share]", "half");
    await shot("owners-link");
    await click("dialog button[type=submit]");
    await sleep(600);
    if (await run('document.querySelector("dialog input[name=share]")?.value') !== "half") return "a share that is none was taken";
    await fill("dialog input[name=share]", "12,5 %");
    await click("dialog button[type=submit]");
    if (!await until('!document.querySelector("dialog")')) return "the share is refused";
    const said = [];
    for (const l of await api("link.list", { after: null })) said.push(...(await api("link.claims", { link: l.id })).filter((c) => c.property === "share").map((c) => c.value));
    if (said.toSorted().join() !== "100,100,12.5,12.5,25-50,33.6,5") return said;
    await press("case.close");
    await openCase("Перевірка");
    await until('!!document.querySelector("#work")');
  });

  await step("a favourite stands first, and what its page says is added with the page as evidence", async () => {
    // Don't touch the real clipboard.
    await run('navigator.clipboard.writeText = async () => {}; 1');
    const source = (await api("source.list", {})).find((s) => s.kind === "link" && s.fills_in && s.contact === "passive" && s.enabled && s.inputs.includes("domain") && !s.shares.includes("domain"));
    // Created by the contract tests.
    for (const x of await api("source.list", {})) if (x.favourite) await api("source.favourite", { source: x.id, on: false });
    await page(2); // reloads the sources
    await sleep(800);
    await page(1);
    await click("#favourites");
    if (!await says("#library", label("library.no_favourites"))) return "an empty list is not explained";
    await click(".cat");
    await fill("input[name=find-sources]", source.name);
    await sleep(300);
    await click(".stable .star", await run(`[...document.querySelectorAll(".sname button.clip")].findIndex(e => e.innerText === ${q(source.name)})`));
    await fill("input[name=find-sources]", "");
    await click("#favourites");
    if (!await until('document.querySelectorAll(".stable .tr").length === 1')) return "not among the favourites";
    await shot("favourites");
    await click(".cat");
    await page(0);
    await click("#views button", 1);
    const menu = async () => {
      const at = await until('1 + [...document.querySelectorAll(".rows-table .tr")].findIndex(e => e.innerText.trim().startsWith("example.com"))');
      await run(`(() => { const e = document.querySelectorAll(".rows-table .tr")[${at - 1}]; const r = e.getBoundingClientRect(); e.dispatchEvent(new MouseEvent("contextmenu", { bubbles: true, cancelable: true, clientX: r.x + 40, clientY: r.y + 10 })) })()`);
      return until('document.querySelector("#menu .mrow .clip")?.innerText');
    };
    if (await menu() !== source.name) return "not first in the menu";
    await shot("menu-favourite");
    await click("#menu .star", 1);
    if (!await until('document.querySelectorAll("#menu .star[aria-pressed=true]").length === 2')) return "not marked from the menu";
    if (!await until('document.activeElement?.matches("#menu .star[aria-pressed=true]")')) return "the focus was lost";
    await run("document.activeElement.click()");
    if (!await until('document.querySelectorAll("#menu .star[aria-pressed=true]").length === 1')) return "still marked";
    const visit = async () => {
      await click("#menu .mrow .mi");
      if (!await says("dialog[open]", "http")) return false;
      await press("page.copy");
      await press("cancel");
      return says("#visit", source.name);
    };
    if (!await visit()) return "the page is not remembered";
    await shot("visit");
    const before = await count();
    await press("visit.add");
    await fill("dialog [name=page]", "javascript:alert(1)");
    if (!await says("dialog[open]", label("result.page_bad"))) return "a bad address is taken";
    await fill("dialog [name=page]", "https://pages.example/report?id=7");
    if (await run('!!document.querySelector("dialog [name=share]")')) return "a share is asked for without a reason";
    await fill("dialog [name=values]", "found.example.org\n198.51.100.7");
    await fill("dialog [name=relation-kind]", "owned_by");
    if (!await until('!!document.querySelector("dialog [name=share]")')) return "no share for an owner";
    await fill("dialog [name=relation-kind]", "related_to");
    await fill("dialog [name=property]", "registrar");
    if (!await until('document.querySelector("dialog button[type=submit]").disabled')) return "half a property is taken";
    await fill("dialog [name=value]", "Example Registrar");
    await fill("dialog [name=quote]", "Seen with found.example.org");
    await until('!document.querySelector("dialog button[type=submit]").disabled');
    await shot("result");
    await click("dialog button[type=submit]");
    if (!await until('!document.querySelector("dialog[open]") && !document.querySelector("#visit")')) return "not saved";
    const after = await count();
    if (after[0] !== before[0] + 2 || after[1] !== before[1] + 2) return [before, after];
    await click(".rows-table .tr", await until('[...document.querySelectorAll(".rows-table .tr")].findIndex(e => e.innerText.includes("found.example.org"))'));
    await click("#tab-evidence");
    if (!await says("#tabpanel", "https://pages.example/report?id=7")) return "the page is not shown as evidence";
    await press("evidence.show_quote");
    if (!await says("#tabpanel pre", "Seen with")) return "the passage is not shown";
    await shot("page-evidence");
    await press("evidence.withdraw_page");
    await until(`document.querySelector(".rows-table") && !document.querySelector(".rows-table").innerText.includes("found.example.org")`);
    const gone = await count();
    if (q(gone) !== q(before)) return ["taken back", before, gone];
    await menu();
    if (!await visit()) return "the page is not remembered again";
    await press("visit.add");
    await click("#nothing");
    if (!await says("#toast", source.name)) return "nothing found is not said";
    const [e] = (await api("entity.search", { text: "example.com" })).filter((x) => x.value === "example.com" || x.display === "example.com");
    const { looks } = await api("entity.get", { entity: e.id });
    if (!looks.some((r) => r.page && r.outcome === "nothing_found")) return looks;
    await press("tool.undo");
    await api("source.favourite", { source: source.id, on: false });
  });

  await step("an address of many is marked, and the user can say no", async () => {
    const { entities: [ip] } = await api("entity.add", { type: "ip", value: "192.0.2.77" });
    await api("property.add", { entity: ip, name: "used_by_many", value: "CDN", confidence: "likely" });
    const marked = async () => (await api("entity.get", { entity: ip })).entity.shared;
    if (!await marked()) return "not marked";
    await press("case.close");
    await openCase("Перевірка");
    const row = await until('1 + [...document.querySelectorAll(".rows-table .tr")].findIndex(e => e.innerText.includes("192.0.2.77"))');
    if (!row) return "not in the table";
    await click(".rows-table .tr", row - 1);
    if (!await says(".rows-table .tr.on", label("shared.tag"))) return "the table does not say so";
    if (!await says("#shared", label("shared.text"))) return "the details do not say so";
    await shot("used-by-many");
    await click("#views button", 0);
    await sleep(700);
    await shot("used-by-many-graph");
    await click("#shared button");
    if (!await until('!document.querySelector("#shared")')) return "still marked";
    if (await marked()) return "the engine still marks it";
  });

  await step("a recipe is made, says what it does, and stops at its limit", async () => {
    const record = {
      name: "Chained", kind: "http", input: { types: ["domain"] }, requests: [{ id: "main", url: `${here}/judge/{{input.value}}` }],
      mapping: [{ each: "$.hosts[*]", value: "$.name", type: "domain", relation: "subdomain" }], limits: { keep_hours: 0 }
    };
    const { row } = await api("source.add", { record });
    await api("source.allow_local", { source: row.id, addresses: [here] });
    await api("source.enable", { source: row.id, on: true });
    await look("uk", "dark");
    await recipes();
    if (!await says("#recipes", "Domain overview")) return "no default recipes";
    await sleep(300);
    await shot("recipes-uk");
    await click("#new-recipe");
    await click("#save");
    if (!await until('document.querySelectorAll("#recipe .err").length >= 2')) return "the flaws are not beside their fields";
    await fill("input[name=name]", "My chain");
    await fill('select[name="steps[0].sources"]', row.id);
    await click("#add-step");
    await run('[...document.querySelectorAll(\'[data-field="steps[1].types"] input[type=checkbox]\')][0].click()');
    await fill('input[name="steps[1].most"]', "2");
    await fill('select[name="steps[1].sources"]', row.id);
    await shot("recipe-edit-uk");
    await run('document.querySelector("#recipe").scrollTo(0, 99999)');
    await shot("recipe-edit-end-uk");
    await click("#save");
    if (!await says("#recipes", "My chain")) return "not saved";
    await look("en", "light");
    await page(0);
    await click("#views button", 1);
    const at = await until('1 + [...document.querySelectorAll(".rows-table .tr")].findIndex(e => e.innerText.trim().startsWith("example.com"))');
    if (!at) return "not in the table";
    const open = async (name) => {
      await run(`(() => { const e = document.querySelectorAll(".rows-table .tr")[${at - 1}]; const r = e.getBoundingClientRect(); e.dispatchEvent(new MouseEvent("contextmenu", { bubbles: true, cancelable: true, clientX: r.x + 40, clientY: r.y + 10 })) })()`);
      await until('!!document.querySelector("#menu")');
      await shot("menu-recipes");
      await click("#menu .mi", await run(`[...document.querySelectorAll("#menu .mi")].findIndex(e => e.innerText.trim() === ${q(name)})`));
      return until('document.querySelectorAll("dialog[open] #steps li").length');
    };
    if (await open("Domain overview") !== 3) return "the default recipe does not show its steps";
    await shot("recipe-default");
    await click("dialog[open] button[type=button]");
    const before = asked.length;
    if (await open("My chain") !== 2) return "the steps are not shown";
    if (asked.length !== before) return "asked before the answer";
    await shot("recipe-run");
    await click("dialog[open] button[type=submit]");
    await click("#act button");
    if (!await says("#jobs .jobrow", label("recipe.done"))) return "it did not finish";
    await shot("recipe-done");
    await click("#jobs button");
    const sent = asked.length - before;
    return sent === 3 || `${sent} requests`;
  });

  await step("a recipe stops when asked to", async () => {
    const record = {
      name: "Slow", kind: "http", input: { types: ["domain"] }, requests: [{ id: "main", url: `${here}/hang/{{input.value}}` }],
      mapping: [{ each: "$.hosts[*]", value: "$.name", type: "domain", relation: "subdomain" }]
    };
    const { row } = await api("source.add", { record });
    await api("source.allow_local", { source: row.id, addresses: [here] });
    await api("source.enable", { source: row.id, on: true });
    const { id } = await api("recipe.add", { recipe: { name: "Slow chain", input: ["domain"], steps: [{ sources: [row.id] }, { sources: [row.id], types: ["domain"], most: 5 }] } });
    const [e] = await api("entity.search", { text: "example.com" });
    await api("recipe.start", { id, entities: [e.id] });
    if (!await says("#act", "Slow chain")) return "it is not shown";
    await shot("recipe-running");
    await click("#stop");
    if (!await until('!document.querySelector("#stop")')) return "it goes on";
    await click("#act button");
    const ok = await says("#jobs .jobrow", label("recipe.stopped"));
    await click("#jobs button");
    return ok || "it does not say so";
  });

  await step("recipes and rules have a history and a trash, and travel as files", async () => {
    const own = {
      recipe: { name: "Mine to keep", input: ["domain"], steps: [{ sources: ["dns"] }, { sources: ["not-here"], types: ["ip"], most: 3 }] },
      rule: { name: { en: "Mine to keep", uk: "Моє правило" }, types: ["domain"], common: { types: ["ip"] }, at_least: 2 }
    };
    for (const [one, open, field, to] of [["recipe", recipes, 'input[name="steps[1].most"]', "uk"], ["rule", rules, 'input[name="at_least"]', "en"]]) {
      const list = `#${one}s`;
      const rows = () => run(`document.querySelectorAll("${list} tbody tr").length`);
      const row = async (name, key) => {
        const ok = await until(`(() => { const r = [...document.querySelectorAll("${list} tbody tr")].find(e => e.querySelector("b").innerText === ${q(name)}); const b = r && [...r.querySelectorAll("button")].find(e => e.innerText.trim() === ${q(label(key))}); b?.click(); return !!b })()`, 4000);
        if (!ok) throw new Error(`no "${label(key)}" beside ${name}`);
        await sleep(250);
      };
      const named = async () => (await api(`${one}.list`)).filter((r) => (r[one].name.en ?? r[one].name) === "Mine to keep");
      await api(`${one}.add`, { [one]: own[one] });
      await look(to, to === "uk" ? "dark" : "light");
      const name = to === "uk" ? own[one].name : own[one].name.en;
      await open();
      if (!await says(list, name)) return "not listed";
      if (one === "recipe" && !await says(list, `not-here ${texts[lang]["recipes.no_source"].replace("{id} ", "")}`)) return "a missing source is not marked";

      for (const value of ["4", "5"]) {
        await row(name, "library.edit");
        await fill(field, value);
        await click("#save");
        if (!await says(list, name)) return "not saved";
      }
      await row(name, "library.edit");
      await press("edit.history");
      if (!await until('document.querySelectorAll("dialog[open] input[type=radio]").length === 3')) return "not three versions";
      await click("dialog[open] input[type=radio]", 2);
      if (!await until('document.querySelectorAll("dialog[open] .revs tbody tr").length === 1')) return "the difference is not shown";
      await shot(`${one}-history-${to}`);
      await click("dialog[open] button[type=submit]");
      const first = one === "recipe" ? "3" : "2";
      if (!await until(`!document.querySelector("dialog[open]") && document.querySelector(${q(field)})?.value === ${q(first)}`)) return "the first version is not back";
      const [{ id, revision }] = await named();
      if (revision !== 4) return `revision ${revision} after going back`;
      await open();

      await press("library.export");
      const all = await until('document.querySelector("dialog[open] textarea")?.value');
      const count = await run('document.querySelectorAll("dialog[open] input[name=export]").length');
      if (all.split("\n---\n").length !== count) return "not all are in the file";
      const at = await run(`[...document.querySelectorAll("dialog[open] .chk")].findIndex(e => e.innerText.trim() === ${q(name)})`);
      for (let i = 0; i < count; i++) if (i !== at) await run(`document.querySelectorAll("dialog[open] input[name=export]")[${i}].click()`);
      const text = await until('(() => { const v = document.querySelector("dialog[open] textarea").value; return !v.includes("\\n---\\n") && v })()');
      await shot(`${one}-export-${to}`);
      await press("close");

      const before = await rows();
      await row(name, "delete");
      if (!await until(`document.querySelectorAll("${list} tbody tr").length === ${before - 1}`)) return "not deleted";
      await click("#trash");
      await shot(`${one}-trash-${to}`);
      await row(name, "library.restore");
      await press(`nav.${one}s`);
      await until(`document.querySelectorAll("${list} tbody tr").length === ${before}`);
      if ((await api(`${one}.history`, { id })).length !== 4) return "it lost its history in the trash";
      await row(name, "delete");
      await click("#trash");
      await row(name, "purge.yes");
      await click("dialog[open] button[type=submit]");
      if (!await until(`document.querySelectorAll("${list} tbody tr").length === 0`)) return "not deleted for good";
      await click(`${list} .head button`);

      await press("library.import");
      await fill("dialog[open] textarea", "# nothing\n");
      await press("shelf.look");
      if (!await says("dialog[open] .err", label("import.empty"))) return "an empty file is not refused in words";
      await fill("dialog[open] textarea", `${text}---\n${text}---\nname: Broken\ncolour: red\n`);
      await press("shelf.look");
      if (!await until('document.querySelectorAll("dialog[open] tbody tr").length === 3')) return "the preview is not complete";
      const ticks = await run('[...document.querySelectorAll("dialog[open] input[name=import-pick]")].map(e => e.disabled ? "no" : e.checked ? "on" : "off").join()');
      if (ticks !== "on,off,no") return `chosen: ${ticks}`;
      if (one === "recipe" && !await run('document.querySelector("dialog[open] tbody").innerText.includes("not-here")')) return "the preview does not name the missing source";
      await shot(`${one}-import-${to}`);
      await click("dialog[open] button[type=submit]");
      if (!await says(list, name)) return "not imported";
      const back = await named();
      if (back.length !== 1) return `${back.length} imported`;
      await api(`${one}.delete`, { id: back[0].id });
    }
    await look("en", "light");
    return true;
  });

  await step("looking again shows what changed, and a source that is down changes nothing", async () => {
    const record = {
      name: "Moving register", kind: "http", input: { types: ["domain"] }, requests: [{ id: "main", url: `${here}/moves/{{input.value}}` }],
      mapping: [{ each: "$.hosts[*]", value: "$", type: "domain", relation: "subdomain" }, { each: "$", value: "$.registrar", property: "registrar" }, { each: "$", value: "$.entry", property: "official_entry" }]
    };
    const { row } = await api("source.add", { record });
    await api("source.allow_local", { source: row.id, addresses: [here] });
    await api("source.enable", { source: row.id, on: true });
    const { entities: [entity] } = await api("entity.add", { type: "domain", value: "moves.example" });
    const { job } = await api("run.start", { source: row.id, entity }).then(([id]) => api("job.wait", { job: id }));
    if (!job) return "the first lookup did not start";
    // Added directly through the engine. The keys page reloads the sources.
    await page(2);
    await page(0);
    await menuOf("moves.example");
    await key("Escape", "Escape");
    await click(".rows-table .tr", await until('[...document.querySelectorAll(".rows-table .tr")].findIndex(e => e.innerText.trim().startsWith("moves.example")) + 1') - 1);
    await click("#changes-open");
    const box = `[data-source=${q(row.id)}]`;
    const words = async (sel) => run(`document.querySelector(${q(sel)})?.innerText ?? ""`);
    if (!await until(`!!document.querySelector(${q(box)})`)) return "the source is not named";
    if (await run('!!document.querySelector("[data-change]")')) return "one lookup is compared with nothing";
    await shot("changes-once");
    moves = { hosts: ["mail.moves.example", "fresh.moves.example"], registrar: "Two Names Ltd", entry: "https://register.example/entry/7" };
    await press("changes.again");
    if (!await says(`${box} [data-change=new]`, "fresh.moves.example")) return ["the new one is not shown", await words("#info")];
    if (!await says(`${box} [data-change=gone]`, "old.moves.example")) return "the lost one is not shown";
    const other = await words(`${box} [data-change=changed]`);
    if (!other.includes("One Names Ltd") || !other.includes("Two Names Ltd")) return other;
    await shot("changes-en");
    moves = null;
    await press("changes.again");
    if (!await says(box, label("outcome.could_not_check"))) return "that it failed is not said";
    await look("uk", "dark");
    await page(0);
    if (!await until(`document.querySelectorAll(${q(`${box} [data-change=gone] .lrow`)}).length === 1`)) return "what a source that is down does not name is taken as gone";
    await shot("changes-failed-uk");
    await look("en", "light");
    await page(0);
    await click("#views button", 0);
    await click("#act button");
    await click("#all-lookups");
    await fill("#info [name=outcome]", "could_not_check");
    if (!await says("#lookups", "Moving register")) return "the failed lookup is not in the list";
    if (await run('!!document.querySelector("#lookups .tag.ok")')) return "the list is not narrowed down";
    await shot("lookups-failed");
    await fill("#info [name=outcome]", "");
    if (!await until('!!document.querySelector("#lookups .tag.ok")')) return "the list does not show all again";
    const shownLookups = () => run('document.querySelectorAll("#lookups > li").length');
    const some = await shownLookups();
    if (await run('!!document.querySelector("#more-lookups")')) {
      await click("#more-lookups");
      if (!await until(`document.querySelectorAll("#lookups > li").length > ${some}`)) return "earlier lookups are not shown";
    }
    await click(`#lookups li .lrow`);
    await click("[data-open=official_entry]");
    if (!await says("dialog[open]", "https://register.example/entry/7")) return "the official entry cannot be opened";
    await shot("open-entry");
    await press("cancel");
    const rows = await api("entity.search", { text: "moves" });
    await api("entity.delete", { entities: rows.map((e) => e.id) });
    return rows.length === 4 || rows;
  });

  const noDialog = () => until('!document.querySelector("dialog[open]")');
  const mainOff = () => run('document.querySelector("dialog[open] button[type=submit], #start button[type=submit]").disabled');
  await step("a page is kept as it was seen, and an altered one is named", async () => {
    const hostile = "<img src=x onerror=\"window.__hit = 1\"><script>window.__hit = 1</script>";
    await look("en", "light");
    await page(0);
    await click("#views button", 1);
    const { entities: [entity] } = await api("entity.add", { type: "domain", value: "kept.example" });
    await page(3);
    await page(0);
    await press("case.close");
    await openCase("Перевірка");
    await until('!!document.querySelector("#work")');
    await click("#views button", 1);
    const select = async () => click(".rows-table .tr", await until('[...document.querySelectorAll(".rows-table .tr")].findIndex(e => e.innerText.trim().startsWith("kept.example")) + 1') - 1);
    await select();
    await click("#tab-evidence");
    await click("#capture-add");
    await fill("dialog [name=page]", "file:///c:/secret.txt");
    if (!await says("dialog[open]", label("result.page_bad"))) return "an address that is no web page is taken";
    await fill("dialog [name=page]", "https://kept.example/report");
    if (!await mainOff()) return "nothing at all can be saved";
    // Pasted screenshot.
    const paste = (type) => run(`(async () => { const c = new OffscreenCanvas(900, 1400); const x = c.getContext("2d"); x.fillStyle = "#eef3f6"; x.fillRect(0, 0, 900, 1400); x.fillStyle = "#223"; x.font = "44px sans-serif"; x.fillText("Harbour report", 60, 110); x.fillRect(60, 160, 500, 6); const d = new DataTransfer(); d.items.add(new File([await c.convertToBlob({ type: "image/png" })], "image.png", { type: ${q(type)} })); document.querySelector("dialog").dispatchEvent(new ClipboardEvent("paste", { clipboardData: d, bubbles: true, cancelable: true })); })()`);
    await paste("image/gif");
    if (!await says("dialog[open]", label("capture.bad_picture"))) return "another format is taken";
    await paste("image/png");
    if (!await until('!!document.querySelector("dialog img.seen")?.naturalWidth')) return "the pasted picture is not shown";
    await fill("dialog [name=title]", `Harbour ${hostile}`);
    await fill("dialog [name=text]", `Owner: Kept Ltd\n${hostile}`);
    await shot("capture-new");
    await click("dialog button[type=submit]");
    await noDialog();
    if (!await says("#captures", "Harbour <img")) return "it is not listed";
    await shot("captures");
    await click("#captures .lrow button");
    if (!await says("#capture-state", label("capture.unchanged"))) return "that it is unchanged is not said";
    if (!await until('document.querySelector("dialog img.seen")?.naturalWidth === 900')) return "the picture is not shown";
    if (!await says("dialog .seen-text", "Owner: Kept Ltd")) return "the text is not shown";
    if (await run('!!window.__hit || document.querySelectorAll("dialog script, dialog img").length !== 1')) return "what came with the page is alive";
    await shot("capture-seen");
    await press("close");
    const { captures } = await api("entity.get", { entity });
    if (captures.length !== 1 || captures[0].hash.length !== 64) return captures;
    // Tampered export.
    const text = await api("case.export", { notes: true, replies: true, captures: true });
    if (!text.includes("Owner: Kept Ltd")) return "it is not in the exported case";
    await press("case.close");
    await api("case.import", { name: "Altered", password: null, text: text.replace("Owner: Kept Ltd", "Owner: Else Ltd") });
    await api("case.close");
    await look("uk", "dark");
    await page(0);
    await openCase("Altered");
    await until('!!document.querySelector("#work")');
    await click("#views button", 1);
    await select();
    await click("#tab-evidence");
    await click("#captures .lrow button");
    if (!await says("#capture-state", label("capture.altered"))) return "the change is not named";
    await shot("capture-altered-uk");
    await press("close");
    await press("case.close");
    await api("case.delete", { name: "Altered" });
    await look("en", "light");
    await page(0);
    await openCase("Перевірка");
    await until('!!document.querySelector("#work")');
    await api("entity.delete", { entities: [entity] });
    await press("case.close");
    await openCase("Перевірка");
    return await until('!!document.querySelector("#work")');
  });
  await step("a browser hands over a page, and the user says what it is about", async () => {
    const hostile = "<img src=x onerror=\"window.__hit = 1\">";
    const said = (more) => ({ protocol: 1, said: { op: "page", page: "https://www.handed.example/about?x=1", title: `Handed ${hostile}`, picture: tile.toString("base64"), text: `Owner: Handed Ltd\n${hostile}`, selected: false, ...more } });
    const reply = (message, how) => window.fromBrowser(message, how)?.reply ?? null;
    const hello = { protocol: 1, said: { op: "hello" } };
    // Accepted origin and the answer.
    if (reply(hello) !== "ready") return ["it does not hear the browser", reply(hello)];
    if (reply(hello, { origin: "chrome-extension://aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa/" }) !== null) return "another add-on gets an answer";
    if (reply({ ...hello, protocol: 2 }) !== "other_version") return "another version is not named";
    if (reply(said({ page: "file:///c:/secret.txt" })) !== "refused") return "an address that is no web page is taken";
    if (reply(said({ picture: "AAAA" })) !== "refused") return "a picture that is none is taken";
    if (reply({ protocol: 1, said: { op: "case.list" } }) !== "refused") return "a browser can ask for more than it may";
    const nobody = mkdtempSync(path.join(os.tmpdir(), "osint-nobody-"));
    const alone = reply(hello, { cases: nobody });
    rmSync(nobody, { recursive: true, force: true });
    if (alone !== "closed") return ["an app that is not open is not named", alone];
    if (await run('!!document.querySelector("#inbox")')) return "something waits that should not";
    // Without a match nothing may be preselected.
    await look("en", "light");
    await page(0);
    if (reply(said({ page: "https://nobody.example/" })) !== "waiting") return "a page without a match is not taken";
    await press("inbox.open");
    if (!await until('document.querySelector("dialog select[name=entity]")?.value === ""')) return "something looks chosen that is not";
    if (!await mainOff()) return "it can be saved about nothing";
    await fill("dialog select[name=entity]", await run('document.querySelectorAll("dialog select[name=entity] option")[1].value'));
    if (!await until('!document.querySelector("dialog button[type=submit]").disabled')) return "the first of the list cannot be chosen";
    await press("inbox.later");
    await noDialog();
    await click("#inbox .quiet");
    await click("dialog button[type=submit]");
    if (!await until('!document.querySelector("#inbox")')) return "it cannot be discarded";
    // Existing entity.
    const { entities: [entity] } = await api("entity.add", { type: "domain", value: "handed.example" });
    await press("case.close");
    await openCase("Перевірка");
    await until('!!document.querySelector("#work")');
    if (reply(said()) !== "waiting") return "the page is not taken";
    if (!await says("#inbox", "Handed <img")) return "nobody is told that a page waits";
    await shot("inbox-strip");
    await press("inbox.open");
    if (!await until('document.querySelector("dialog img.seen")?.naturalWidth === 256')) return "its picture is not shown";
    if (!await says("dialog .seen-text", "Owner: Handed Ltd")) return "its text is not shown";
    await until('document.querySelectorAll("dialog select[name=entity] option").length > 0');
    if (await run('document.querySelector("dialog select[name=entity]").value') !== String(entity)) return "the site in the case is not suggested";
    await shot("inbox-known");
    await click("dialog button[type=submit]");
    await noDialog();
    if (!await until('!document.querySelector("#inbox")')) return "it still waits";
    const kept = (await api("entity.get", { entity })).captures;
    if (kept.length !== 1 || kept[0].way !== "browser" || kept[0].hash.length !== 64) return kept;
    // New entity from the selected text, in Ukrainian.
    await look("uk", "dark");
    await page(0);
    if (reply(said({ text: "owner@handed.example", selected: true, picture: null })) !== "waiting") return "a selected part is not taken";
    if (reply(said({ title: "" })) !== "waiting") return "a second page is not taken";
    if (!await says("#inbox", texts.uk["inbox.waiting"].few.replace("{count}", "2"))) return ["how many wait is not said", await run('document.querySelector("#inbox")?.innerText')];
    await press("inbox.open");
    await until('!!document.querySelector("dialog input[name=which]")');
    await click("dialog input[name=which]", 1);
    if (!await until('document.querySelector("dialog textarea[name=values]")?.value === "owner@handed.example"')) return "the selected words are not suggested";
    if (!await until('!document.querySelector("dialog button[type=submit]").disabled')) return "it cannot be saved as something new";
    await shot("inbox-new-uk");
    await click("dialog button[type=submit]");
    await noDialog();
    const [mail] = await api("entity.search", { text: "owner@handed.example" });
    if (mail?.type !== "email" || (await api("entity.get", { entity: mail.id })).captures.length !== 1) return ["the new entity has no page", mail];
    // Waiting pages would be lost, so closing asks.
    if (!window.askToClose()) return "the window could not be asked to close";
    if (!await says("dialog[open]", label("inbox.close_title"))) return "closing does not ask";
    await shot("inbox-closing-uk");
    await press("inbox.stay");
    await noDialog();
    await click("#inbox .quiet");
    await click("dialog button[type=submit]");
    if (!await until('!document.querySelector("#inbox")')) return "it cannot be discarded";
    if ((await api("inbox.list")).length) return "it is gone only from the screen";
    if (await run("!!window.__hit")) return "what came with the page is alive";
    // Registration is opt-in. The test instance writes the manifest to its own folder.
    for (const [to, theme] of [["uk", "dark"], ["en", "light"]]) {
      await look(to, theme);
      if (await run('document.querySelector("#browsers input[name=chrome]").checked')) return "a browser is connected without being asked";
      await click("#browsers input[name=chrome]");
      if (!await until('document.querySelector("#browsers input[name=chrome]").checked && !!document.querySelector("#copy-addon")')) return "it is not connected";
      if (!await run('/^[A-Z]:/.test(document.querySelector("#browsers .mono.wrap").innerText)')) return "the folder is written so that a browser cannot open it";
      await run('document.querySelector("#browsers").scrollIntoView()');
      await shot(`browsers-${to}`);
      await click("#browsers input[name=chrome]");
      if (!await until('!document.querySelector("#browsers input[name=chrome]").checked')) return "it cannot be disconnected";
    }
    await page(0);
    await api("entity.delete", { entities: [entity, mail.id] });
    await press("case.close");
    await openCase("Перевірка");
    return await until('!!document.querySelector("#work")');
  });
  await step("a case says what it is for and when to look at it again", async () => {
    await look("en", "light");
    await page(0);
    await click("#case .nav");
    await fill("textarea[name=case-purpose]", "Who runs the harbour site?");
    await fill("textarea[name=case-scope]", "Families of the staff");
    await fill("input[name=case-review]", "2026-01-31");
    await shot("case-details");
    await click("dialog[open] button[type=submit]");
    await noDialog();
    const { details } = await api("case.info");
    if (details.purpose !== "Who runs the harbour site?" || details.review !== Date.UTC(2026, 0, 31)) return details;
    if (!await says("#case", label("case.due"))) return "it does not say that the day has come";
    await shot("case-due");
  });
  await step("a password is set, asked for, changed and removed", async () => {
    const [first, second] = ["correct horse battery", "Портова вулиця, сім"];
    await press("case.close");
    await fill("input[name=case-name]", "Quay");
    await click("input[name=with-password]");
    await fill("input[name=new-password]", first);
    await fill("input[name=new-password-again]", "correct house");
    if (!await mainOff()) return "two different passwords were taken";
    await shot("case-new-password");
    await fill("input[name=new-password-again]", first);
    await click("#start button[type=submit]");
    await until('!!document.querySelector("#work")');
    if (!(await api("case.info")).protected) return "the case has no password";
    await press("case.close");
    await openCase("Quay");
    await until('!!document.querySelector("input[name=password]")');
    await shot("case-locked");
    await fill("input[name=password]", second);
    await click("dialog[open] button[type=submit]");
    if (!await says("dialog[open] .err", label("error.wrong_password"))) return "a wrong password is not explained";
    await shot("case-wrong-password");
    await fill("input[name=password]", first);
    await click("dialog[open] button[type=submit]");
    await noDialog();
    await until('!!document.querySelector("#work")');
    await click("#case .nav");
    await shot("case-protected");
    await press("password.change");
    await fill("input[name=old-password]", first);
    await fill("input[name=new-password]", second);
    await fill("input[name=new-password-again]", second);
    await shot("case-change-password");
    await click("dialog[open] button[type=submit]");
    await noDialog();
    await press("case.close");
    await openCase("Quay");
    await fill("input[name=password]", first);
    await click("dialog[open] button[type=submit]");
    if (!await says("dialog[open] .err", label("error.wrong_password"))) return "the old password still works";
    await fill("input[name=password]", second);
    await click("dialog[open] button[type=submit]");
    await noDialog();
    await until('!!document.querySelector("#work")');
    await click("#case .nav");
    await press("password.remove");
    await fill("input[name=old-password]", second);
    await click("dialog[open] button[type=submit]");
    await noDialog();
    return (await api("case.info")).protected === false || "it still has a password";
  });
  /** Sets the files of a file input. */
  const give = async (sel, name, bytes) => {
    if (!await until(`!!document.querySelector(${q(sel)})`)) throw new Error(`no field ${sel}`);
    await run(`(() => { const e = document.querySelector(${q(sel)}); const d = new DataTransfer(); d.items.add(new File([Uint8Array.from(atob(${q(Buffer.from(bytes).toString("base64"))}), c => c.charCodeAt(0))], ${q(name)})); e.files = d.files; e.dispatchEvent(new Event("change", { bubbles: true })); })()`);
    await sleep(200);
  };
  await step("a case goes out as a file and comes in as a new one", async () => {
    // Intercept downloads, to leave nothing in the real download folder.
    await run('window.__out = []; URL.createObjectURL = (b) => { window.__blob = b; return "blob:none"; }; HTMLAnchorElement.prototype.click = function () { window.__out.push([this.download, window.__blob]); };');
    const taken = (n) => until(`window.__out[${n}] && window.__out[${n}][1].text().then(text => ({ name: window.__out[${n}][0], text }))`);
    await press("case.close");
    await openCase("Перевірка");
    await until('!!document.querySelector("#work")');
    await sleep(400);
    const before = await count();
    if (before[0] < 10 || before[1] < 5) return "there is too little to move";
    await press("tool.export");
    await shot("case-export");
    await press("export.file");
    await noDialog();
    const whole = await taken(0);
    const name = (await api("case.info")).name;
    if (whole.name !== `${name}.json` || JSON.parse(whole.text).format !== "osint-graph-case") return whole.name;
    await press("tool.export");
    await click("input[name=export-what][value=links]");
    await shot("case-export-table");
    await press("export.file");
    await noDialog();
    const table = await taken(1);
    if (!table.name.endsWith(".csv") || !table.text.startsWith('"from_type","from"')) return table.name + table.text.slice(0, 60);
    for (const [n, theme] of [[2, "light"], [3, "dark"]]) {
      await look(n === 2 ? "en" : "uk", theme);
      await page(0);
      await click("#views button", 0);
      if (!await until('!!document.querySelector(".graph canvas")')) return "the graph is not drawn";
      await sleep(700);
      await press("tool.export");
      await click("input[name=export-what][value=picture]");
      await shot(`export-picture-${theme}`);
      await press("export.file");
      await noDialog();
      const png = await until(`window.__out[${n}] && window.__out[${n}][1].arrayBuffer().then(async b => { const i = await createImageBitmap(window.__out[${n}][1]); const u = new Uint8Array(b); let s = ""; for (let k = 0; k < u.length; k += 9000) s += String.fromCharCode(...u.subarray(k, k + 9000)); return { name: window.__out[${n}][0], w: i.width, h: i.height, data: btoa(s) }; })`);
      const bytes = Buffer.from(png.data, "base64");
      if (shots) writeFileSync(path.join(shots, `picture-${theme}.png`), bytes);
      if (!png.name.endsWith(".png") || bytes.readUInt32BE(0) !== 0x89504e47 || png.w < 800 || png.h < 300) return [png.name, png.w, png.h, "is no good picture"];
    }
    await press("tool.export");
    await click("input[name=export-what][value=graphml]");
    await shot("export-graphml");
    await press("export.file");
    await noDialog();
    const graph = await taken(4);
    if (!graph.name.endsWith(".graphml") || (graph.text.match(/<node /g) ?? []).length !== before[0]) return [graph.name, graph.text.slice(0, 200)];
    await look("en", "light");
    await page(0);
    await press("case.close");
    await press("start.import");
    await give("input[name=case-file]", `${name}.json`, "{}");
    await click("dialog[open] button[type=submit]");
    if (!await says("dialog[open] .err", label("error.bad_export"))) return "a file that is no case is not explained";
    await give("input[name=case-file]", `${name}.json`, whole.text);
    await click("dialog[open] button[type=submit]");
    if (!await says("dialog[open] .err", label("error.already_exists"))) return "a name that is taken is not explained";
    await shot("case-import");
    await fill("input[name=import-name]", "Copy");
    await click("dialog[open] button[type=submit]");
    await noDialog();
    await until('!!document.querySelector("#work")');
    await sleep(600);
    await shot("case-imported");
    const [info, after] = [await api("case.info"), await count()];
    return (info.name === "Copy" && q(after) === q(before)) || { before, after };
  });
  await step("a report shows its evidence, and who is left out of it is not in the file", async () => {
    const hostile = "<img src=x onerror=\"window.__hit = 1\"><script>window.__hit = 1</script>";
    const paper = (sel, what = "innerText") => run(`[...(document.querySelector("#paper")?.shadowRoot?.querySelectorAll(${q(sel)}) ?? [])].map(e => e.${what})`);
    const papered = (text) => until(`document.querySelector("#paper")?.shadowRoot?.textContent.includes(${q(text)})`);
    const attached = (n) => run(`document.querySelectorAll("#conclusions .concl")[${n - 1}].querySelectorAll(".tag .clip").length`);
    /** Attaches the first search result for each of these words. */
    const attach = async (n, ...words) => {
      await click(`#attach-${n}`);
      for (const [name, group] of words) {
        await fill("dialog input[name=evidence]", name);
        const box = `[...document.querySelectorAll("dialog .picks fieldset")].find(f => f.querySelector("legend").innerText === ${q(label(group))})?.querySelector("input")`;
        if (!await until(`!!${box}`)) throw new Error(`${name} cannot be attached`);
        await run(`${box}.click()`);
      }
      await shot(`report-attach-${n}`);
      await click("#attach");
      await noDialog();
    };
    await look("en", "light");
    await page(0);
    // Person with a captured page.
    const person = "Olena Skrytna";
    const add = async (type, value) => (await api("entity.add", { type, value })).entities[0];
    const [site, who, place] = [await add("domain", "goods.example"), await add("person", person), await add("location", "51.92, 4.48")];
    const mail = await add("email", "olena.skrytna@goods.example");
    await api("property.add", { entity: who, name: "birth_date", value: "1979-04-17" });
    for (const [from, to, relation] of [[site, who, "owned_by"], [who, mail, "uses"], [site, place, "located_in"]]) await api("link.add", { from, to, relation, confidence: "likely" });
    await press("case.close");
    await openCase("Copy");
    await until('!!document.querySelector("#work")');
    const message = { protocol: 1, said: { op: "page", page: "https://www.goods.example/about", title: `About us ${hostile}`, picture: tile.toString("base64"), text: `Owner: ${person}`, selected: false } };
    if (window.fromBrowser(message)?.reply !== "waiting") return "the page is not taken";
    await press("inbox.open");
    await until(`document.querySelector("dialog select[name=entity]")?.value === ${q(String(site))}`);
    await click("dialog button[type=submit]");
    await noDialog();
    // Write a report.
    await press("tool.report");
    if (!await until('!!document.querySelector("#report-write")')) return "the report does not open";
    await fill("#conclusions [name=title]", `Harbour goods ${hostile}`);
    await fill("#conclusions [name=summary]", `${person} very likely runs the site goods.example. Nobody else was found.`);
    await fill("#conclusions [name=conclusion-1]", "The site goods.example belongs to one person.");
    await fill("#conclusions [name=odds-1]", "highly_likely");
    await fill("#conclusions [name=basis-1]", "moderate");
    await fill("#conclusions [name=why-1]", "The site says so itself");
    await attach(1, ["About us", "report.pick_captures"], [person, "report.pick_entities"], ["goods.example", "report.pick_links"], ["Myhosts", "report.pick_runs"]);
    if (await attached(1) !== 4) return ["not everything is attached", await attached(1)];
    await click("#add-conclusion");
    await fill("#conclusions [name=conclusion-2]", "The owner has no other sites.");
    await fill("#conclusions [name=open]", "Who paid for the site before 2024.");
    await click("#conclusions [name=report-map]");
    await fill("#conclusions [name=report-graph]", "1");
    await run('document.querySelector("#report-step").scrollTo(0, 0)');
    await shot("report-write-en");
    await run('document.querySelector("#conclusions .concl").scrollIntoView()');
    await shot("report-conclusions-en");
    // Leaving asks because of unsaved changes.
    await press("report.back");
    if (!await says("dialog[open]", label("unsaved.title"))) return "leaving loses the report without a word";
    await press("unsaved.stay");
    await noDialog();
    await click("#save-report");
    if (!await until('!document.querySelector("#conclusions > .head .tag")')) return "it is not saved";
    // Full report.
    await click("#step-read");
    if (!await papered("About us <img")) return "the page is not in the report";
    if (!(await paper(".answer"))[0]?.includes(person)) return "the summary is not as it was written";
    const lacks = await paper(".says");
    if (lacks.length !== 2 || lacks[0].includes(label("paper.nothing")) || !lacks[1].includes(label("paper.nothing"))) return ["what is not supported is not marked", lacks];
    if (!await says("#report-notes", texts.en["report.weak"].one.split(".")[0].replace("{count}", "1"))) return "the writer is not told what is not supported";
    if ((await paper("figure > svg")).length !== 2) return ["a picture is missing", (await paper("figure > svg")).length];
    const outcomes = (await paper("section:not(.exhibit) table")).join("\n");
    for (const o of ["found", "could_not_check"]) if (!outcomes.includes(label(`outcome.${o}`))) return `no lookup is listed as "${o}"`;
    await shot("report-read-en");
    for (const [n, sel] of [[1, "figure"], [2, ".pins"], [3, ".exhibit"]]) {
      await run(`document.querySelector("#paper").shadowRoot.querySelector(${q(sel)}).scrollIntoView()`);
      await shot(`report-read-en-${n}`);
    }
    await run('document.querySelector("#paper").shadowRoot.querySelector(".beside a").dispatchEvent(new MouseEvent("click", { bubbles: true, composed: true, cancelable: true }))');
    if ((await paper(".found")).length !== 1) return "a number does not lead to its evidence";
    // People hidden, with one screenshot.
    await look("uk", "dark");
    await page(0);
    await press("tool.report");
    if (!await until(`document.querySelector("#conclusions [name=why-1]")?.value === "The site says so itself"`)) return "the saved report is not there again";
    await fill("#conclusions [name=report-language]", "uk");
    await click("#step-people");
    if (!await says("#report-people table", person)) return "the person is not listed";
    await shot("report-people-uk");
    await click("#hide-all");
    if (!await until('document.querySelector("#hide-all")?.disabled')) return "something personal is still in it";
    if (!await says("#report-people .note", label("report.summary"))) return "nobody says that the own text names somebody";
    await click("#report-people fieldset input[type=checkbox]");
    await shot("report-people-out-uk");
    await click("#step-read");
    if (!await papered("■■■")) return "the name is not black in the summary";
    await run('document.querySelector("#report-step").scrollTo(0, 0)');
    await shot("report-read-uk");
    await run('document.querySelector("#paper").shadowRoot.querySelector(".exhibit").scrollIntoView()');
    await shot("report-evidence-uk");
    await run('window.__out = []; URL.createObjectURL = (b) => { window.__blob = b; return "blob:none"; }; HTMLAnchorElement.prototype.click = function () { window.__out.push([this.download, window.__blob]); };');
    await click("#save-file");
    const saved = await until("window.__out[0] && window.__out[0][1].text().then(text => ({ name: window.__out[0][0], text }))");
    if (!saved?.name.endsWith(".html")) return ["the file is not saved", saved?.name];
    if (shots) writeFileSync(path.join(shots, "report.html"), saved.text);
    // Map coordinates, picture data and hashes can contain any digits.
    const readable = saved.text.replace(/ d="[^"]*"|data:image\/png;base64,[\w+/=]*|\b[\da-f]{64}\b/g, "");
    for (const word of ["Olena", "Skrytna", "olena.", "1979", "<script", "<img src=x"]) {
      const at = readable.indexOf(word);
      if (at >= 0) return [`"${word}" is in the file`, readable.slice(Math.max(0, at - 40), at + 40)];
    }
    for (const word of ["■■■", "goods.example", "SHA-256", "data:image/png", "default-src 'none'", label("paper.checked"), label("paper.nothing")]) if (!saved.text.includes(word)) return `"${word}" is not in the file`;
    if (/(?:src|href)="(?!data:|#)/.test(saved.text)) return "the file points to something outside";
    if (await run("!!window.__hit")) return "what came with the page is alive";
    await key("KeyS", "s", 2, 83);
    if (!await until('!document.querySelector("#conclusions > .head .tag")')) return "Ctrl S does not save";
    await shot("report-saved-uk");
    await press("report.back");
    if (!await until('!!document.querySelector("#work")')) return "there is no way back";
    const left = await api("report.get");
    if (!left.hidden.includes(who) || !left.hidden.includes(mail)) return ["who is left out is not remembered", left.hidden];
    await api("report.save", { report: { ...left, title: "", summary: "", open: "", conclusions: [], hidden: [], hidden_facts: [], pictures: [] } });
    await api("entity.delete", { entities: [site, who, place, mail] });
    await press("case.close");
    await openCase("Copy");
    return await until('!!document.querySelector("#work")');
  });
  await step("a graph of Maltego comes in as it was drawn, marked as imported", async () => {
    const file = (name) => path.join(import.meta.dirname, "..", "fixtures", "graphs", name);
    const drop = async (...files) => { for (const type of ["dragEnter", "dragOver", "drop"]) await send("Input.dispatchDragEvent", { type, x: 640, y: 400, data: { items: [], files, dragOperationsMask: 1 } }); };
    await look("uk", "light");
    await page(0);
    await toMain();
    const before = await count();
    const names = await tabs();
    await drop(file("newer.mtgl"), file("case.mtgx"));
    if (!await says("#graph-trouble", label("graph_in.trouble.index"))) return "the newer format is not explained";
    await shot("graph-in-newer-uk");
    await press("files.skip");
    if (!await says("#graph-facts", "phone text")) return "the value that does not fit is not named";
    await shot("graph-in-uk");
    if (q(await count()) !== q(before)) return "reading alone saved something";
    await click("dialog[open] button[type=submit]");
    await noDialog();
    await sleep(900);
    if (await chosen() !== "case") return `the new graph is not shown: ${await chosen()}`;
    await shot("graph-in-added-uk");
    const [link] = (await api("link.list", {})).filter((l) => l.relation === "To IP Address [DNS]");
    if (!link) return "the links are missing";
    const claims = await api("link.claims", { link: link.id });
    if (!claims.every((c) => c.imported && !c.has_reply && c.confidence === "possible")) return claims;
    await key("KeyK", "k", 2, 75);
    await fill("dialog[open] input[name=command]", "Example CMS");
    await sleep(400);
    await key("Enter", "Enter", 0, 13);
    await click("#tab-evidence");
    if (!await says("#tabpanel", label("evidence.imported"))) return "nothing says that it was imported";
    await shot("graph-in-evidence");
    await toMain();
    await shot("graph-in-main");
    await key("KeyZ", "z", 2, 90);
    await sleep(600);
    return q(await count()) === q(before) && q(await tabs()) === q(names) || "one undo does not take the graph back";
  });
  await step("a dropped file shows what it says, and only what is picked is kept", async () => {
    const file = (name) => path.join(import.meta.dirname, "..", "fixtures", "files", name);
    const drag = async (type, files) => send("Input.dispatchDragEvent", { type, x: 640, y: 400, data: { items: [], files, dragOperationsMask: 1 } });
    const drop = async (...files) => { for (const type of ["dragEnter", "dragOver"]) await drag(type, files); };
    const tick = (text) => run(`(() => { const e = [...document.querySelectorAll(".factlist .opt")].find(e => e.innerText.includes(${q(text)})); e?.querySelector("input").click(); return !!e })()`);
    await look("uk", "light");
    await page(0);
    const before = await count();
    const photo = file("photo.jpg");
    await drop(photo);
    if (!await says("#drop", label("files.drop"))) return "nothing says that a file can be dropped";
    await shot("file-over-uk");
    await drag("drop", [photo]);
    if (!await says("#facts", "Example One")) return "the photo was not read";
    await shot("file-photo-uk");
    if (q(await count()) !== q(before)) return "reading alone saved something";
    if (!await tick("Борис Приклад")) return "the owner is not offered";
    await click("dialog[open] button[type=submit]");
    await noDialog();
    await sleep(900);
    await shot("file-added-uk");
    const [found] = await api("entity.search", { text: "photo.jpg", limit: 1 });
    const { claims, links } = await api("entity.get", { entity: found.id });
    if (found.display !== "photo.jpg" || links.length !== 2) return { found, links };
    const camera = claims.find((c) => c.property === "camera");
    if (camera?.confidence !== "possible" || claims.find((c) => c.property === "file_name")?.confidence !== "confirmed") return claims;
    await click("#views button", 2);
    await sleep(900);
    await shot("file-map-uk");
    await click("#views button", 0);
    await key("KeyZ", "z", 2, 90);
    await sleep(400);
    if (q(await count()) !== q(before)) return "one undo does not take the file back";

    await look("en", "dark");
    const several = [file("report.docx"), file("protected.pdf"), file("plain.jpg")];
    await drop(...several);
    await drag("drop", several);
    if (!await says("#facts", "Clara Example")) return "the document was not read";
    await shot("file-document");
    await press("files.skip");
    if (!await says("#facts", label("files.note.protected"))) return "the second file does not say that it is protected";
    await press("files.skip");
    if (!await says("#no-facts", label("files.normal"))) return "a file without details is not explained";
    await shot("file-plain");
    await press("cancel");
    await noDialog();
    // Dropped files must not replace the app, even where they can't be imported.
    await page(1);
    await run('dispatchEvent(new KeyboardEvent("keydown", { code: "KeyK", key: "k", ctrlKey: true, bubbles: true }))');
    await drop(photo);
    await drag("drop", [photo]);
    await sleep(400);
    if (!await run('!!document.querySelector("#top") && !document.querySelector("#facts")')) return "a file got in or replaced the app";
    await key("Escape", "Escape", 0, 27);
    await page(0);
    return true;
  });
  await step("a table is shown before its rows are added", async () => {
    const before = await count();
    const text = "Site;Owner;Seen;Leads to\nharbour.example;\u0406\u0432\u0430\u043d;2026;192.0.2.77\nquay.example;=1+1;2025;192.0.2.77\n;nobody;;\n300.1.1.1/99;x;;\n";
    // CSV as saved by Excel with a Ukrainian locale.
    const old = Uint8Array.from([...text].map((c) => ({ "\u0406": 0xb2, "\u0432": 0xe2, "\u0430": 0xe0, "\u043d": 0xed })[c] ?? c.charCodeAt(0)));
    await look("uk", "light");
    await page(0);
    await press("tool.import");
    await shot("table-import-start");
    await give("input[name=table-file]", "sites.csv", old);
    if (!await says("dialog[open] .sheet", "\u0406\u0432\u0430\u043d")) return "the old encoding is not read";
    await fill(".sheet th:nth-child(4) select", "to_value");
    await fill("input[name=table-tag]", "sites");
    await fill("input[name=table-relation]", "resolves_to");
    if (!await until(`document.querySelector("dialog[open] section").innerText.includes("1 \u0437\u0432")||document.querySelector("dialog[open] section").innerText.includes("2 \u0437\u0432")`)) return "the links are not counted";
    await sleep(400);
    await shot("table-import-uk");
    await click("dialog[open] button[type=submit]");
    await noDialog();
    await sleep(500);
    await shot("table-imported");
    const after = await count();
    const site = (await api("entity.search", { text: "harbour.example", limit: 1 }))[0];
    const { claims, tags } = await api("entity.get", { entity: site.id });
    if (!claims.some((c) => c.value === "\u0406\u0432\u0430\u043d") || tags[0] !== "sites") return { claims, tags };
    await key("KeyZ", "z", 2, 90);
    await sleep(400);
    if (q(await count()) !== q(before)) return "one undo does not take the table back";
    await look("en", "dark");
    await page(0);
    await press("tool.import");
    await fill("textarea[name=table-text]", "a.example\tb.example\n");
    await click("dialog[open] button[type=submit]");
    await until('!!document.querySelector(".sheet")');
    await fill(".sheet th:nth-child(1) select", "skip");
    await shot("table-import-no-value");
    if (!await mainOff()) return "a table without a value can be added";
    await press("cancel");
    await click("#case .nav");
    await press("case.delete");
    await fill("input[name=case-to-delete]", "Copy");
    await click("dialog[open] button[type=submit]");
    await until('!!document.querySelector("#start")');
    await openCase("Quay");
    await until('!!document.querySelector("#work")');
    await look("en", "light");
    await page(0);
    return after[0] > before[0] || { before, after };
  });
  await step("a case is deleted only after its name is typed", async () => {
    await look("uk", "dark");
    await page(0);
    await click("#case .nav");
    await shot("case-details-uk");
    await press("password.set");
    await shot("case-set-password-uk");
    await press("cancel");
    await click("#case .nav");
    await press("case.delete");
    await fill("input[name=case-to-delete]", "Qua");
    if (!await mainOff()) return "half a name was enough";
    await shot("case-delete-uk");
    await fill("input[name=case-to-delete]", "Quay");
    await click("dialog[open] button[type=submit]");
    if (!await until('!!document.querySelector("#start")')) return "the start page is not shown";
    if ((await api("case.list")).some((c) => c.name === "Quay")) return "it is still there";
    await shot("start-uk");
    await openCase("Перевірка");
    await until('!!document.querySelector("#work")');
    await look("en", "light");
    await page(0);
  });

  await step("the guide is there in both languages, with the licences", async () => {
    for (const [to, theme] of [["uk", "dark"], ["en", "light"]]) {
      await look(to, theme);
      await page(4);
      if (!await until('document.querySelectorAll("#help .guide h2").length >= 5')) return `no guide in ${to}`;
      await shot(`help-${to}`);
    }
    await click("#show-notices");
    if (!await says("#notices", "Apache License")) return "no licences";
    await run('document.querySelector("#notices").scrollIntoView()');
    await shot("help-licences");
    await click("#show-notices");
    return (await until('!document.querySelector("#notices")')) || "they stay";
  });
  await step("a newer version is looked for only on request", async () => {
    // A dead proxy, so nothing goes out.
    await api("network.set", { route: { proxy: "socks5://127.0.0.1:9" } });
    await page(4);
    if (!await until('!!document.querySelector("#open-releases")')) return "no way to the download page";
    if (await run('document.querySelector("#newer").innerText')) return "it asked by itself";
    await click("#check-newer");
    const said = await says("#toast", label("error.download_failed"));
    await shot("help-newer");
    await api("network.set", { route: {} });
    return !!said || "a failure is not said";
  });
  await step("the sample case opens in both languages, and is made only once", async () => {
    for (const to of ["uk", "en"]) {
      await look(to, "light");
      await page(0);
      await press("case.close");
      const before = (await until('document.querySelectorAll(".caserow").length'));
      await click("#sample");
      if (!await until('!!document.querySelector("#work")')) return `it does not open in ${to}`;
      await sleep(1200);
      await shot(`sample-${to}`);
      if ((await api("case.info")).name !== texts[to]["start.sample_name"]) return "another case is open";
      const [entities, links] = await count();
      if (entities < 15 || links < 15) return [entities, links];
      // Minimum window size.
      await send("Emulation.setDeviceMetricsOverride", { width: 900, height: 600, deviceScaleFactor: 0, mobile: false });
      await press("view.graph");
      await sleep(600);
      await shot(`smallest-${to}`);
      const bar = await run('(() => { const b = document.querySelector("#top"), c = document.querySelector("#case .clip"); return [b.scrollWidth <= b.clientWidth, b.clientHeight < 60, c.clientWidth >= 60] })()');
      await usualSize();
      if (bar.includes(false)) return bar;
      await press("case.close");
      await click("#sample");
      if (!await until('!!document.querySelector("#work")')) return "it does not open again";
      if (q(await count()) !== q([entities, links])) return "it was made again";
      if ((await api("case.list")).length !== before + 1) return "it is there twice";
    }
    return true;
  });

  await step("the sample case answers how two things are connected, and since when", async () => {
    for (const [to, theme] of [["uk", "dark"], ["en", "light"]]) {
      await look(to, theme);
      await page(0);
      await press("case.close");
      await click("#sample");
      if (!await until('!!document.querySelector("#work")')) return "the sample does not open";
      await sleep(800);
      const id = async (name) => (await api("entity.search", { text: name, limit: 50 })).find((e) => e.value === name).id;
      const [login, parcel, shop, person] = [await id("harbour-login.example"), await id("parcel-desk.example"), await id("harbour-goods.example"), (await api("entity.search", { text: to === "en" ? "Max Sample" : "Максим", limit: 5 }))[0].id];
      const pick = async (...ids) => {
        await press("view.table");
        for (const [n, i] of ids.entries()) {
          const name = (await api("entity.get", { entity: i })).entity.display;
          const ok = await until(`(() => { const e = [...document.querySelectorAll("[data-row]")].find(r => r.querySelector(".c-entity .clip")?.innerText === ${q(name)}); e?.dispatchEvent(new MouseEvent("click", { bubbles: true, ctrlKey: ${n > 0} })); return !!e })()`);
          if (!ok) throw new Error(`${name} is not in the table`);
          await sleep(100);
        }
        await press("view.graph");
        await sleep(400);
      };
      await pick(login, parcel);
      await press("command.ways");
      if (!await until('document.querySelectorAll(".way").length === 2')) return `not two connections in ${to}`;
      const text = await run('document.querySelector(".ways").innerText');
      if (!text.includes("desk@parcel-desk.example") || !text.includes("203.0.113.24") || !text.includes("2026")) return text;
      if (!await until('document.querySelectorAll(".way.on").length === 1')) return "none is lit";
      await sleep(500);
      await shot(`ways-${to}`);
      await run(`document.querySelectorAll(".way header button")[1].click()`);
      if (!await until('document.querySelectorAll(".way")[1].classList.contains("on")')) return "the second is not lit";
      await sleep(600);
      await shot(`ways-second-${to}`);
      // From a link to its evidence and back.
      await click(".between button");
      if (!await until('!!document.querySelector(".back") && !document.querySelector(".way")')) return "no evidence";
      await click(".back");
      if (!await until('document.querySelectorAll(".way").length === 2')) return "no way back";
      // The real shop is behind a CDN.
      await pick(login, shop);
      await press("command.ways");
      if (!await until('!!document.querySelector("#no-way")')) return "a connection where there is none";
      await shot(`ways-none-${to}`);
      // Weak links are only skipped when a higher confidence is requested.
      await pick(login, person);
      await press("command.ways");
      if (!await until('document.querySelectorAll(".way").length === 1')) return "no weak connection";
      await fill("select[name=least]", "likely");
      if (!await until('!!document.querySelector("#no-way")')) return "a weak link counts as firm";
      await press("ways.widen");
      if (!await until('document.querySelectorAll(".way").length === 1')) return "the advice does not work";
      await pick(login);
      await key("KeyK", "k", 2, 75);
      await fill("input[name=command]", texts[to]["command.whole"]);
      await click("#commands [role=option]");
      if (!await says("#keys", "harbour-login.example")) return "no key connector";
      if (await run('document.querySelectorAll("#groups button").length') !== 2) return "not two groups";
      await shot(`whole-${to}`);
    }
    return true;
  });

  await step("the timeline shows only what belongs to the chosen time", async () => {
    for (const [to, theme] of [["uk", "dark"], ["en", "light"]]) {
      await look(to, theme);
      await page(0);
      await press("case.close");
      await click("#sample");
      if (!await until('!!document.querySelector("#work")')) return "the sample does not open";
      await sleep(800);
      const total = (await count())[0];
      const status = () => run('document.querySelector("#act .num").innerText');
      const outside = (n) => until(`document.querySelector("#act .num").innerText.includes(${q(texts[to]["status.outside"].other.replace("{count}", String(n)))})`, 3000);
      await click("#time-button");
      if (!await until('document.querySelectorAll(".chart .bar").length > 1')) return "no marks";
      if (!await says("#undated", to === "en" ? "Without a date:" : "Без дати:")) return "what has no date is not counted";
      await shot(`time-${to}`);
      await fill("input[name=time-from]", "2026-11-13");
      await fill("input[name=time-to]", "2026-11-13");
      // The page from a day later is hidden, the shop (since 2015) is visible.
      if (!await outside(1)) return ["true then", await status()];
      await sleep(500);
      await shot(`time-range-${to}`);
      await fill("select[name=time-mode]", "began");
      if (!await outside(3)) return ["began then", await status()];
      await press("view.table");
      const names = () => run('[...document.querySelectorAll("[data-row] .c-entity > .clip")].map(e => e.innerText)');
      const rows = await names();
      if (rows.length !== total - 3 || rows.includes("bank-help.example") || !rows.includes("harbour-login.example")) return rows;
      if (!await run('document.querySelectorAll(".tr.undated").length')) return "what has no date is not marked in the table";
      await shot(`time-table-${to}`);
      await press("view.graph");
      await press("time.list");
      if (!await until('document.querySelectorAll(".events li").length > 10')) return "no list";
      await sleep(300);
      await shot(`time-list-${to}`);
      await press("time.all");
      if (!await until(`document.querySelectorAll(".events li").length > 17`)) return "the list does not follow";
      // Select with the mouse: zoom in to a few days in autumn.
      await fill("input[name=time-from]", "2026-10-25");
      await press("time.zoom");
      await sleep(300);
      const [x, y, w] = await run('(() => { const r = document.querySelector(".chart svg").getBoundingClientRect(); return [r.x, r.y + 20, r.width] })()');
      await mouse("mouseMoved", [x + w * .5, y]);
      if (!await until('!!document.querySelector(".chart .tip")')) return "no words at the mark";
      await mouse("mousePressed", [x + w * .1, y], "left");
      await send("Input.dispatchMouseEvent", { type: "mouseMoved", x: x + w * .4, y, button: "left", buttons: 1 });
      await sleep(100);
      await shot(`time-drag-${to}`);
      await mouse("mouseReleased", [x + w * .4, y], "left");
      const chosen = await run('["from", "to"].map(n => document.querySelector(`input[name=time-${n}]`).value)');
      if (!(chosen[0] > "2026-10-24" && chosen[0] < chosen[1] && chosen[1] < "2026-11-14")) return chosen;
      await send("Emulation.setDeviceMetricsOverride", { width: 900, height: 600, deviceScaleFactor: 0, mobile: false });
      await sleep(500);
      await shot(`time-small-${to}`);
      const cut = await run('[...document.querySelectorAll("#time button, #time input, #time select, #time-button")].filter(e => { const r = e.getBoundingClientRect(); return r.right > innerWidth + 1 || r.bottom > innerHeight; }).length');
      await send("Emulation.setDeviceMetricsOverride", { width: 1280, height: 760, deviceScaleFactor: 0, mobile: false });
      if (cut) return `${cut} controls are cut off in a small window`;
      await click("#time-button");
      if (!await until(`!document.querySelector("#time") && document.querySelector("#act .num").innerText.startsWith("${total}")`)) return ["closing does not bring all back", await status()];
    }
    return true;
  });

  await step("a month or year is never shown as a day, and every refused date says why", async () => {
    await page(0);
    await press("case.close");
    await api("case.create", { name: "Дати" });
    const add = async (type, value) => (await api("entity.add", { type, value })).entities[0];
    await add("person", "Ada Sample");
    await add("domain", "first.example");
    await add("domain", "second.example");
    await api("case.close");
    const pick = async (name, ctrlKey = false) => {
      const row = `[...document.querySelectorAll(".rows-table .tr")].find(e => e.innerText.trim().startsWith(${q(name)}))`;
      if (!await until(`!!${row}`)) throw new Error(`${name} is not in the table`);
      await run(`${row}.dispatchEvent(new MouseEvent("click", { bubbles: true, ctrlKey: ${ctrlKey} }))`);
      await sleep(300);
    };
    const blocked = () => run('document.querySelector("dialog button[type=submit]").disabled');
    const closed = () => until('!document.querySelector("dialog[open]")');
    for (const [to, theme] of [["uk", "dark"], ["en", "light"]]) {
      await look(to, theme);
      await page(0);
      if (!await run('!!document.querySelector("#work")')) await openCase("Дати");
      if (!await until('!!document.querySelector("#work")')) return "the case does not open";
      await click("#views button", 1);
      if (to === "uk") {
        await pick("Ada Sample");
        for (const [name, value, understood] of [["born", "1971-03", "date.month"], ["port", "1971", null]]) {
          await press("details.add_fact");
          await fill("dialog [name=property]", name);
          await fill("dialog [name=value]", value);
          if (understood ? !await says("dialog[open]", label(understood)) : await run(`document.querySelector("dialog[open]").innerText.includes(${q(label("date.year"))})`)) return ["read as", name, value];
          await click("dialog button[type=submit]");
          if (!await closed()) return "the fact is not saved";
        }
        if (!await says("#info", "1971-03")) return "the month of birth is shown differently";
        await pick("first.example");
        await pick("second.example", true);
        await press("many.link");
        await fill("dialog [name=relation-kind]", "related_to");
        for (const [text, why] of [["2019-13", "date.no_such_date"], ["2019-02-30", "date.no_such_date"], ["03/04/2019", "date.two_ways"], ["soon", "date.unreadable"]]) {
          await fill("dialog [name=since]", text);
          if (!await says("dialog[open] .err", label(why)) || !await blocked()) return ["taken", text];
          if (text.includes("/")) await shot("dates-refused");
        }
        await fill("dialog [name=since]", "2022");
        await fill("dialog [name=until]", "2021");
        if (!await says('dialog [role="alert"]', label("date.turned")) || !await blocked()) return "an end before the start is taken";
        await fill("dialog [name=since]", "03/2019");
        if (!await until('!document.querySelector("dialog button[type=submit]").disabled')) return "a month is refused";
        await shot("dates-entered");
        await click("dialog button[type=submit]");
        if (!await closed()) return "the link is not saved";
        const [item, ...more] = (await api("case.timeline", {})).items.filter((i) => i.link !== null);
        const want = { from: Date.UTC(2019, 2), to: Date.UTC(2022, 0) - 1, from_within: "month", to_within: "year" };
        if (more.length || Object.entries(want).some(([k, v]) => item.period[k] !== v)) return item;
      }
      await pick("first.example");
      await pick("second.example", true);
      await click("#time-button");
      // Bars of a year hold all of a month. Closer up, the day is open.
      await fill("input[name=time-from]", "2019-01-01");
      await fill("input[name=time-to]", "2019-12-31");
      await press("time.zoom");
      if (!await until('document.querySelectorAll(".chart .bar.perhaps").length > 1 && !document.querySelector(".chart .bar:not(.perhaps)")')) return "an unknown day looks like a known one";
      await shot(`dates-perhaps-${to}`);
      await press("time.zoom_out");
      const visible = async (from, till, n) => {
        await fill("input[name=time-from]", from);
        await fill("input[name=time-to]", till);
        return until(`document.querySelectorAll(".rows-table .tr").length === ${n}`, 3000);
      };
      // The person is there since 1971. The link decides about the two domains.
      await press("view.table");
      for (const [from, till, n] of [["2019-06-01", "2019-06-30", 3], ["2019-02-01", "2019-02-28", 1], ["2021-12-01", "2021-12-31", 3]]) {
        if (!await visible(from, till, n)) return [from, await run('[...document.querySelectorAll(".rows-table .tr")].map(e => e.innerText)')];
      }
      await press("time.all");
      await press("time.list");
      const words = await until('document.querySelectorAll(".events li").length === 2') && await run('document.querySelector(".events").innerText');
      if (!words || !words.includes("2021") || !/2019/.test(words) || /\b(1|31)\b/.test(words.replace(/1971-03/g, ""))) return words;
      await shot(`dates-list-${to}`);
      await pick("first.example");
      await shot(`dates-timeline-${to}`);
      if (await run('document.querySelectorAll(".chart .lane").length') !== 1) return "the period of the link is not drawn";
      if (!await run('!!document.querySelector(".chart .starts") && !!document.querySelector(".chart .stops")')) return "its ends look exact";
      await click("#time-button");
    }
    return true;
  });

  await step("a company is followed by the numbers that are known about it", async () => {
    const record = {
      name: "Numbers register", kind: "http", input: { types: ["company"] },
      requests: [{ id: "one", register: "test_register", url: `${here}/register/{{input.number}}` }],
      mapping: [
        { request: "one", each: "$", value: "$.city", property: "city" },
        { request: "one", each: "$.parent", value: "$.name", relation: "subsidiary_of", type: "company", official: { register: "test_register", number: "$.number" } }
      ]
    };
    const { row } = await api("source.add", { record });
    await api("source.enable", { source: row.id, on: true });
    // The form of the number is set in the editor.
    await page(2);
    await sleep(800);
    await page(1);
    await fill("input[name=find-sources]", "Numbers register");
    await until('document.querySelectorAll(".sname button.clip").length === 1');
    await click(".sname button.clip");
    await click("#tab-input");
    await press("edit.numbers_add");
    await fill('[data-field="input.numbers"] .rw input.key', "test_register");
    await fill('[data-field="input.numbers"] .rw input:not(.key)', "^N[0-9]+$");
    await shot("numbers-editor");
    await click("#save");
    if (!await until('!document.querySelector("#unsaved")')) return "the form of the numbers is not saved";
    await page(1);
    await fill("input[name=find-sources]", "");

    await page(0);
    await press("case.close");
    await api("case.create", { name: "Номери" });
    const ids = {};
    for (const [name, ...numbers] of [["Alpha Works", "N3"], ["Beta Works", "N4", "N5"], ["Gamma Works", "wrong"], ["Delta Works"]]) {
      ids[name] = (await api("entity.add", { type: "company", value: name })).entities[0];
      for (const value of numbers) await api("property.add", { entity: ids[name], name: "test_register", value });
    }
    const joined = (await api("entity.add", { type: "company", value: "Epsilon One", official: { register: "test_register", number: "N6" } })).entities[0];
    const part = (await api("entity.add", { type: "company", value: "Epsilon Two", official: { register: "test_register", number: "N7" } })).entities[0];
    await api("entity.merge", { keep: joined, other: part, reason: "same address" });
    await api("case.close");
    const about = async (name) => {
      await menuOf(name);
      await until('!!document.querySelector("#menu .mi .with")', 1500);
      return run('[...document.querySelectorAll("#menu .mi")].find(e => e.innerText.startsWith("Numbers register"))?.innerText ?? ""');
    };
    const start = () => run('[...document.querySelectorAll("#menu .mi")].find(e => e.innerText.startsWith("Numbers register")).click()');
    const to = (number) => asked.filter((u) => u === `/register/${number}`).length;
    const sent = async (number) => {
      for (let i = 0; i < 50 && !to(number); i++) await sleep(100);
      return to(number) === 1;
    };
    for (const [language, theme] of [["uk", "dark"], ["en", "light"]]) {
      await look(language, theme);
      await page(0);
      if (!await run('!!document.querySelector("#work")')) await openCase("Номери");
      if (!await until('!!document.querySelector("#work")')) return "the case does not open";
      if (!(await about("Beta Works")).includes(label("menu.pick_number"))) return "two numbers look like one";
      await shot(`numbers-menu-${language}`);
      await start();
      if (!await until('document.querySelectorAll("dialog[open] .cands li").length === 2')) return "the two numbers are not listed";
      if (to("N4") || to("N5")) return "asked before the answer";
      await shot(`numbers-pick-${language}`);
      if (language === "uk") await press("cancel");
    }
    await click("dialog[open] .cands input", 1);
    await click("dialog[open] button[type=submit]");
    // The answer about the local address keeps the picked number.
    if (!await says("#act", label("outcome.could_not_check"))) return "a new local address is not asked about";
    await click("#act button");
    await press("ask.review");
    await press("local.allow");
    if (!await sent("N5") || to("N4")) return ["the picked number", asked.slice(-5)];
    if (!(await about("Alpha Works")).includes("N3")) return "the menu does not name the number";
    await shot("numbers-one");
    await start();
    if (!await sent("N3")) return "the known number is not used";
    if (!(await about("Epsilon")).includes("2")) return "the numbers of both parts are not offered";
    await start();
    if (!await sent("N6") || !await sent("N7")) return ["the joined parts", to("N6"), to("N7")];
    await sleep(500);
    const before = asked.length;
    await about("Gamma Works");
    await start();
    if (!await says("#info", label("problem.bad_number"))) return "a wrong number is not explained";
    await shot("numbers-wrong");
    if (asked.length !== before) return "a wrong number was sent";
    await run('document.querySelector("#menu") && document.body.dispatchEvent(new PointerEvent("pointerdown", { bubbles: true }))');
    const told = (await api("run.numbers", { sources: [row.id], entities: [ids["Delta Works"]] }));
    if (told.some((n) => n.numbers.length)) return told;
    // The evidence says which number was used.
    const info = (await api("entity.list", { after: null, limit: 100 })).find((e) => e.display === "Alpha Works");
    const claim = (await api("entity.get", { entity: info.id })).claims.find((c) => c.property === "city");
    if (claim?.asked_with?.number !== "test_register:N3" || !claim.asked_with.by_user) return claim;
    await api("source.delete", { source: row.id });
    return true;
  });

  await step("sources that share a key count their requests together", async () => {
    const record = (name) => ({
      name, kind: "http", input: { types: ["domain"] }, requests: [{ id: "main", url: `${here}/find` }],
      auth: { credential: "Joint key", place: "header", name: "X-Key" }, limits: { per_second: 100, per_day: 5, retries: 0 },
      mapping: [{ each: "$.hosts[0]", value: "$.name", type: "domain", relation: "covers" }]
    });
    await api("credential.add", { name: "Joint key", secret: "abcdefgh12345", hosts: [here] });
    const made = [];
    for (const name of ["Joint one", "Joint two"]) {
      const { row } = await api("source.add", { record: record(name) });
      await api("source.allow_local", { source: row.id, addresses: [here] });
      await api("source.enable", { source: row.id, on: true });
      made.push(row.id);
    }
    await page(0);
    await press("case.close");
    await api("case.create", { name: "Ключі" });
    const ids = [];
    for (let i = 0; i < 4; i++) ids.push((await api("entity.add", { type: "domain", value: `joint${i}.example` })).entities[0]);
    for (const id of ids.slice(0, 3)) await api("job.wait", { job: (await api("run.start", { source: made[0], entity: id }))[0] });
    await api("case.close");
    for (const [to, theme] of [["uk", "dark"], ["en", "light"]]) {
      await look(to, theme);
      await page(2);
      await sleep(800);
      await page(1);
      await fill("input[name=find-sources]", "Joint two");
      await until('document.querySelectorAll(".sname button.clip").length === 1');
      await click(".sname button.clip");
      await click("#tab-limits");
      if (!await says("#limits-left", "Joint one") || !/\D2 \S+ 5\D/.test(await run('document.querySelector("#limits-left").innerText'))) return await run('document.querySelector("#limits-left")?.innerText');
      await shot(`joint-limits-${to}`);
      await page(1);
      await fill("input[name=find-sources]", "");
      await page(0);
      if (!await run('!!document.querySelector("#work")')) await openCase("Ключі");
      await click("#views button", 1);
      await until('document.querySelectorAll(".rows-table .tr").length > 3');
      await run('[...document.querySelectorAll(".rows-table .tr")].filter(e => e.innerText.includes("joint")).forEach((e, i) => e.dispatchEvent(new MouseEvent("click", { bubbles: true, ctrlKey: i > 0 })))');
      const row = '[...document.querySelectorAll(".rows-table .tr")].find(e => e.innerText.trim().startsWith("joint0"))';
      await run(`(() => { const e = ${row}; const r = e.getBoundingClientRect(); e.dispatchEvent(new MouseEvent("contextmenu", { bubbles: true, cancelable: true, clientX: r.x + 40, clientY: r.y + 10 })) })()`);
      await until('!!document.querySelector("#menu")');
      await run('[...document.querySelectorAll("#menu .mi")].find(e => e.innerText.startsWith("Joint two")).click()');
      if (!await says("dialog[open] #left", "Joint one") || !await until('!!document.querySelector("dialog[open] .note.warn")')) return "the question does not count the other source";
      await shot(`joint-question-${to}`);
      await press("cancel");
      await page(2);
      // Who uses a key is loaded after the list.
      await until('[...document.querySelectorAll("#keys tr")].find(e => e.innerText.includes("Joint key"))?.querySelectorAll(".btn:not(.danger)").length === 2');
      await run('[...document.querySelectorAll("#keys tr")].find(e => e.innerText.includes("Joint key")).querySelectorAll(".btn:not(.danger)")[1].click()');
      if (!await until('document.querySelector("dialog [name=key-together]")?.checked')) return "counting together is not on";
      await shot(`joint-key-${to}`);
      if (to === "uk") { await press("cancel"); continue; }
      await click("dialog [name=key-together]");
      await click("dialog button[type=submit]");
      if (!await says("#keys", label("keys.apart"))) return "it is not turned off";
    }
    const left = (await api("source.quota", { sources: made })).map((x) => x.allowances.find((a) => a.span === "day").left);
    if (q(left) !== "[2,5]") return left;
    for (const source of made) await api("source.delete", { source });
    await page(0);
    return true;
  });

  await step("the map shows the same case without asking anybody", async () => {
    for (const [to, theme] of [["uk", "dark"], ["en", "light"]]) {
      await look(to, theme);
      await page(0);
      await press("case.close");
      await click("#sample");
      if (!await until('!!document.querySelector("#work")')) return "the sample does not open";
      await sleep(800);
      const total = (await count())[0];
      const chosen = () => run('document.querySelector("#act .num").innerText.split(",").at(-1).replace(/\\D/g, "")');
      await press("view.map");
      if (!await until('document.querySelectorAll(".pin").length === 3', 15000)) return [await run('document.querySelectorAll(".pin").length'), "pins"];
      await sleep(700);
      await shot(`map-${to}`);
      if (!await says(".pins", texts[to]["map.near.city"]) || !await says(".pins", label("map.near.country"))) return "a rough place looks like an exact one";
      // Company, address and location share a pin. The selection is shared with table and graph.
      const three = 'document.querySelectorAll(".pin")].findIndex(p => p.querySelector("b")?.innerText === "3")';
      await click(".pin", await run(`[...${three}`));
      if (await chosen() !== "3") return ["not all of the pin are selected", await chosen()];
      await shot(`map-selected-${to}`);
      await press("view.table");
      if (!await until('document.querySelectorAll(".tr.on").length === 3')) return "the table selects something else";
      await press("view.graph");
      await sleep(300);
      await press("view.map");
      if (!await until('document.querySelectorAll(".pin[aria-pressed=true]").length === 1')) return "the selection is gone";
      await click("#map-nowhere");
      if (await chosen() !== String(total - 6)) return ["without a place", await chosen(), total];
      // A lasso around everything.
      await click("#map-fit");
      await sleep(900);
      await still('[...document.querySelectorAll(".pin")].map(p => { const r = p.getBoundingClientRect(); return [r.x, r.y] })');
      await click("#map-lasso");
      const [x, y, w, h] = await run('(() => { const r = document.querySelector(".lasso").getBoundingClientRect(); return [r.x, r.y, r.width, r.height] })()');
      const corners = [[.02, .1], [.98, .1], [.98, .85], [.5, .86], [.02, .85]].map(([a, b]) => [x + w * a, y + h * b]);
      await mouse("mousePressed", corners[0], "left");
      // The last corner is only known from the release.
      for (const [cx, cy] of corners.slice(1, -1)) await send("Input.dispatchMouseEvent", { type: "mouseMoved", x: cx, y: cy, button: "left", buttons: 1 });
      await shot(`map-lasso-${to}`);
      await mouse("mouseReleased", corners.at(-1), "left");
      if (!await until('!document.querySelector(".lasso")') || await chosen() !== "6") return ["the lasso took", await chosen()];
      // The company moved to that address in 2015.
      await click("#time-button");
      await until('document.querySelectorAll(".chart .bar").length > 1');
      await fill("input[name=time-to]", "2014-01-01");
      if (!await until(`!${three.replace("document", "[...document")} + 1`)) return "the map does not follow the timeline";
      await sleep(300);
      await shot(`map-time-${to}`);
      await click("#time-button");
      await send("Emulation.setDeviceMetricsOverride", { width: 900, height: 600, deviceScaleFactor: 0, mobile: false });
      await sleep(600);
      await shot(`map-small-${to}`);
      const cut = await run('[...document.querySelectorAll(".mapbar button, .mapfrom, #views button")].filter(e => { const r = e.getBoundingClientRect(), c = document.querySelector("#center").getBoundingClientRect(); return r.right > c.right + 1 || r.left < c.left || r.bottom > c.bottom + 1; }).length');
      await send("Emulation.setDeviceMetricsOverride", { width: 1280, height: 760, deviceScaleFactor: 0, mobile: false });
      if (cut) return `${cut} controls are cut off in a small window`;
      const strangers = await run('performance.getEntriesByType("resource").map(e => e.name).filter(n => !n.startsWith(location.origin) && !/^(data|blob):|ipc[.:]/.test(n))');
      if (strangers.length) return strangers;
      await press("view.graph");
    }
    return true;
  });

  await step("layouts, selecting along links, and what colours and sizes say", async () => {
    for (const [to, theme] of [["uk", "dark"], ["en", "light"]]) {
      await look(to, theme);
      await page(0);
      await press("case.close");
      await click("#sample");
      if (!await until('!!document.querySelector("#work")')) return "the sample does not open";
      await sleep(800);
      const name = (key) => texts[to][key];
      const chosen = () => run('Number(document.querySelector("#act .num").innerText.split(",").at(-1).replace(/\\D/g, ""))');
      const all = await api("entity.list", {});
      const links = await api("link.list", {});
      const top = all.find((e) => links.some((l) => l.from === e.id) && !links.some((l) => l.to === e.id));
      const places = async () => new Map((await api("graph.positions", { graph: 1 })).map((p) => [p.entity, p]));
      const layout = "#tools .grp select:not(#select-more)";
      for (const how of ["hierarchical", "circular"]) {
        const before = q([...await places()]);
        await fill(layout, how);
        for (let i = 0; i < 40 && q([...await places()]) === before; i++) await sleep(100);
        const now = await places();
        if (q([...now]) === before) return [how, "nothing moved"];
        if (how === "hierarchical") {
          const up = links.filter((l) => l.from !== l.to && now.get(l.from).y >= now.get(l.to).y);
          if (up.length > links.length / 5) return ["not from top to bottom", up.length, links.length];
        }
        await run("document.activeElement.blur()");
        await key("Digit0", "0", 0, 48);
        await sleep(900);
        await shot(`layout-${how}-${to}`);
        await press("tool.undo");
        for (let i = 0; i < 40 && q([...await places()]) !== before; i++) await sleep(100);
        if (q([...await places()]) !== before) return [how, "one step back is not enough"];
      }
      const type = all.find((e) => e.type === "domain").type;
      await fill("#select-more", `t:${type}`);
      if (await chosen() !== all.filter((e) => e.type === type).length) return ["by type", await chosen()];
      const { relation } = links[0];
      await fill("#select-more", `r:${relation}`);
      if (await chosen() !== new Set(links.filter((l) => l.relation === relation).flatMap((l) => [l.from, l.to])).size) return ["by link", await chosen()];
      await press("tool.none");
      await fill("#select-more", "parents");
      if (!await says("#toast", name("say.select_first"))) return "no word about nothing being selected";
      await api("tag.set", { entities: [top.id], tag: "important", on: true });
      await api("tag.set", { entities: all.slice(0, 3).map((e) => e.id), tag: "seen", on: true });
      await press("case.close");
      await click("#sample");
      await until('!!document.querySelector(".graph canvas")', 15000);
      await sleep(800);
      await click("#look-button");
      for (const by of ["source", "tag", "confidence"]) {
        await fill("select[name=colour-by]", by);
        if (!await until('document.querySelectorAll("#look li").length > 0')) return [by, "no legend"];
        const rows = await run('[...document.querySelectorAll("#look li button")].map(b => [b.querySelector(".clip").innerText, Number(b.querySelector(".num").innerText.replace(/\\D/g, ""))])');
        if (by === "tag" && !rows.some(([n, c]) => n === "seen" && c === 3)) return [by, rows];
        if (by === "confidence" && rows.reduce((n, [, c]) => n + c, 0) !== all.length) return [by, rows, all.length];
        await click("#look li button", 0);
        if (await chosen() !== rows[0][1]) return [by, "selects something else", await chosen(), rows[0]];
        await press("tool.none");
        await sleep(400);
        await shot(`colour-${by}-${to}`);
      }
      await fill("select[name=colour-by]", "source");
      await fill("select[name=size-by]", "links");
      if (!await says("#look", name("look.size.links"))) return "the sizes are not explained";
      await click("#look-button");
      if (!await run('document.querySelectorAll("#look li").length')) return "colours without words";
      await sleep(500);
      await shot(`size-${to}`);
      await press("case.close");
      await click("#sample");
      await until('!!document.querySelector("#look-button")');
      if (await run('document.querySelectorAll("#look li, #look p").length')) return "another case begins with colours";
    }
    return true;
  });

  await step("a detailed map is loaded only after a yes, with its credit, and forgotten after a no", async () => {
    const pictures = () => asked.filter((u) => u.startsWith("/tile/"));
    /** Makes the tiles on the disk due. Returns how many there are. */
    const olderTiles = () => {
      const file = new DatabaseSync(path.join(data, "cases", ".cache", "map.sqlite"), { timeout: 2000 });
      try {
        const rows = file.prepare("SELECT key, body FROM replies").all();
        for (const { key, body } of rows) {
          const whole = inflateSync(body);
          const end = whole.indexOf(10);
          const head = { ...JSON.parse(whole.subarray(0, end).toString()), ask_at: 0 };
          file.prepare("UPDATE replies SET body = ? WHERE key = ?").run(deflateSync(Buffer.concat([Buffer.from(JSON.stringify(head)), whole.subarray(end)])), key);
        }
        return rows.length;
      } finally {
        file.close();
      }
    };
    for (const [to, theme] of [["uk", "dark"], ["en", "light"]]) {
      await look(to, theme);
      await page(0);
      await press("case.close");
      await click("#sample");
      if (!await until('!!document.querySelector("#work")')) return "the sample does not open";
      await press("view.map");
      if (!await until('document.querySelectorAll(".pin").length === 3', 15000)) return "no pins";
      const before = pictures().length;
      // Shows the suggested provider first. Use the test server instead.
      if (to === "uk") {
        await click("#map-online");
        if (!await says("dialog[open]", "tile.openstreetmap.org")) return "it does not say whom it asks";
        await shot("map-online-ask");
        await press("cancel");
        if (await run('document.querySelector("#map-online").ariaPressed') !== "false" || (await api("map.get")).on) return "on without a yes";
      }
      await click(".nav", 5);
      await until('!!document.querySelector("#online-map")');
      await fill("input[name=map-address]", "http://tiles.example/{z}/{x}/{y}.png");
      await click("#save-map");
      if (!await says("#online-map", texts[to]["map.bad"])) return "an open address is accepted";
      await fill("input[name=map-address]", `${here}/tile/{z}/{x}/{y}.png`);
      await fill("input[name=map-credit]", "© Somebody");
      await click("#save-map");
      await until('document.querySelector("#save-map").disabled');
      await run('document.querySelector("#online-map").scrollIntoView()');
      await shot(`settings-map-${to}`);
      if ((await api("map.get")).on || pictures().length !== before) return "saving an address turned it on";
      await page(0);
      if (!await until('document.querySelectorAll(".pin").length === 3', 15000)) return "the map is gone";
      await click("#map-online");
      if (!await says("dialog[open]", new URL(here).host)) return "it does not name the chosen service";
      await press("map.online_yes");
      if (!await until('document.querySelector("#map-online").ariaPressed === "true"')) return "it does not turn on";
      for (let i = 0; i < 80 && pictures().length === before; i++) await sleep(100);
      await sleep(900);
      const some = pictures().slice(before);
      if (!some.length || some.length > 60) return [some.length, "pictures asked for"];
      if (new Set(some).size !== some.length) return "the same picture twice";
      if (!await says(".mapfrom", "© Somebody")) return "no credit";
      if (await run('document.querySelector("#map-silent, .mapsilent")') !== null) return "it says that nothing comes";
      await shot(`map-online-${to}`);
      // Cached tiles are not requested again.
      await press("view.table");
      await press("view.map");
      await until('document.querySelectorAll(".pin").length === 3', 15000);
      await sleep(900);
      if (pictures().length !== before + some.length) return "kept pictures are asked for again";
      // Closing the case clears the memory. Then make the tiles on the disk old.
      await press("case.close");
      const old = olderTiles();
      if (!old) return "no pictures on the disk";
      const questions = unchanged;
      await click("#sample");
      await press("view.map");
      for (let i = 0; i < 80 && unchanged === questions; i++) await sleep(100);
      await sleep(900);
      // Opening the case also shows areas for the first time.
      const now = pictures().slice(before + some.length);
      const again = now.filter((u) => some.includes(u));
      if (!again.length || again.length !== unchanged - questions || new Set(now).size !== now.length) return [old, again.length, now.length, unchanged - questions, "old pictures are not just asked about"];
      await press("view.table");
      await press("view.map");
      await sleep(900);
      if (pictures().length !== before + some.length + now.length) return "renewed pictures are asked about again";
      tilesWork = false;
      const zoom = label("map.closer");
      for (let i = 0; i < 2; i++) { await run(`document.querySelector(${q(`.mapbar button[aria-label="${zoom}"]`)}).click()`); await sleep(500); }
      if (!await says(".mapsilent", texts[to]["map.silent"])) return "silence is not told";
      await shot(`map-silent-${to}`);
      tilesWork = true;
      await click("#map-online");
      if (!await until('document.querySelector("#map-online").ariaPressed === "false"')) return "it does not turn off";
      const end = pictures().length;
      await click("#map-fit");
      await sleep(900);
      if (pictures().length !== end) return "asked for after a no";
      if (!await says(".mapfrom", texts[to]["map.from"])) return "the credit of the app is gone";
      await api("map.set", { map: {} });
      await press("view.graph");
    }
    return true;
  });

  await step("what is worth checking shows why, is tagged or dismissed, and follows the rules", async () => {
    const line = async (text) => { await fill("input[name=line]", text); await click(".line button[type=submit]"); };
    const inside = (n) => click("#info .way .acts button", n);
    const shown = 'document.querySelectorAll("#info > .fact > .way").length';
    for (const [to, theme] of [["uk", "dark"], ["en", "light"]]) {
      await look(to, theme);
      await page(0);
      await press("case.close");
      await click("#sample");
      if (!await until('!!document.querySelector("#work")')) return "the sample does not open";
      await sleep(800);
      await click("#insights-open");
      if (!await until(`${shown} >= 3`)) return ["found", await run(shown)];
      if (!await says("#info", texts[to]["insights.caution"])) return "it does not say what it is worth";
      await shot(`insights-${to}`);
      const before = await run(shown);
      const { items } = await api("insight.list");
      const names = (await api("rule.list")).map((r) => r.rule.name[to]);
      if (!names.includes(await run('document.querySelector("#info .fact h3").innerText'))) return "the rule is not named in this language";
      if (items.length !== before) return [items.length, "found,", before, "shown"];
      await click("#info .why summary");
      if (await run('document.querySelectorAll("#info .why[open] .conditions li").length') < 2) return "the rule is not explained";
      // Also leads from the map to the graph.
      await press("view.map");
      await until('!!document.querySelector("#map")');
      await inside(0);
      if (!await until('!!document.querySelector("#info .way.on") && !document.querySelector("#map")')) return "not shown in the graph";
      await sleep(500);
      await shot(`insight-shown-${to}`);
      await inside(1);
      await line(`together ${to}`);
      if (!await until('!document.querySelector("input[name=line]")')) return "not tagged";
      const tagged = (await Promise.all((await api("entity.list", { after: null })).filter((e) => e.tags).map((e) => api("entity.get", { entity: e.id })))).filter((e) => e.tags.includes(`together ${to}`)).length;
      if (tagged !== items[0].things.length) return [tagged, "tagged"];
      await inside(2);
      await shot(`insight-dismiss-${to}`);
      await line("A hosting company");
      if (!await until(`${shown} === ${before - 1} && !!document.querySelector("#dismissed")`)) return "not dismissed";
      // Persisted in the case.
      const { name } = await api("case.info");
      await press("case.close");
      await openCase(name);
      await until('!!document.querySelector("#work")');
      await sleep(500);
      await click("#insights-open");
      if (!await until(`${shown} === ${before - 1}`)) return "it came back";
      await click("#dismissed > summary");
      if (!await says("#dismissed", "A hosting company")) return "the reason is gone";
      await run('document.querySelector("#dismissed").scrollIntoView()');
      await shot(`insight-dismissed-${to}`);
      await click("#dismissed .acts button", 1);
      if (!await until(`${shown} === ${before}`)) return "cannot be brought back";

      await rules();
      if (await run('document.querySelectorAll("#rules tbody tr").length') < 6) return "no default rules";
      await shot(`rules-${to}`);
      await click("#new-rule");
      await click("#save");
      if (!await until('document.querySelectorAll("#rule .err").length >= 1')) return "the flaw is not beside its field";
      await fill("input[name=name]", `Two at one address ${to}`);
      await fill("input[name=at_least]", "2");
      await click("#try button");
      if (!await until('document.querySelectorAll("#try li").length > 0')) return "trying finds nothing";
      await shot(`rule-${to}`);
      await run('document.querySelector("#try").scrollIntoView()');
      await click("input[name=dates]");
      await sleep(200);
      await shot(`rule-dates-${to}`);
      await click("input[name=dates]");
      await click("#save");
      if (!await says("#rules", `Two at one address ${to}`)) return "not saved";
      const own = (await api("rule.list")).find((r) => r.rule.name === `Two at one address ${to}`);
      await page(0);
      if (!await until(`${shown} > ${before} || document.querySelector("#insights-open")`)) return "no way back";
      if (!(await api("insight.list")).items.some((i) => i.rule === own.id)) return "the new rule finds nothing";
      await api("rule.delete", { id: own.id });
      if ((await api("insight.list")).items.some((i) => i.rule === own.id)) return "a deleted rule still finds something";
      await send("Emulation.setDeviceMetricsOverride", { width: 900, height: 600, deviceScaleFactor: 0, mobile: false });
      await sleep(400);
      await shot(`insights-small-${to}`);
      const cut = await run('[...document.querySelectorAll("#info button, #insights-open")].filter(e => { const r = e.getBoundingClientRect(); return r.width && r.right > e.closest("#info, #center").getBoundingClientRect().right + 1; }).length');
      await send("Emulation.setDeviceMetricsOverride", { width: 1280, height: 760, deviceScaleFactor: 0, mobile: false });
      if (cut) return `${cut} controls are cut off in a small window`;
    }
    return true;
  });

  if (load) await measure();

  await step("at 200 % nothing is cut off, and the main parts can be reached", async () => {
    await page(0);
    try {
      await send("Emulation.setDeviceMetricsOverride", { width: 640, height: 400, deviceScaleFactor: 0, mobile: false });
      await sleep(400);
      for (const [name, n] of [["case", 0], ["sources", 1], ["settings", 3]]) {
        await page(n);
        await sleep(300);
        await shot(`large-text-${name}`);
        const out = await run(`[...document.querySelectorAll("#top button, #tools button, #tools select, #tabs button, #act button")].filter(e => { if (e.closest("#tabs")) e.scrollIntoView({ inline: "nearest", block: "nearest" }); const r = e.getBoundingClientRect(); return r.width && (r.right > innerWidth + 1 || r.left < -1) && !e.closest("#top nav, #graphs"); }).map(e => e.innerText || e.id)`);
        if (out.length) return [name, out];
      }
    } finally {
      await usualSize();
      await page(0);
    }
  });

  await step("every control seen so far has a name, a size to hit and readable text", () => {
    const list = [...unusable].map(([what, where]) => `${what} (${where})`);
    return !list.length || list;
  });

  await step("closing the window does not lose what is not saved", async () => {
    await page(1);
    await fill("input[name=find-sources]", "");
    await click('.sname button[class=clip]');
    await fill('input[name="name"]', "Not saved");
    await until('!!document.querySelector("#unsaved")');
    const asks = 'document.querySelector("dialog[open]")?.innerText.includes(' + q(texts.en["unsaved.title"]) + ")";
    for (const time of ["first", "second"]) {
      if (!window.askToClose()) return "the window could not be asked to close";
      if (!await until(asks)) return `closed or silent the ${time} time`;
      await shot("closing");
      await press("unsaved.stay");
      if (!await until('!document.querySelector("dialog[open]") && !!document.querySelector("#unsaved")')) return "the changes are gone";
    }
    return window.isOpen();
  });
  const other = logs.filter((l) => !/Password forms should have|Content Security Policy|example\.com\/|not allowed/i.test(l));
  check("no errors in the window", other.length === 0, other.join("\n"));
  await step("closing goes on when the changes are given up", async () => {
    window.askToClose();
    if (!await until('!!document.querySelector("dialog[open]")')) return "did not ask";
    // The window may close before it can answer.
    void run('document.querySelector("dialog[open] button[type=submit]").click()').catch(() => {});
    for (let i = 0; i < 40 && window.isOpen(); i++) await sleep(100);
    return !window.isOpen() || "still open";
  });

  async function measure() {
    const { id } = await find("Myhosts");
    const { row, record } = await api("source.get", { source: id });
    record.requests[0].url = `${here}/many`;
    record.limits = { ...record.limits, results: 10000 };
    await api("source.update", { source: id, base: row.revision, record });
    await press("case.close");
    await api("case.create", { name: "Large" });
    const start = await api("entity.add", { type: "domain", value: "example.com" });
    const [job] = await api("run.start", { source: id, entity: start.entities[0], limit: 10000 });
    const end = Date.now();
    let state;
    do { await sleep(300); state = (await api("job.list", {})).jobs.find((j) => j.job === job); } while (state?.state !== "done" && Date.now() - end < 120000);
    console.log(`     lookup of 9,999 results: ${Date.now() - end} ms`, state?.outcome);
    await run(`(async () => {
      const call = (op, args) => window.__TAURI_INTERNALS__.invoke("call", { request: { op, args } });
      const ids = []; let after = null;
      for (;;) { const r = (await call("entity.list", { after })).data; const l = r; if (!l.length) break; ids.push(...l.map(e => e.id)); after = l.at(-1).id; }
      window.__ids = ids.length;
      // Grid positions and a second link per entity.
      const w = 100;
      await call("graph.place", { positions: ids.map((entity, i) => ({ entity, x: (i % w) * 70, y: Math.floor(i / w) * 70, pinned: false })), automatic: true });
      for (let i = 1; i < ids.length; i += 50) await Promise.all(ids.slice(i, i + 50).map((from, k) => call("link.add", { from, to: ids[(((i + k) * 7919) % (ids.length - 1)) + 1], relation: "related_to", period: { from: Date.UTC(2020, 0, 1 + (i + k) % 2500) } }).catch(() => {})));
      await call("case.close");
    })()`);
    await run('localStorage.setItem("groupAt", "0"); location.reload()').catch(() => {});
    await sleep(700);
    await ready();
    await run(`window.__long = []; new PerformanceObserver(l => window.__long.push(...l.getEntries().map(e => Math.round(e.duration)))).observe({ entryTypes: ["longtask"] })`);
    const t0 = Date.now();
    await openCase("Large");
    await until('!!document.querySelector(".graph canvas") && !document.querySelector(".over") && document.querySelector("#act .num").innerText.replace(/\\D/g, "").startsWith("10000")', 60000);
    const open = Date.now() - t0;
    await sleep(1500);
    await shot("load");
    console.log("     on the graph:", await run('document.querySelector("#act .num").innerText'), "| long tasks while opening (ms):", q(await run("window.__long")));
    check(`10,000 entities open in under 3 s (${open} ms)`, open < 3000);
    const ids = (await api("entity.list", { after: null })).map((e) => e.id);
    for (const [name, op, args] of [["finding a connection", "path.find", { from: ids[1], to: ids.at(-1) }], ["finding what holds it together", "case.structure", {}], ["finding what is worth checking", "insight.list", undefined], ["finding where things are", "case.places", undefined]]) {
      const from = Date.now();
      await run(`window.__TAURI_INTERNALS__.invoke("call", { request: ${q({ op, args })} }).then(() => true)`);
      const took = Date.now() - from;
      check(`${name} in 10,000 entities takes under 1 s (${took} ms)`, took < 1000);
    }
    const t1 = Date.now();
    await click("#time-button");
    await until('document.querySelectorAll(".chart .bar").length > 10', 20000);
    const dates = Date.now() - t1;
    const t2 = Date.now();
    await fill("input[name=time-to]", "2021-01-01");
    await until('!document.querySelector("#act .num").innerText.replace(/\\D/g, "").endsWith("1999819998")', 20000);
    const cut = Date.now() - t2;
    console.log("     in a year:", await run('document.querySelector("#act .num").innerText'));
    await shot("load-time");
    check(`the timeline of 10,000 entities opens in under 2 s (${dates} ms)`, dates < 2000);
    check(`choosing a time in it takes under 1 s (${cut} ms)`, cut < 1000);
    await click("#time-button");
    await sleep(1500);
    const [x, y] = await middle();
    const frames = async (what) => {
      await run('window.__f = []; window.__on = true; (function f(t) { window.__f.push(t); if (window.__on) requestAnimationFrame(f) })(performance.now())');
      await what();
      return run('(() => { window.__on = false; const f = window.__f.slice(1); const d = f.slice(1).map((t, i) => t - f[i]); return { fps: Math.round(1000 * d.length / (f.at(-1) - f[0])), slowest: Math.round(Math.max(...d)) } })()');
    };
    const battery = spawnSync("powershell.exe", ["-NoProfile", "-Command", "(Get-CimInstance Win32_Battery).BatteryStatus"], { encoding: "utf8" }).stdout.trim() === "1";
    const drag = () => frames(async () => {
      await mouse("mousePressed", [x + 7, y + 11], "left");
      for (let i = 0; i < 60; i++) await send("Input.dispatchMouseEvent", { type: "mouseMoved", x: x + i * 4, y: y + i * 2, button: "left", buttons: 1 });
      await mouse("mouseReleased", [x + 240, y + 120], "left");
    });
    const wheel = () => frames(async () => {
      for (let i = 0; i < 24; i++) { await send("Input.dispatchMouseEvent", { type: "mouseWheel", x, y, deltaX: 0, deltaY: i < 12 ? -120 : 120 }); await sleep(60); }
    });
    // The first run includes shader and texture setup, so report it separately.
    const first = { move: await drag(), zoom: await wheel() };
    console.log(`     the first move and zoom${battery ? ", on battery" : ""}: ${q(first)}`);
    const pan = await drag();
    const zoom = await wheel();
    check(`moving the graph keeps 30 pictures a second (${q(pan)})`, pan.fps >= 30);
    check(`zooming keeps 30 pictures a second (${q(zoom)})`, zoom.fps >= 30);

    await run(`(async () => {
      const call = (op, args) => window.__TAURI_INTERNALS__.invoke("call", { request: { op, args } });
      const ids = ${q(ids.slice(0, 1500))};
      for (let i = 0; i < ids.length; i += 50) await Promise.all(ids.slice(i, i + 50).map(async (from, k) => {
        const n = i + k;
        const { data } = await call("entity.add", { type: "location", value: ((n * 37) % 1200) / 10 - 50 + ", " + (((n * 101) % 3400) / 10 - 170) });
        await call("link.add", { from, to: data.entities[0], relation: "located_in", period: {} });
      }));
    })()`);
    await click("#look-button");
    for (const [name, change] of [["colouring by source", ["select[name=colour-by]", "source"]], ["sizing by links", ["select[name=size-by]", "links"]]]) {
      await run("window.__long = []");
      const from = Date.now();
      await fill(...change);
      await until(name.startsWith("col") ? 'document.querySelectorAll("#look li").length > 0' : '!!document.querySelector("#look p")', 10000);
      const took = Date.now() - from;
      check(`${name} takes under 1 s with 10,000 nodes (${took} ms)`, took < 1000);
    }
    await sleep(1000);
    await shot("load-colour");
    for (const how of ["hierarchical", "circular"]) {
      const from = Date.now();
      await fill("#tools .grp select:not(#select-more)", how);
      await until(`document.querySelector("#tools .grp select:not(#select-more)").disabled === false`, 20000);
      const took = Date.now() - from;
      check(`the ${how} layout of 10,000 nodes takes under 3 s (${took} ms)`, took < 3000);
      await run("document.activeElement.blur()");
      await key("Digit0", "0", 0, 48);
      await sleep(900);
      await shot(`load-${how}`);
    }
    await run('location.reload()').catch(() => {});
    await sleep(700);
    await ready();
    if (!await until('!!document.querySelector("#work")', 1000)) await openCase("Large");
    await until('!!document.querySelector(".graph canvas") && !document.querySelector(".over")', 20000);
    await sleep(1500);
    const t3 = Date.now();
    await press("view.map");
    await until('document.querySelectorAll(".pin").length > 20', 20000);
    const pins = Date.now() - t3;
    await sleep(1000);
    await shot("load-map");
    check(`the map of 10,000 entities opens in under 3 s (${pins} ms)`, pins < 3000);
    await drag();
    await wheel();
    const [mapPan, mapZoom] = [await drag(), await wheel()];
    check(`moving the map keeps 30 pictures a second (${q(mapPan)})`, mapPan.fps >= 30);
    check(`zooming the map keeps 30 pictures a second (${q(mapZoom)})`, mapZoom.fps >= 30);
    await press("view.graph");

    const now = await api("source.get", { source: id });
    now.record.requests[0].url = `${here}/thousand`;
    await api("source.update", { source: id, base: now.row.revision, record: now.record });
    for (const [name, groupAt] of [["in a collection", 10], ["each on its own", 0]]) {
      await run(`localStorage.setItem("groupAt", "${groupAt}"); location.reload()`).catch(() => {});
      await sleep(700);
      await ready();
      if (await until('!!document.querySelector("#work")', 500)) await press("case.close");
      await fill("input[name=case-name]", `Thousand ${groupAt}`);
      await fill("input[name=starting-point]", "example.com");
      await click("#start button[type=submit]");
      await until('!!document.querySelector(".graph canvas")');
      await sleep(1200);
      await run('window.__long = []; new PerformanceObserver(l => window.__long.push(...l.getEntries().map(e => Math.round(e.duration)))).observe({ entryTypes: ["longtask"] })');
      const [e] = await api("entity.list", { after: null });
      await api("run.start", { source: id, entity: e.id, limit: 1000, fresh: true });
      const all = await until('document.querySelector("#act .num").innerText.replace(/\\D/g, "").startsWith("1001") && !document.querySelector("#act .spin")', 20000);
      await sleep(1000);
      const long = await run("window.__long");
      check(`1,000 results ${name} never stop the window for over 100 ms (${q(long)})`, !!all && long.every((x) => x <= 100), all ? "" : "the results did not arrive");
    }
  }
} catch (e) {
  check("the check itself finished", false, String(e.stack ?? e));
} finally {
  await window?.close();
  provider.close();
}
process.exit(failed ? 1 : 0);
