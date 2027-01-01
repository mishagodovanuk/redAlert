// Wrapper around sigma.js. Nothing else imports the library.
import { layerImage } from "@sigma/node-image";
import Graph from "graphology";
import { useEffect, useRef } from "react";
import Sigma from "sigma";
import { extremityArrow, layerDashed, layerFill, pathLine, sdfCircle, sdfSquare } from "sigma/rendering";
import type { Confidence } from "@osint/client";
import { type Dye, type Marks, type Palette, colourOf, dyeOf, icon, radiusOf, readPalette, short } from "./icons";
import type { Point } from "./place";

export type ViewNode = { key: string; type: string; group: boolean; hub: boolean; label: string; x: number; y: number; marks: Marks; dim: boolean; /** What its colour says, if not the type. */ dye: Dye | null; /** How large it is, if that says something. */ size: number | null };
export type ViewLine = { key: string; from: string; to: string; confidence: Confidence; label: string; dim: boolean };
export type Rect = { x: number; y: number; w: number; h: number };

export type Handle = {
  fit(keys?: ReadonlySet<string>, atOnce?: boolean): void;
  /** Refits if something is out of view, unless the user has moved the camera since the last fit. */
  follow(): void;
  zoom(by: number): void;
  centre(p: Point): void;
  /** Screen to graph coordinates. */
  at(clientX: number, clientY: number): Point;
  visible(): Rect;
  /** Called on camera moves and node drags. */
  watch(seen: () => void): () => void;
  dots(): { x: number; y: number; colour: string; lit: boolean }[];
};

export type Props = {
  nodes: ViewNode[];
  lines: ViewLine[];
  selected: ReadonlySet<string>;
  line: string | null;
  /** Highlighted path. Overrides the highlighting of the selection. */
  trail: ReadonlySet<string> | null;
  /** Changes with the theme. */
  look: string;
  locked: boolean;
  onPick(key: string, add: boolean): void;
  onOpen(key: string): void;
  onLine(key: string): void;
  onClear(): void;
  onMenu(key: string, x: number, y: number): void;
  onMove(moves: { key: string; dx: number; dy: number }[]): void;
  onReady(handle: Handle | null): void;
  onFail(): void;
};

type N = { x: number; y: number; size: number; label: string; image: string; ringed: string; square: boolean; hub: boolean; dot: string; dim: boolean };
type E = { confidence: Confidence; label: string; dim: boolean };
type NS = { selected: boolean; lit: boolean };
type ES = { lit: boolean; picked: boolean; named: boolean };
type GS = { focus: boolean };

/** About one pixel per graph unit at zoom 1. Fixed bounding box, so new nodes don't shift the view. */
const FRAME = 1000;
/** Undated while a time filter is active. */
const DIM = 0.4;
/** Limit for visible edge labels. */
const NAMED = 14;

function stylesFor(p: Palette) {
  return {
    nodes: [
      {
        x: { attribute: "x" }, y: { attribute: "y" },
        size: { attribute: "size" },
        color: p.canvas,
        // oxlint-disable-next-line unicorn/no-thenable -- the drawing library names it so
        shape: { whenData: "square", then: "square", else: "circle" },
        image: (a: N, s: NS) => (s.selected ? a.ringed : a.image),
        opacity: (a: N, s: NS, g: GS) => (g.focus && !s.lit ? 0.18 : a.dim && !s.selected ? DIM : 1),
        label: { attribute: "label" },
        labelColor: p.ink,
        labelSize: (a: N) => (a.hub || a.square ? 12.5 : 11),
        labelFont: '"Segoe UI Variable Text", "Segoe UI", system-ui, sans-serif',
        labelPosition: "below",
        labelBackgroundColor: p.canvas,
        labelBackgroundPadding: 1,
        labelVisibility: (_: N, s: NS & { isHovered: boolean }, g: GS) => (s.isHovered || s.selected ? "visible" : g.focus && !s.lit ? "hidden" : "auto"),
        zIndex: (_: N, s: NS) => (s.selected ? 2 : s.lit ? 1 : 0),
        cursor: "pointer",
        backdropVisibility: "hidden"
      }
    ],
    edges: [
      {
        path: "straight", head: "arrow",
        // Same colour for all, the dash pattern shows the confidence.
        color: (_: E, s: ES) => (s.lit || s.picked ? p.thread : p.edge),
        size: (_: E, s: ES & { isHovered: boolean }) => (s.picked || s.isHovered ? 3 : s.lit ? 1.9 : 1.2),
        opacity: (a: E, s: ES, g: GS) => (g.focus && !s.lit && !s.picked ? 0.18 : a.dim && !s.picked ? DIM : 1),
        label: { attribute: "label" },
        labelColor: p.thread, labelSize: 11, labelPosition: "over",
        labelBackgroundColor: p.canvas, labelBackgroundPadding: 2,
        labelVisibility: (_: E, s: ES & { isHovered: boolean }) => (s.named || s.picked || s.isHovered ? "visible" : "hidden"),
        zIndex: (_: E, s: ES) => (s.lit || s.picked ? 1 : 0),
        cursor: "pointer"
      },
      // Sigma draws nothing for a gap of 0, so a solid line is one very long dash, centred by `shift`.
      { matchData: "confidence", cases: { confirmed: { dash: 1e6, gap: 1, shift: 5e5 }, likely: { dash: 8, gap: 5, shift: 0 }, possible: { dash: 2, gap: 4, shift: 0 } } }
    ],
    stage: { cursor: "grab" }
  };
}

