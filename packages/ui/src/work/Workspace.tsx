import type { Position } from "@osint/client";
import { type DragEvent, type KeyboardEvent, lazy, type PointerEvent, Suspense, useCallback, useEffect, useMemo, useState } from "react";
import * as act from "../app/actions";
import { coloursOf, drawnOf, get, inGraph, MAIN, PANEL, RESULTS, set, shownOf, sightOf, useApp } from "../app/state";
import { useT } from "../app/text";
import { GraphView, type Handle, type ViewLine, type ViewNode } from "../graph/GraphView";
import { show } from "../graph/picture";
import { Minimap } from "../graph/Minimap";
import { linkCounts, sizeFor, tintOf } from "../graph/views";
import { Icon, useDark } from "../parts/parts";
import { Details } from "./Details";
import { type LayoutName, LAYOUTS } from "./layouts";
import { Look } from "./Look";
import { LookupMenu } from "./LookupMenu";
import { LastVisit } from "./Pages";
import { Palette, TYPE_DRAG } from "./Palette";
import { StatusBar } from "./StatusBar";
import { OwnersView } from "./Owners";
import { TableView } from "./TableView";
import { Timeline } from "./Timeline";

/** Lazy because of the large world map. */
const MapView = lazy(() => import("../map/MapView").then((m) => ({ default: m.MapView })));

/** Degree from which nodes are drawn larger. */
const HUB = 8;

/** Graph handle for components outside the tree, e.g. the command bar. */
export const screen: { graph: Handle | null; next: ReadonlySet<string> | undefined } = { graph: null, next: undefined };
/** Moves the camera to these nodes, now or when the graph is mounted. */
export function goTo(keys: ReadonlySet<string>): void {
  if (screen.graph) screen.graph.fit(keys);
  else screen.next = keys;
}

export function Workspace() {
  const readOnly = useApp((s) => s.info?.read_only ?? false);
  const name = useApp((s) => s.info?.name);
  const view = useApp((s) => s.view);
  const panels = useApp((s) => s.panels);
  const timeline = useApp((s) => s.timeline);
  const reading = useApp((s) => s.finding?.is === "insights" && s.findingOpen && !s.line && s.panels.right);
  const t = useT();
  const [handle, setHandle] = useState<Handle | null>(null);
  const [noGraph, setNoGraph] = useState(false);
  const dark = useDark();
  const ready = useCallback((h: Handle | null) => {
    screen.graph = h;
    setHandle(h);
  }, []);
  const fail = useCallback(() => {
    setNoGraph(true);
    set({ view: "table" });
  }, []);
  return (
    <div id="work">
      <Toolbar readOnly={readOnly} />
      <div id="mid" style={{ gridTemplateColumns: `${panels.left ? `${panels.leftWidth}px 0` : ""} minmax(var(--middle, 0px), 1fr) ${panels.right ? `0 ${panels.rightWidth}px` : ""}` }}>
        {panels.left ? <><Palette readOnly={readOnly} /><Splitter side="left" /></> : null}
        <main id="center" aria-label={name}>
          <div id="tabs">
            <PanelButton side="left" />
            <Graphs readOnly={readOnly} />
            <div className="views">
              <div role="group" id="views" aria-label={t("view.label")} className="row">
                {(["graph", "table", "map", "owners"] as const).map((v) => (
                  <button type="button" key={v} className="quiet" aria-pressed={view === v} disabled={v === "graph" && noGraph} onClick={() => set({ view: v })}>{t(`view.${v}`)}</button>
                ))}
              </div>
              <button type="button" className="quiet" id="time-button" aria-pressed={timeline} title={t("time.hint")} onClick={() => void act.showTimeline(!timeline)}>{t("time.title")}</button>
              <button type="button" className="quiet" id="insights-open" aria-pressed={reading} title={t("insights.hint")} onClick={() => (reading ? act.selectNothing() : act.work({ is: "insights" }))}>{t("insights.title")}</button>
              <PanelButton side="right" />
            </div>
          </div>
          <Notices readOnly={readOnly} noGraph={noGraph} />
          <div id="stage">
            {view === "graph" ? <Stage dark={dark} handle={handle} onReady={ready} onFail={fail} readOnly={readOnly} />
              : view === "map" ? <Suspense fallback={<div className="v" aria-busy="true" />}><MapView /></Suspense> : view === "owners" ? <OwnersView /> : <TableView />}
            <Empty readOnly={readOnly} />
          </div>
          {timeline ? <Timeline /> : null}
        </main>
        {panels.right ? (
          <>
            <Splitter side="right" />
            <aside id="side" aria-label={t("details.label")}>
              {view === "graph" && handle ? <Minimap handle={handle} look={String(dark)} label={t("graph.minimap")} /> : null}
              <Details />
            </aside>
          </>
        ) : null}
      </div>
      <StatusBar />
      <LookupMenu />
    </div>
  );
}

