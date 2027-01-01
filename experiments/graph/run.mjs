// Runs the graph prototype in Edge and prints the measurements.
//
// Usage: node run.mjs [low|high] [query]
import http from "node:http"; import fs from "node:fs"; import os from "node:os"; import path from "node:path"; import { spawn } from "node:child_process";
const gpu = process.argv[2] || "high", q = process.argv[3] || "", here = import.meta.dirname, tmp = fs.mkdtempSync(path.join(os.tmpdir(), "graph-exp-"));
const files = { "/": ["index.html", "text/html"], "/bundle.js": ["dist/bundle.js", "text/javascript"] };
let edge;
const srv = http.createServer((rq, rs) => {
  if (rq.method === "POST") { let b = ""; rq.on("data", d => b += d); rq.on("end", () => { console.log(b); rs.end(); edge.kill(); srv.close(); setTimeout(() => { fs.rmSync(tmp, { recursive: true, force: true, maxRetries: 5 }); process.exit(); }, 800); }); return; }
  const f = files[rq.url.split("?")[0]]; if (!f) { rs.statusCode = 404; return rs.end(); } rs.setHeader("Content-Type", f[1]); fs.createReadStream(path.join(here, f[0])).pipe(rs);
}).listen(0, "127.0.0.1", () => {
  edge = spawn("C:\\Program Files (x86)\\Microsoft\\Edge\\Application\\msedge.exe", [`--user-data-dir=${tmp}`, "--no-first-run", "--disable-extensions", "--disable-sync", "--enable-precise-memory-info", "--disable-backgrounding-occluded-windows", "--disable-features=CalculateNativeWinOcclusion", gpu === "low" ? "--force_low_power_gpu" : "--force_high_performance_gpu", "--window-size=1440,900", `--app=http://127.0.0.1:${srv.address().port}/?${q}`]);
});
setTimeout(() => { console.log("no result after 60 s"); edge?.kill(); process.exit(1); }, 60000);
