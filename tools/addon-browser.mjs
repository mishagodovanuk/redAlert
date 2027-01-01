// Starts an installed Chrome or Edge headless with a temporary profile and loads the add-on. Doesn't touch
// the user's browser profile.
import { spawn } from "node:child_process";
import { existsSync, mkdtempSync, rmSync } from "node:fs";
import os from "node:os";
import path from "node:path";

const PROGRAMS = {
  chrome: [process.env.ProgramFiles, process.env["ProgramFiles(x86)"], process.env.LOCALAPPDATA].map((p) => path.join(p ?? "", "Google/Chrome/Application/chrome.exe")),
  edge: [process.env["ProgramFiles(x86)"], process.env.ProgramFiles].map((p) => path.join(p ?? "", "Microsoft/Edge/Application/msedge.exe"))
};
export const installed = () => Object.entries(PROGRAMS).flatMap(([name, all]) => { const at = all.find((f) => existsSync(f)); return at ? [{ name, program: at }] : []; });
const sleep = (ms) => new Promise((r) => setTimeout(r, ms));

/** `native` replaces the native messaging host: receives the message, returns the answer. */
export async function openBrowser(program, native, language = "en") {
  const profile = mkdtempSync(path.join(os.tmpdir(), "osint-browser-"));
  const browser = spawn(program, ["--headless=new", `--user-data-dir=${profile}`, `--lang=${language}`, "--remote-debugging-pipe", "--enable-unsafe-extension-debugging", "--no-first-run", "--no-default-browser-check", "--disable-background-networking", "--disable-component-update", "--disable-sync", "--window-size=1000,700", "about:blank"], { stdio: ["ignore", "ignore", "ignore", "pipe", "pipe"] });
  const [, , , to, from] = browser.stdio;
  const waiting = new Map();
  const listeners = new Set();
  let id = 0;
  let rest = "";
  from.setEncoding("utf8");
  from.on("data", (d) => {
    const parts = (rest + d).split("\0");
    rest = parts.pop();
    for (const p of parts) {
      const m = JSON.parse(p);
      if (!m.id) { for (const l of listeners) l(m); continue; }
      const w = waiting.get(m.id);
      waiting.delete(m.id);
      if (m.error) w?.x(new Error(`${w.method}: ${m.error.message}`));
      else w?.r(m.result);
    }
  });
  to.on("error", () => {});
  browser.on("exit", () => { for (const w of waiting.values()) w.x(new Error("the browser has closed")); waiting.clear(); });
  const send = (method, params = {}, sessionId) => new Promise((r, x) => {
    const mine = ++id;
    waiting.set(mine, { r, x, method });
    // Time out if the browser doesn't respond.
    setTimeout(() => { if (waiting.delete(mine)) x(new Error(`${method}: no answer`)); }, 15_000).unref();
    to.write(`${JSON.stringify({ id: mine, method, params, ...(sessionId && { sessionId }) })}\0`);
  });
  const close = async () => {
    await Promise.race([send("Browser.close").catch(() => {}), sleep(3000)]);
    if (browser.exitCode === null) browser.kill();
    await sleep(500);
    rmSync(profile, { recursive: true, force: true, maxRetries: 10, retryDelay: 300 });
  };
  const until = async (what, ms = 8000) => {
    const end = Date.now() + ms;
    for (;;) {
      const found = await what();
      if (found || Date.now() > end) return found;
      await sleep(80);
    }
  };
  const session = async (targetId) => {
    const { sessionId } = await send("Target.attachToTarget", { targetId, flatten: true });
    const run = async (expression) => {
      const r = await send("Runtime.evaluate", { expression, awaitPromise: true, returnByValue: true }, sessionId);
      if (r.exceptionDetails) throw new Error(JSON.stringify(r.exceptionDetails).slice(0, 600));
      return r.result?.value;
    };
    return { sessionId, run, send: (method, params) => send(method, params, sessionId) };
  };
  const target = (fits) => until(async () => (await send("Target.getTargets", { filter: [{}] })).targetInfos.find(fits));
  try {
    const { id: addon } = await send("Extensions.loadUnpacked", { path: path.join(import.meta.dirname, "..", "addon") });
    const own = `chrome-extension://${addon}/`;
    /** Opens a page in the foreground. */
    const open = async (url) => {
      const { targetId } = await send("Target.createTarget", { url });
      const page = await session(targetId);
      await until(() => page.run(`location.href === ${JSON.stringify(url)} && document.readyState === "complete"`));
      return { ...page, targetId };
    };
    /** Same as clicking the toolbar button. */
    const click = async ({ targetId }) => {
      const { targetInfos } = await send("Target.getTargets", { filter: [{ type: "tab" }] });
      // Tabs and pages are separate targets. The latest page is in the last tab with its URL.
      const { targetInfo } = await send("Target.getTargetInfo", { targetId });
      const tab = targetInfos.findLast((x) => x.url === targetInfo.url);
      if (!tab) throw new Error("the tab of the page was not found");
      // The previous popup may still be closing.
      const earlier = new Set((await send("Target.getTargets", { filter: [{}] })).targetInfos.map((x) => x.targetId));
      await send("Extensions.triggerAction", { id: addon, targetId: tab.targetId });
      const w = await target((x) => x.type === "service_worker" && x.url.startsWith(own));
      if (!w) throw new Error("the worker of the add-on did not start");
      const popup = await target((x) => x.url === `${own}popup.html` && !earlier.has(x.targetId));
      if (!popup) throw new Error("the popup did not open");
      const inside = await session(popup.targetId);
      await until(() => inside.run('location.pathname === "/popup.html" && document.readyState === "complete"'));
      return inside;
    };
    // Install the stub before the first message.
    const w = await target((x) => x.type === "service_worker" && x.url.startsWith(own));
    if (!w) throw new Error("the worker of the add-on did not start");
    const worker = await session(w.targetId);
    await worker.send("Runtime.enable");
    await worker.send("Runtime.addBinding", { name: "toNative" });
    await worker.run('globalThis.answers = new Map(); let n = 0; chrome.runtime.sendNativeMessage = (host, message) => new Promise((r, x) => { answers.set(++n, [r, x]); toNative(JSON.stringify({ n, host, message })); }); true');
    listeners.add(async (m) => {
      if (m.method !== "Runtime.bindingCalled" || m.params.name !== "toNative") return;
      const { n, host, message } = JSON.parse(m.params.payload);
      const answer = await native(host, message).catch(() => null);
      await worker.run(answer === null ? `answers.get(${n})[1](new Error("no host"))` : `answers.get(${n})[0](${JSON.stringify(answer)})`).catch(() => {});
    });
    return { addon, open, click, until, worker, close };
  } catch (e) {
    await close();
    throw e;
  }
}
