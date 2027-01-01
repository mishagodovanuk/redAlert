// Runs the graph prototype in WebView2 and prints the measurements.
//
// Usage: node run-webview.mjs [screenshot folder]
import { createReadStream, writeFileSync } from "node:fs";
import http from "node:http";
import path from "node:path";
import { openDesktop, sleep } from "../../tools/desktop-window.mjs";

const files = { "/": ["index.html", "text/html"], "/bundle.js": ["dist/bundle.js", "text/javascript"] };
const server = http.createServer((q, s) => {
  if (q.method === "POST") { q.resume(); s.end(); return; }
  const f = files[q.url.split("?")[0]];
  if (!f) { s.statusCode = 404; s.end(); return; }
  s.setHeader("Content-Type", f[1]);
  createReadStream(path.join(import.meta.dirname, f[0])).pipe(s);
});
await new Promise((r) => server.listen(0, "127.0.0.1", r));
const shots = process.argv[2];
const w = await openDesktop();
try {
  for (const [name, query] of [["measure", ""], ["close", "close=0.05"]]) {
    await w.send("Page.navigate", { url: `http://127.0.0.1:${server.address().port}/?${query}` });
    let result;
    for (let i = 0; i < 120 && !result; i++) { await sleep(500); result = await w.run("window.__result").catch(() => undefined); }
    console.log(name, JSON.stringify(result ?? "no result after 60 s", null, 1));
    if (shots) writeFileSync(path.join(shots, `webview-${name}.png`), await w.picture());
  }
} finally {
  await w.close();
  server.closeAllConnections();
  server.close();
}