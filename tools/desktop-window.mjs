// Builds and starts a test instance of the desktop app with remote debugging.
//
// WebView2 only takes browser arguments from the app config, so this needs its own build (target/check). The
// normal build has no debugging port and doesn't trust the test key.
import { spawn, spawnSync } from "node:child_process";
import { mkdtempSync, readFileSync, rmSync } from "node:fs";
import { createServer } from "node:net";
import os from "node:os";
import path from "node:path";
import { publicPart, testKey } from "./pack.mjs";

const root = path.join(import.meta.dirname, "..");
const port = 47921;
const desktop = path.join(root, "apps/desktop");
const addon = `chrome-extension://${/ADDON: &str = "(\w+)"/.exec(readFileSync(path.join(root, "crates/browser/src/lib.rs"), "utf8"))[1]}/`;
export const sleep = (ms) => new Promise((r) => setTimeout(r, ms));

function build() {
  const { windows } = JSON.parse(readFileSync(path.join(desktop, "tauri.conf.json"), "utf8")).app;
  const additionalBrowserArgs = `--disable-features=msWebOOUI,msPdfOOUI,msSmartScreenProtection,CalculateNativeWinOcclusion --disable-backgrounding-occluded-windows --remote-debugging-port=${port}`;
  const config = JSON.stringify({ app: { windows: windows.map((w) => ({ ...w, additionalBrowserArgs })) } });
  const cli = path.join(root, "node_modules/@tauri-apps/cli/tauri.js");
  const r = spawnSync(process.execPath, [cli, "build", "--debug", "--no-bundle", "--config", config], {
    cwd: desktop, stdio: "inherit", env: { ...process.env, CARGO_TARGET_DIR: path.join(root, "target/check"), OSINT_CHECK_KEY: publicPart(testKey(7)) }
  });
  if (r.status !== 0) throw new Error("the check copy did not build");
}

/** Starts the test instance. Returns page helpers and a close function. */
export async function openDesktop() {
  build();
  await new Promise((r, x) => {
    const s = createServer().once("error", () => x(new Error(`port ${port} is already in use`))).listen(port, "127.0.0.1", () => s.close(r));
  });
  // Separate case folder.
  const data = mkdtempSync(path.join(os.tmpdir(), "osint-check-"));
  const program = path.join(root, "target/check/debug/osint-desktop.exe");
  const env = { ...process.env, WEBVIEW2_USER_DATA_FOLDER: data, OSINT_CASES: path.join(data, "cases"), OSINT_KEYS: "session" };
  const app = spawn(program, [], { env });
  /** Starts the native messaging host like a browser would. Returns its answer, or null. */
  const fromBrowser = (said, { origin, cases = env.OSINT_CASES } = {}) => {
    const message = Buffer.from(JSON.stringify(said));
    const length = Buffer.alloc(4);
    length.writeUInt32LE(message.length);
    const { stdout } = spawnSync(program, [origin ?? addon, "--parent-window=0"], { env: { ...env, OSINT_CASES: cases }, input: Buffer.concat([length, message]), timeout: 20_000, maxBuffer: 1 << 20 });
    return stdout.length > 4 && stdout.readUInt32LE(0) === stdout.length - 4 ? JSON.parse(stdout.subarray(4).toString()) : null;
  };
  const close = async () => {
    app.kill();
    await sleep(1000);
    rmSync(data, { recursive: true, force: true, maxRetries: 8, retryDelay: 250 });
  };
  try {
    let page;
    for (let i = 0; i < 80 && !page; i++) {
      await sleep(250);
      page = await fetch(`http://127.0.0.1:${port}/json`).then((r) => r.json()).then((l) => l.find((x) => x.type === "page"), () => undefined);
    }
    if (!page) throw new Error("the window did not open");
    const ws = new WebSocket(page.webSocketDebuggerUrl);
    await new Promise((r, x) => { ws.onopen = r; ws.onerror = () => x(new Error("could not connect to the window")); });
    const waiting = new Map();
    const logs = [];
    let id = 0;
    ws.onmessage = (m) => {
      const d = JSON.parse(m.data);
      if (d.id) { waiting.get(d.id)?.r(d.result ?? {}); waiting.delete(d.id); }
      else if (d.method === "Log.entryAdded" || d.method === "Runtime.exceptionThrown") logs.push(JSON.stringify(d.params).slice(0, 900));
    };
    // Fail pending calls when the window is gone.
    ws.onclose = () => { for (const { x } of waiting.values()) x(new Error("the window is gone")); waiting.clear(); };
    const send = (method, params = {}) => new Promise((r, x) => {
      if (ws.readyState !== WebSocket.OPEN) return x(new Error("the window is gone"));
      waiting.set(++id, { r, x });
      ws.send(JSON.stringify({ id, method, params }));
    });
    const run = async (js) => {
      const r = await send("Runtime.evaluate", { expression: js, awaitPromise: true, returnByValue: true });
      if (r.exceptionDetails) throw new Error(`page script failed: ${JSON.stringify(r.exceptionDetails).slice(0, 900)}`);
      return r.result?.value;
    };
    const picture = async () => Buffer.from((await send("Page.captureScreenshot")).data, "base64");
    await send("Log.enable");
    await send("Runtime.enable");
    // Same as the close button.
    const askToClose = () => spawnSync("powershell.exe", ["-NoProfile", "-ExecutionPolicy", "Bypass", "-File", path.join(import.meta.dirname, "close-window.ps1"), "-Process", String(app.pid)], { encoding: "utf8" }).stdout.trim() === "True";
    /** Answers a native dialog, or closes it without a button. Returns its text and buttons. */
    const answer = (title, button = "", picture = "") => {
      // Passed through the environment, as non-ASCII arguments get garbled.
      const script = `& ${JSON.stringify(path.join(import.meta.dirname, "system-question.ps1")).replaceAll("\\\\", "\\")} -Process ${app.pid} -Title $env:Q_TITLE -Button $env:Q_BUTTON -Picture $env:Q_PICTURE`;
      const r = spawnSync("powershell.exe", ["-NoProfile", "-ExecutionPolicy", "Bypass", "-Command", script], { encoding: "utf8", env: { ...process.env, Q_TITLE: title, Q_BUTTON: button, Q_PICTURE: picture } });
      if (r.status !== 0 || !r.stdout.trim()) throw new Error(`the question could not be answered: ${r.stderr.slice(0, 600)}`);
      return JSON.parse(Buffer.from(r.stdout.trim(), "base64").toString("utf8"));
    };
    /** Picks a folder in the native dialog, or cancels it without one. */
    const pickFolder = (title, folder = "") => {
      const script = `& ${JSON.stringify(path.join(import.meta.dirname, "system-folder.ps1")).replaceAll("\\\\", "\\")} -Process ${app.pid} -Title $env:Q_TITLE -Folder $env:Q_FOLDER`;
      const r = spawnSync("powershell.exe", ["-NoProfile", "-ExecutionPolicy", "Bypass", "-Command", script], { encoding: "utf8", env: { ...process.env, Q_TITLE: title, Q_FOLDER: folder } });
      if (r.status !== 0) throw new Error(`the folder could not be picked: ${r.stderr.slice(0, 600)}`);
    };
    const isOpen = () => app.exitCode === null && app.signalCode === null;
    return { send, run, picture, logs, close, askToClose, answer, pickFolder, data, isOpen, fromBrowser };
  } catch (e) {
    await close();
    throw e;
  }
}
