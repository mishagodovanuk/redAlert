// Prototype: is sigma.js fast enough for our graph? Not used by the app.
//
// Sigma's dashed edges draw nothing with a gap of 0, so a solid line is one very long dash, centred by
// "shift".
import Graph from "graphology";
import FA2 from "graphology-layout-forceatlas2/worker";
import Sigma from "sigma";
import { extremityArrow, layerDashed, layerFill, pathLine, sdfCircle } from "sigma/rendering";
import { layerImage } from "@sigma/node-image";

const Q = new URLSearchParams(location.search);
const N = +(Q.get("n") || 10000), M = +(Q.get("m") || 20000), TYPES = 14;
let seed = 42; const rnd = () => { seed = (seed * 1664525 + 1013904223) >>> 0; return seed / 4294967296; };
const COLORS = ["#1E7BA6", "#5A6FB8", "#6B5CA5", "#80701A", "#2F807D", "#A85A24", "#B5602A", "#B04A7E", "#2F7D5B", "#8C5A2B", "#5D6970", "#7D2048", "#22668A", "#9A6A00"];
const icon = i => "data:image/svg+xml;utf8," + encodeURIComponent(`<svg xmlns="http://www.w3.org/2000/svg" width="64" height="64" viewBox="0 0 24 24" fill="none" stroke="#fff" stroke-width="2"><circle cx="12" cy="12" r="${4 + (i % 5)}"/><path d="M${3 + i} 12h${18 - i}M12 ${3 + (i % 7)}v${16 - (i % 7)}"/></svg>`);
const ICONS = Array.from({ length: TYPES }, (_, i) => icon(i));

function make() {
  const g = new Graph({ multi: true }), hubs = Math.round(N / 80);
  for (let i = 0; i < N; i++) { const h = i % hubs, a = rnd() * 6.283, r = 30 + rnd() * 90, t = Math.floor(rnd() * TYPES), hx = Math.cos(h * 2.4) * Math.sqrt(h) * 190, hy = Math.sin(h * 2.4) * Math.sqrt(h) * 190; g.addNode(String(i), { x: i < hubs ? hx : hx + Math.cos(a) * r, y: i < hubs ? hy : hy + Math.sin(a) * r, size: i < hubs ? 16 : 11, color: COLORS[t], image: ICONS[t], label: `node-${i}.example` }); }
  for (let i = 0; i < M; i++) { const a = i < N ? i : Math.floor(rnd() * N), b = i < N ? i % hubs : rnd() < .8 ? (a % hubs) + hubs * Math.floor(rnd() * 70 + 1) : Math.floor(rnd() * N), c = rnd(); if (a !== b && g.hasNode(String(b))) g.addEdge(String(b), String(a), { conf: c < .6 ? "confirmed" : c < .85 ? "likely" : "possible" }); }
  return g;
}
const frame = () => new Promise(r => requestAnimationFrame(r));
async function measure(ms, step) { const d = []; await frame(); let last = await frame(); const t0 = last; for (;;) { step((last - t0) / ms); const t = await frame(); d.push(t - last); last = t; if (t - t0 > ms) break; } d.sort((a, b) => a - b); const s = d.reduce((a, b) => a + b, 0); return { fps: +(1000 * d.length / s).toFixed(1), median: +d[d.length >> 1].toFixed(1), p95: +d[Math.floor(d.length * .95)].toFixed(1), worst: +d.at(-1).toFixed(1) }; }

async function main() {
  const out = { n: N, ua: navigator.userAgent.match(/(Edg|Chrome)\/[\d.]+/g)?.join(" "), size: `${innerWidth}x${innerHeight}@${devicePixelRatio}`, visible: document.visibilityState };
  const gl = document.createElement("canvas").getContext("webgl2"), e = gl.getExtension("WEBGL_debug_renderer_info"); out.gpu = gl.getParameter(e ? e.UNMASKED_RENDERER_WEBGL : gl.RENDERER);
  let idle = 0; const T = performance.now(); while (performance.now() - T < 500) { await frame(); idle++; } out.screenHz = Math.round(idle * 2);
  const g = make(); out.edges = g.size;
  let t = performance.now();
  const sel = { node: null };
  const S = new Sigma(g, document.getElementById("c"), {
    primitives: { nodes: { shapes: [sdfCircle()], layers: [layerFill(), layerImage({ imageAttribute: "image", drawingMode: "background", padding: .2 })] },
      edges: { paths: [pathLine()], extremities: [extremityArrow()], variables: { dash: { type: "number", default: 10 }, gap: { type: "number", default: 0 }, shift: { type: "number", default: 0 } }, layers: [layerDashed({ dashSize: { attribute: "dash", default: 10 }, gapSize: { attribute: "gap", default: 0 }, dashOffset: { attribute: "shift", default: 0 } })] } },
    styles: {
      nodes: [{ x: { attribute: "x" }, y: { attribute: "y" }, size: { attribute: "size" }, color: { attribute: "color" }, image: { attribute: "image" }, label: { attribute: "label" } }],
      edges: [{ size: 1.2, color: "#9BAAB3", head: "arrow", path: "straight" }, { matchData: "conf", cases: { confirmed: { dash: 1e6, gap: 1, shift: 5e5 }, likely: { dash: 8, gap: 5 }, possible: { dash: 2, gap: 4 } } }]
    }
  });
  S.on?.("error", x => (out.error = String(x)));
  await frame(); await frame(); out.firstPaintMs = Math.round(performance.now() - t);
  await new Promise(r => setTimeout(r, 900)); // icons load
  const cam = S.getCamera(), base = cam.getState(), D = +(Q.get("ms") || 3500);
  if (Q.get("close")) { cam.setState({ ...base, ratio: +Q.get("close") }); await new Promise(r => setTimeout(r, 1500)); return out; }
  out.panAll = await measure(D, k => cam.setState({ ...base, x: base.x + Math.sin(k * 12) * .15, y: base.y + Math.cos(k * 9) * .1 }));
  out.zoom = await measure(D, k => cam.setState({ ...base, ratio: Math.pow(.04, (1 - Math.cos(k * 6.283)) / 2) }));
  out.panClose = await measure(D, k => cam.setState({ ...base, ratio: .12, x: base.x + Math.sin(k * 6) * .2 }));
  cam.setState(base); await frame();
  t = performance.now(); for (let i = 0; i < 1000; i++) { g.addNode("new" + i, { x: rnd() * 300, y: rnd() * 300, size: 5, color: COLORS[i % 14], image: ICONS[i % 14], label: "new-" + i }); g.addEdge("0", "new" + i, { conf: "likely" }); } out.add1000SyncMs = +(performance.now() - t).toFixed(1); let a = await frame(), worst = 0; for (let i = 0; i < 12; i++) { const b = await frame(); worst = Math.max(worst, b - a); a = b; } out.add1000WorstFrameMs = +worst.toFixed(1);
  const L = new FA2(g, { settings: { barnesHutOptimize: true, gravity: .05, scalingRatio: 20, slowDown: 20 } }); L.start(); out.layoutRunning = await measure(D, () => {}); L.stop(); L.kill();
  out.heapMB = Math.round((performance.memory?.usedJSHeapSize || 0) / 1048576);
  if (Q.get("shot")) { cam.setState({ ...base, ratio: .08 }); await new Promise(r => setTimeout(r, 400)); }
  return out;
}
main().catch(x => ({ failed: String(x?.stack || x) })).then(r => { document.getElementById("o").textContent = JSON.stringify(r, null, 1); window.__result = r; return fetch("/result", { method: "POST", body: JSON.stringify(r) }); });