function create(box: HTMLElement, graph: Graph<N, E>) {
  return new Sigma<N, E>(graph, box, {
    primitives: {
      nodes: { shapes: [sdfCircle(), sdfSquare()], layers: [layerFill(), layerImage({ imageAttribute: "image", drawingMode: "image", padding: 0 })] },
      edges: {
        paths: [pathLine()],
        extremities: [extremityArrow()],
        variables: { dash: { type: "number", default: 10 }, gap: { type: "number", default: 0 }, shift: { type: "number", default: 0 } },
        layers: [layerDashed({ dashSize: { attribute: "dash", default: 10 }, gapSize: { attribute: "gap", default: 0 }, dashOffset: { attribute: "shift", default: 0 } })]
      }
    },
    customNodeState: { selected: false, lit: false },
    customEdgeState: { lit: false, picked: false, named: false },
    customGraphState: { focus: false },
    settings: {
      itemSizesReference: "positions", autoRescale: true, minNodeSize: 1.5, minEdgeThickness: 0.6, stagePadding: 0,
      labelRenderedSizeThreshold: 7, labelDensity: 2.5, labelGridCellSize: 110, hideLabelsOnMove: false,
      renderEdgeLabels: true, enableEdgeEvents: true, enableNodeDrag: true, minCameraRatio: 0.02, maxCameraRatio: 60, zoomDuration: 120
    }
  } as never);
}

const still = () => matchMedia("(prefers-reduced-motion: reduce)").matches;