/** Graph tabs, main graph first. */
function Graphs({ readOnly }: { readOnly: boolean }) {
  const t = useT();
  const graphs = useApp((s) => s.graphs);
  const graph = useApp((s) => s.graph);
  const keys = (e: KeyboardEvent<HTMLElement>) => {
    const step = e.key === "ArrowRight" ? 1 : e.key === "ArrowLeft" ? -1 : 0;
    if (!step) return;
    e.preventDefault();
    const all = [...e.currentTarget.querySelectorAll<HTMLElement>("[role=tab]")];
    const next = all[(all.indexOf(document.activeElement as HTMLElement) + step + all.length) % all.length];
    next?.focus();
    next?.click();
  };
  const current = graphs.find((g) => g.id === graph && g.id !== MAIN);
  return (
    <>
      <div role="tablist" id="graphs" aria-label={t("graphs.label")} onKeyDown={keys}>
        {graphs.map((g) => {
          const on = g.id === graph;
          return (
            <button type="button" key={g.id} role="tab" className="t clip" aria-selected={on} tabIndex={on ? 0 : -1} title={g.id === MAIN ? t("graphs.main_hint") : g.name}
              onClick={() => void act.showGraph(g.id)} onDoubleClick={() => { if (g.id !== MAIN && !readOnly) set({ ask: { is: "graph", graph: g } }); }}>
              {g.id === MAIN ? t("graphs.main") : g.name}
            </button>
          );
        })}
      </div>
      {readOnly ? null : (
        <div className="row">
          {current ? <button type="button" className="quiet" id="edit-graph" aria-haspopup="dialog" aria-label={t("graphs.edit", { name: current.name })} title={t("graphs.edit", { name: current.name })} onClick={() => set({ ask: { is: "graph", graph: current } })}><Icon name="more" /></button> : null}
          <button type="button" className="quiet" id="new-graph" aria-haspopup="dialog" aria-label={t("graphs.new")} title={t("graphs.new")} onClick={() => set({ ask: { is: "put", ids: [...get().selected] } })}><Icon name="plus" /></button>
        </div>
      )}
      <span className="grow" />
    </>
  );
}

/** Panel resizer, with keyboard support. */
function Splitter({ side }: { side: "left" | "right" }) {
  const t = useT();
  const name = `${side}Width` as const;
  const width = useApp((s) => s.panels[name]);
  const grow = side === "left" ? 1 : -1;
  const drag = (e: PointerEvent<HTMLElement>) => {
    const el = e.currentTarget;
    const from = e.clientX;
    el.setPointerCapture(e.pointerId);
    const move = (m: globalThis.PointerEvent) => act.setPanels({ [name]: width + (m.clientX - from) * grow });
    const end = () => el.removeEventListener("pointermove", move);
    el.addEventListener("pointermove", move);
    el.addEventListener("lostpointercapture", end, { once: true });
  };
  return (
    <div role="separator" className={`split ${side}`} tabIndex={0} aria-orientation="vertical" aria-label={t(`panel.${side}_width`)} aria-valuenow={width} aria-valuemin={PANEL.min} aria-valuemax={PANEL.max}
      onPointerDown={drag} onKeyDown={(e) => {
        const step = e.key === "ArrowRight" ? 16 : e.key === "ArrowLeft" ? -16 : 0;
        if (!step) return;
        e.preventDefault();
        act.setPanels({ [name]: width + step * grow });
      }} />
  );
}

function PanelButton({ side }: { side: "left" | "right" }) {
  const t = useT();
  const on = useApp((s) => s.panels[side]);
  return <button type="button" className="quiet panel" aria-pressed={on} aria-label={t(`panel.${side}`)} title={t(`panel.${side}`)} onClick={() => act.setPanels({ [side]: !on })}><Icon name={`panel_${side}`} /></button>;
}

function Notices({ readOnly, noGraph }: { readOnly: boolean; noGraph: boolean }) {
  const t = useT();
  const offline = useApp((s) => s.offline);
  return (
    <>
      {readOnly ? <p className="strip" role="status">{t("notice.read_only")}</p> : null}
      {offline ? <p className="strip" role="status">{t("notice.offline")}</p> : null}
      {noGraph ? <p className="strip bad" role="status">{t("notice.no_graph")}</p> : null}
      {readOnly ? null : <LastVisit />}
    </>
  );
}

function Empty({ readOnly }: { readOnly: boolean }) {
  const t = useT();
  const loading = useApp((s) => s.loading);
  const empty = useApp((s) => inGraph(s).size === 0);
  const main = useApp((s) => s.graph === MAIN);
  if (loading) {
    return (
      <div className="over" role="status">
        <div><h2>{t("case.opening")}</h2>{loading.total ? <><progress max={loading.total} value={loading.done} /><p className="num">{t("case.reading", loading)}</p></> : null}</div>
      </div>
    );
  }
  if (!empty) return null;
  return (
    <div className="over">
      <div>
        <h2>{t(main ? "empty.title" : "graphs.empty_title")}</h2>
        <p>{t(main ? "empty.text" : "graphs.empty_text")}</p>
        {readOnly ? null : <button type="button" className="btn main" onClick={() => set({ ask: { is: "add" } })}>{t("add.open")}</button>}
      </div>
    </div>
  );
}