export function GraphView(props: Props) {
  const box = useRef<HTMLDivElement>(null);
  const now = useRef(props);
  now.current = props;
  const parts = useRef<{ graph: Graph<N, E>; sigma: Sigma<N, E>; palette: Palette } | null>(null);

  useEffect(() => {
    const el = box.current;
    if (!el) return;
    const graph = new Graph<N, E>({ multi: true });
    let sigma: Sigma<N, E>;
    try {
      sigma = create(el, graph);
    } catch {
      now.current.onFail();
      return;
    }
    sigma.setCustomBBox({ x: [-FRAME / 2, FRAME / 2], y: [-FRAME / 2, FRAME / 2] });
    // Sigma binds its picking texture to whichever unit is active, and the icon program samples that unit
    // until its first image is loaded. Activate an unused one.
    const gl = sigma.getWebGLContext();
    const spare = gl.TEXTURE0 + gl.getParameter(gl.MAX_COMBINED_TEXTURE_IMAGE_UNITS) - 1;
    sigma.on("beforeRender", () => gl.activeTexture(spare));
    parts.current = { graph, sigma, palette: readPalette() };
    const camera = sigma.getCamera();
    const go = (to: { x?: number; y?: number; ratio?: number }, atOnce = false) => {
      if (atOnce || still()) camera.setState(to);
      else void camera.animate(to, { duration: 260 });
    };
    // Target of the last fit and the end of its animation.
    let fitted: { x: number; y: number; ratio: number; until: number } | null = null;
    const handle: Handle = {
      follow() {
        if (!fitted) return;
        const at = camera.getState();
        const near = (a: number, b: number) => Math.abs(a - b) < 1e-6;
        const moving = performance.now() < fitted.until;
        if (!moving && !(near(at.x, fitted.x) && near(at.y, fitted.y) && near(at.ratio, fitted.ratio))) return;
        const { x, y, w, h } = handle.visible();
        const edge = 30 * w / sigma.getDimensions().width;
        const out = graph.someNode((_, a) => a.x < x + edge || a.x > x + w - edge || -a.y < y + edge || -a.y > y + h - edge);
        if (out || moving) handle.fit();
      },
      fit(keys, atOnce) {
        const all = [...(keys?.size ? keys : graph.nodes())].filter((k) => graph.hasNode(k)).map((k) => graph.getNodeAttributes(k));
        if (!all.length) return;
        let [x1, y1, x2, y2] = [Infinity, Infinity, -Infinity, -Infinity];
        for (const p of all) {
          x1 = Math.min(x1, p.x); x2 = Math.max(x2, p.x);
          y1 = Math.min(y1, p.y); y2 = Math.max(y2, p.y);
        }
        const { width, height } = sigma.getDimensions();
        const wanted = Math.min(1.25, width / (x2 - x1 + 170), height / (y2 - y1 + 150));
        const c = sigma.graphToFramedGraph({ x: (x1 + x2) / 2, y: (y1 + y2) / 2 });
        const to = { x: c.x, y: c.y, ratio: camera.getState().ratio * sigma.getGraphToViewportRatio() / wanted };
        fitted = keys?.size ? null : { ...to, until: performance.now() + (atOnce ? 0 : 300) };
        go(to, atOnce);
      },
      zoom: (by) => go({ ratio: camera.getState().ratio / by }),
      centre(p) {
        const c = sigma.graphToFramedGraph({ x: p.x, y: -p.y });
        camera.setState({ x: c.x, y: c.y });
      },
      at(clientX, clientY) {
        const r = el.getBoundingClientRect();
        const p = sigma.viewportToGraph({ x: clientX - r.left, y: clientY - r.top });
        return { x: p.x, y: -p.y };
      },
      visible() {
        const { width, height } = sigma.getDimensions();
        const a = sigma.viewportToGraph({ x: 0, y: 0 });
        const b = sigma.viewportToGraph({ x: width, y: height });
        return { x: a.x, y: -a.y, w: b.x - a.x, h: a.y - b.y };
      },
      watch(seen) {
        sigma.on("afterRender", seen);
        return () => { sigma.off("afterRender", seen); };
      },
      dots: () => graph.mapNodes((key, a) => ({ x: a.x, y: -a.y, colour: a.dot, lit: now.current.selected.has(key) }))
    };

    const adding = (e: MouseEvent | TouchEvent) => "ctrlKey" in e && (e.ctrlKey || e.shiftKey || e.metaKey);
    sigma.on("clickNode", ({ node, event }) => now.current.onPick(node, adding(event.original)));
    sigma.on("clickNodeLabel", ({ node, event }) => now.current.onPick(node, adding(event.original)));
    const open = (e: { node: string; preventSigmaDefault(): void }) => {
      e.preventSigmaDefault();
      now.current.onOpen(e.node);
    };
    sigma.on("doubleClickNode", open);
    sigma.on("doubleClickNodeLabel", open);
    sigma.on("clickEdge", ({ edge }) => now.current.onLine(edge));
    sigma.on("clickStage", ({ event }) => { if (!adding(event.original)) now.current.onClear(); });
    const menuFor = ({ node, event }: { node: string; event: { original: MouseEvent | TouchEvent } }) => {
      if ("clientX" in event.original) now.current.onMenu(node, event.original.clientX, event.original.clientY);
    };
    sigma.on("rightClickNode", menuFor);
    sigma.on("rightClickNodeLabel", menuFor);

    let before = new Map<string, Point>();
    sigma.setSetting("getDraggedNodes", (key) => (now.current.selected.has(key) ? [...now.current.selected].filter((k) => graph.hasNode(k)) : [key]));
    sigma.on("nodeDragStart", ({ allDraggedNodes }) => {
      before = new Map(allDraggedNodes.map((k) => [k, { x: graph.getNodeAttribute(k, "x"), y: graph.getNodeAttribute(k, "y") }]));
    });
    sigma.on("nodeDragEnd", ({ allDraggedNodes }) => {
      const moves = allDraggedNodes.flatMap((key) => {
        const p = before.get(key);
        if (!p) return [];
        const dx = graph.getNodeAttribute(key, "x") - p.x;
        const dy = p.y - graph.getNodeAttribute(key, "y");
        return Math.hypot(dx, dy) > 1 ? [{ key, dx, dy }] : [];
      });
      if (moves.length) now.current.onMove(moves);
    });
    const menu = (e: Event) => e.preventDefault();
    el.addEventListener("contextmenu", menu);
    now.current.onReady(handle);
    return () => {
      el.removeEventListener("contextmenu", menu);
      now.current.onReady(null);
      parts.current = null;
      sigma.kill();
    };
  }, []);

  const { nodes, lines, selected, line, trail, look, locked } = props;

  // Theme.
  useEffect(() => {
    const p = parts.current;
    if (!p) return;
    p.palette = readPalette();
    p.sigma.setStyles(stylesFor(p.palette) as never);
  }, [look]);

  // Diff nodes and edges instead of rebuilding.
  useEffect(() => {
    const p = parts.current;
    if (!p) return;
    const { graph, palette } = p;
    const keep = new Set(nodes.map((n) => n.key));
    const keepLines = new Set(lines.map((l) => l.key));
    for (const e of graph.edges()) if (!keepLines.has(e)) graph.dropEdge(e);
    for (const n of graph.nodes()) if (!keep.has(n)) graph.dropNode(n);
    for (const n of nodes) {
      const a: N = {
        x: n.x, y: -n.y,
        size: radiusOf(n),
        label: short(n.label),
        image: icon(n.type, n.group ? "group" : n.hub ? "hub" : "plain", palette, n.marks, n.dye),
        ringed: icon(n.type, n.group ? "group-selected" : "selected", palette, n.marks, n.dye),
        square: n.group, hub: n.hub, dot: n.dye ? (dyeOf(n.dye, palette) ?? palette.edge) : colourOf(n.type, palette.dark), dim: n.dim
      };
      if (!graph.hasNode(n.key)) {
        graph.addNode(n.key, a);
        continue;
      }
      const old = graph.getNodeAttributes(n.key);
      if ((Object.keys(a) as (keyof N)[]).some((k) => old[k] !== a[k])) graph.replaceNodeAttributes(n.key, a);
    }
    for (const l of lines) {
      const a: E = { confidence: l.confidence, label: l.label, dim: l.dim };
      if (!graph.hasEdge(l.key)) graph.addDirectedEdgeWithKey(l.key, l.from, l.to, a);
      else if ((Object.keys(a) as (keyof E)[]).some((k) => graph.getEdgeAttribute(l.key, k) !== a[k])) graph.replaceEdgeAttributes(l.key, a);
    }
  }, [nodes, lines, look]);

  // Selection and its neighbourhood.
  useEffect(() => {
    const p = parts.current;
    if (!p) return;
    const { graph, sigma } = p;
    const s = sigma as unknown as Sigma<N, E, object, NS, ES, GS>;
    const lit = new Set<string>();
    const hot = new Set<string>();
    for (const k of selected) {
      if (!graph.hasNode(k)) continue;
      lit.add(k);
      graph.forEachEdge(k, (e, _a, from, to) => {
        if (trail && !trail.has(e)) return;
        hot.add(e);
        lit.add(from);
        lit.add(to);
      });
    }
    if (line && graph.hasEdge(line)) for (const k of graph.extremities(line)) lit.add(k);
    const focus = lit.size > 0 && lit.size < graph.order;
    const all = graph.nodes();
    const edges = graph.edges();
    s.setNodesState(all.filter((k) => !lit.has(k)), { selected: false, lit: false });
    s.setNodesState([...lit].filter((k) => !selected.has(k)), { selected: false, lit: true });
    s.setNodesState([...selected].filter((k) => lit.has(k)), { selected: true, lit: true });
    s.setEdgesState(edges.filter((k) => !hot.has(k) && k !== line), { lit: false, picked: false, named: false });
    s.setEdgesState([...hot].filter((k) => k !== line), { lit: true, picked: false, named: hot.size <= NAMED });
    if (line && graph.hasEdge(line)) s.setEdgesState([line], { lit: hot.has(line), picked: true, named: true });
    s.setGraphState({ focus });
  }, [selected, line, trail, nodes, lines]);

  useEffect(() => {
    parts.current?.sigma.setSetting("enableNodeDrag", !locked);
  }, [locked]);

  return <div ref={box} className="graph" data-testid="graph" />;
}