function Toolbar({ readOnly }: { readOnly: boolean }) {
  const t = useT();
  const info = useApp((s) => s.info);
  const frozen = useApp((s) => s.frozen);
  const confirmedOnly = useApp((s) => s.confirmedOnly);
  const results = useApp((s) => s.results);
  const grouped = useApp((s) => s.opened.size + s.takenOut.size > 0);
  const [working, setWorking] = useState(false);
  const layout = (how: LayoutName) => {
    setWorking(true);
    void LAYOUTS[how]().finally(() => setWorking(false));
  };
  return (
    <div id="tools" role="toolbar" aria-label={t("tool.label")}>
      <div className="grp">
        <button type="button" className="quiet" disabled={readOnly || !info?.undo} title={t("tool.keys", { keys: "Ctrl Z" })} onClick={() => void act.travel(true)}>{t("tool.undo")}</button>
        <button type="button" className="quiet" disabled={readOnly || !info?.redo} title={t("tool.keys", { keys: "Ctrl Y" })} onClick={() => void act.travel(false)}>{t("tool.redo")}</button>
      </div>
      <div className="grp" role="group" aria-label={t("tool.select")}>
        <button type="button" className="quiet" title={t("tool.keys", { keys: "Ctrl A" })} onClick={act.selectAll}>{t("tool.all")}</button>
        <button type="button" className="quiet" title={t("tool.keys", { keys: "Esc" })} onClick={() => act.select([])}>{t("tool.none")}</button>
        <button type="button" className="quiet" onClick={act.invert}>{t("tool.invert")}</button>
        <button type="button" className="quiet" onClick={act.selectNeighbours}>{t("tool.neighbours")}</button>
        <SelectMore />
      </div>
      <div className="grp">
        <label title={t("tool.layout_hint")}>{t("tool.layout")}
          <select value="" disabled={readOnly || frozen || working} onChange={(e) => layout(e.target.value as LayoutName)}>
            <option value="" disabled>{t(working ? "tool.layout_working" : "tool.choose")}</option>
            {(Object.keys(LAYOUTS) as LayoutName[]).map((l) => <option key={l} value={l}>{t(`tool.${l}`)}</option>)}
          </select>
        </label>
        <button type="button" className="quiet" aria-pressed={frozen} title={t("tool.freeze_hint")} onClick={() => { set({ frozen: !frozen }); act.say(frozen ? "say.unfrozen" : "say.frozen"); }}>{t("tool.freeze")}</button>
        {grouped ? <button type="button" className="quiet" onClick={act.closeCollections}>{t("tool.regroup")}</button> : null}
      </div>
      <div className="grp">
        <label title={t("tool.results_hint")}>{t("tool.results")}
          <select value={results} onChange={(e) => act.setNumber("results", Number(e.target.value))}>
            {RESULTS.map((n) => <option key={n} value={n}>{t.number(n)}</option>)}
          </select>
        </label>
      </div>
      <div className="grp">
        <button type="button" className="quiet" aria-pressed={confirmedOnly} onClick={() => { act.showConfirmed(!confirmedOnly); act.say(confirmedOnly ? "say.all_links" : "say.confirmed_only"); }}>{t("tool.confirmed_only")}</button>
      </div>
      <div className="grp">
        <button type="button" className="quiet" aria-haspopup="dialog" disabled={readOnly} title={t("tool.import_hint")} onClick={() => set({ ask: { is: "import_table" } })}>{t("tool.import")}</button>
        <button type="button" className="quiet" aria-haspopup="dialog" disabled={readOnly} title={t("tool.files_hint")} onClick={() => set({ ask: { is: "files", files: [], more: 0 } })}>{t("tool.files")}</button>
        <button type="button" className="quiet" aria-haspopup="dialog" title={t("tool.export_hint")} onClick={() => set({ ask: { is: "export" } })}>{t("tool.export")}</button>
        <button type="button" className="quiet" id="open-report" title={t("tool.report_hint")} onClick={() => act.go("report")}>{t("tool.report")}</button>
      </div>
    </div>
  );
}

function SelectMore() {
  const t = useT();
  const inside = useApp(inGraph);
  const links = useApp((s) => s.links);
  const { types, relations } = useMemo(() => {
    const named = (list: Iterable<string>, of: "type" | "relation") => [...new Set(list)].map((id) => ({ id, name: t.named(of, id) })).toSorted((a, b) => a.name.localeCompare(b.name));
    return {
      types: named([...inside.values()].map((e) => e.type), "type"),
      relations: named([...links.values()].flatMap((l) => (inside.has(l.from) && inside.has(l.to) ? [l.relation] : [])), "relation")
    };
  }, [inside, links, t]);
  const pick = (what: string) => {
    if (what === "parents") act.selectParents();
    else if (what === "children") act.selectChildren();
    else if (what === "leaves") act.selectLeaves();
    else if (what.startsWith("t:")) act.selectType(what.slice(2));
    else act.selectRelation(what.slice(2));
  };
  return (
    <select id="select-more" value="" aria-label={t("tool.more_hint")} title={t("tool.more_hint")} onChange={(e) => pick(e.target.value)}>
      <option value="" disabled>{t("tool.more")}</option>
      {(["parents", "children", "leaves"] as const).map((k) => <option key={k} value={k}>{t(`tool.${k}`)}</option>)}
      {types.length ? <optgroup label={t("tool.by_type")}>{types.map((x) => <option key={x.id} value={`t:${x.id}`}>{x.name}</option>)}</optgroup> : null}
      {relations.length ? <optgroup label={t("tool.by_relation")}>{relations.map((x) => <option key={x.id} value={`r:${x.id}`}>{x.name}</option>)}</optgroup> : null}
    </select>
  );
}

function Stage({ dark, handle, onReady, onFail, readOnly }: { dark: boolean; handle: Handle | null; onReady: (h: Handle | null) => void; onFail: () => void; readOnly: boolean }) {
  const t = useT();
  const s = useApp();
  const shown = drawnOf(s);
  // Undated only matters while a range is selected.
  const unsure = s.range ? sightOf(s) : null;
  const { places, entities, graph, colourBy, sizeBy } = s;
  const colours = coloursOf(s);
  const counts = useMemo(() => (sizeBy === "same" ? null : linkCounts(sizeBy, shown.nodes, shown.lines)), [shown, sizeBy]);
  const most = useMemo(() => (counts ? [...counts.values()].reduce((a, b) => Math.max(a, b), 0) : null), [counts]);

  const nodes = useMemo<ViewNode[]>(() => shown.nodes.flatMap((n) => {
    const group = n.key.startsWith("c");
    // A collection uses the position of its oldest member, which is stable.
    const p = places.get(Number(group ? n.key.slice(1) : n.key));
    if (!p) return [];
    const marks = { note: false, tag: false, unsure: false, shared: false };
    for (const m of n.members) {
      const e = entities.get(m);
      if (!e) continue;
      marks.note ||= e.notes > 0;
      marks.tag ||= e.tags > 0;
      marks.unsure ||= e.support.confidence === "possible";
      marks.shared ||= e.shared;
    }
    const dim = unsure !== null && n.members.every((m) => unsure.undated.has(m));
    const dye = colours ? { of: colourBy === "confidence" ? "sure" as const : "group" as const, tint: tintOf(n.members, colours.of) } : null;
    const size = counts && most !== null ? sizeFor(counts.get(n.key) ?? 0, most) : null;
    return [{ marks, dim, dye, size, key: n.key, type: n.type, group, hub: !group && n.degree >= HUB, label: group ? t("graph.collection", { type: t.named("type", n.type), count: n.members.length }) : n.label, x: p.x, y: p.y }];
  }), [shown, places, entities, unsure, colours, colourBy, counts, most, t]);
  const lines = useMemo<ViewLine[]>(() => {
    const drawn = new Set(nodes.map((n) => n.key));
    const lines = shown.lines.filter((l) => drawn.has(l.from) && drawn.has(l.to));
    const named = (l: (typeof lines)[number]) => (l.relations.length > 1 ? t("graph.links", { count: l.links.length }) : `${t.named("relation", l.relations[0] ?? "")}${l.links.length > 1 ? ` ×${t.number(l.links.length)}` : ""}`);
    const back = new Map(lines.map((l) => [`${l.to} ${l.from}`, l]));
    // Opposite edges overlap, so only one of them gets the combined label.
    return lines.map((l) => {
      const other = back.get(`${l.from} ${l.to}`);
      return { key: l.key, dim: unsure !== null && l.links.every((i) => unsure.undatedLinks.has(i)), from: l.from, to: l.to, confidence: l.confidence, label: !other || other === l ? named(l) : l.from < l.to ? `${named(l)} / ${named(other)}` : "" };
    });
  }, [shown, nodes, unsure, t]);
  // Used by the PNG export.
  useEffect(() => {
    show({ nodes, lines });
    return () => show(null);
  }, [nodes, lines]);
  const selected = useMemo(() => new Set(shown.nodes.filter((n) => n.members.every((m) => s.selected.has(m))).map((n) => n.key)), [shown, s.selected]);
  const line = useMemo(() => (s.line && shown.lines.find((l) => l.links.includes(s.line?.[0] ?? -1))?.key) || null, [shown, s.line]);
  const trail = useMemo(() => {
    if (!s.trail) return null;
    const lit = new Set(s.trail);
    return new Set(shown.lines.filter((l) => l.links.some((i) => lit.has(i))).map((l) => l.key));
  }, [shown, s.trail]);

  const has = nodes.length > 0;
  const name = s.info?.name;
  useEffect(() => {
    if (!handle || !has || !name) return;
    // Sigma only knows its size after the first render.
    let frame = requestAnimationFrame(() => { frame = requestAnimationFrame(() => {
      handle.fit(screen.next, true);
      screen.next = undefined;
    }); });
    return () => cancelAnimationFrame(frame);
  }, [handle, has, name, graph]);
  // Keep new results in view until the user moves the camera or freezes the graph.
  const { frozen, timeline } = s;
  useEffect(() => {
    if (!handle || frozen) return;
    const frame = requestAnimationFrame(() => handle.follow());
    return () => cancelAnimationFrame(frame);
  }, [handle, nodes, frozen, timeline]);

  const members = (key: string) => act.membersOf([key]);
  const onPick = useCallback((key: string, add: boolean) => act.select(members(key), add), []);
  const onOpen = useCallback((key: string) => (key.startsWith("c") ? act.openCollection(key) : undefined), []);
  const onLine = useCallback((key: string) => set({ line: drawnOf(get()).lines.find((l) => l.key === key)?.links ?? null }), []);
  const onClear = useCallback(() => act.selectNothing(), []);
  const onMenu = useCallback((key: string, x: number, y: number) => {
    const ids = members(key);
    const { selected: chosen } = get();
    if (!ids.every((i) => chosen.has(i))) act.select(ids);
    set({ menu: { x, y, ids: [...get().selected] } });
  }, []);
  const onMove = useCallback((moves: { key: string; dx: number; dy: number }[]) => {
    const at = get().places;
    const list: Position[] = [];
    // Collections move as a whole, including hidden members.
    const all = new Map(shownOf(get()).nodes.map((n) => [n.key, n.members]));
    for (const m of moves) {
      for (const id of all.get(m.key) ?? []) {
        const p = at.get(id);
        // Dragging pins a node. Members of a collection stay unpinned, so they can still be collapsed.
        if (p) list.push({ ...p, x: p.x + m.dx, y: p.y + m.dy, pinned: p.pinned || !m.key.startsWith("c") });
      }
    }
    void act.move(list);
  }, []);

  const drop = (e: DragEvent) => {
    const type = e.dataTransfer.getData(TYPE_DRAG);
    if (!type || !handle) return;
    e.preventDefault();
    set({ ask: { is: "add", type, at: handle.at(e.clientX, e.clientY) } });
  };
  return (
    <div className="v" onDragOver={(e) => { if (!readOnly && e.dataTransfer.types.includes(TYPE_DRAG)) e.preventDefault(); }} onDrop={drop}>
      <GraphView nodes={nodes} lines={lines} selected={selected} line={line} trail={trail} look={String(dark)} locked={readOnly || s.frozen}
        onPick={onPick} onOpen={onOpen} onLine={onLine} onClear={onClear} onMenu={onMenu} onMove={onMove} onReady={onReady} onFail={onFail} />
      {has ? <Look dark={dark} colours={colours} most={most} /> : null}
      {has ? <p className="hint">{t("graph.hint")}</p> : null}
      <div className="float" role="group" aria-label={t("graph.zoom")}>
        <button type="button" className="quiet" aria-label={t("graph.zoom_in")} onClick={() => handle?.zoom(1.5)}><Icon name="plus" /></button>
        <button type="button" className="quiet" aria-label={t("graph.zoom_out")} onClick={() => handle?.zoom(1 / 1.5)}><Icon name="minus" /></button>
        <button type="button" className="quiet" title={t("tool.keys", { keys: "0" })} onClick={() => handle?.fit()}>{t("graph.fit")}</button>
      </div>
    </div>
  );
}
