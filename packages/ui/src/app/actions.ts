// All UI actions. Components call these instead of the client.
import { type Answer, ApiFailure, type CaseDetails, type ClaimRow, type Client, type Confidence, type Dated, type DateRead, type ErrorCode, type FileFacts, type GraphFacts, type GraphSaved, type Insight, type JobStatus, type OnlineMap, type Op, type NewCapture, type PageResult, type Period, type Position, type Precision, type Request, type Sample, type SourcePage, type SourceNumbers, type SourceRequest, type TablePlan, type Way } from "@osint/client";
import service from "../map/online.json";
import type { ColourBy } from "../graph/views";
import type { T } from "./text";
import type { Key, Lang, Values } from "../i18n";
import { storeLanguage } from "../i18n";
import { GAP, type Point, placeNew } from "../graph/place";
import { content } from "../work/content";
import { USED_BY_MANY, isNot } from "../work/facts";
import { isTight, joined } from "../work/quota";
import type { Range } from "../work/time";
import { type App, type Ask, drawnOf, type Finding, get, inGraph, inPanel, inSight, isShared, linksIn, MAIN, NO_CASE, type Page, type Panels, type RunPlan, set, shownOf, sightOf, type Theme, type Toast, useApp, type Visit } from "./state";

let client: Client;
/** Set at startup and in tests. */
export const connect = (c: Client) => {
  client = c;
};
export const call = <O extends Op>(request: Extract<Request, { op: O }>): Promise<Answer<O>> => client.call(request);

/** Engine page size. */
const PAGE = 1000;
/** Lookups with more requests than this ask for confirmation. */
export const MANY = 20;

let toasts = 0;
export function say(key: Key, values?: Values, more: Pick<Toast, "undo" | "bad"> = {}): void {
  set({ toast: { key, ...(values && { values }), ...more, id: ++toasts } });
}

/** Drops a pending undo toast. It would undo something else by now. */
export function forget(): void {
  if (get().toast?.undo) set({ toast: null });
}

export function failed(e: unknown): void {
  if (!(e instanceof ApiFailure)) throw e;
  say(`error.${e.code}`, undefined, { bad: true });
}

type Known = (code: ErrorCode | "unavailable") => boolean;

/**
 * Runs an action and reports errors. Returns whether it succeeded. `known` handles errors the caller shows
 * itself.
 */
export async function attempt(what: () => Promise<unknown>, known?: Known): Promise<boolean> {
  try {
    await what();
    return true;
  } catch (e) {
    if (!(e instanceof ApiFailure && known?.(e.code))) failed(e);
    return false;
  }
}

// ---- Navigation

/** Asks before discarding unsaved changes in the editor. */
export function leave(then: () => unknown): void {
  if (!get().unsaved) return void then();
  const run = () => {
    set({ unsaved: false });
    return then();
  };
  set({ ask: { is: "confirm", title: "unsaved.title", text: "unsaved.text", yes: "unsaved.discard", no: "unsaved.stay", danger: true, run } });
}
/** `editing`: source to open, or an empty string for a new one. */
export const go = (page: Page, editing: string | null = null) => leave(() => set((s) => ({ page, editing, menu: null, ...(s.toast?.bad && { toast: null }) })));

/** Also guards closing the window. Called once at startup. */
export function guardClosing(): void {
  const { shell } = client;
  const tell = (on: boolean) => void shell?.keepOpen(on).catch(() => {});
  // After a reload there are no unsaved changes.
  tell(false);
  // Waiting browser pages are in memory only.
  const holds = (s: App) => s.unsaved || s.waiting.length > 0;
  useApp.subscribe((s, before) => { if (holds(s) !== holds(before)) tell(holds(s)); });
  shell?.onClose(() => {
    tell(holds(get()));
    set({ commands: false });
    leave(() => {
      const count = get().waiting.length;
      if (!count) return shell.close();
      set({ ask: { is: "confirm", title: "inbox.close_title", text: "inbox.close_text", yes: "inbox.close_yes", no: "inbox.stay", danger: true, run: () => shell.close() } });
    });
  });
  addEventListener("beforeunload", (e) => { if (get().unsaved) e.preventDefault(); });
}

// ---- Cases

export async function listCases(): Promise<void> {
  set({ cases: await call({ op: "case.list" }) });
}

async function pages<T extends { id: number }>(ask: (after: number | null) => Promise<T[]>, after: number | null, got: (n: number) => void): Promise<T[]> {
  const all: T[] = [];
  for (let from = after; ; ) {
    const page = await ask(from);
    all.push(...page);
    got(page.length);
    const last = page.at(-1);
    if (page.length < PAGE || !last) return all;
    from = last.id;
  }
}
const entityPages = (after: number | null, got: (n: number) => void = () => {}) =>
  pages((a) => call({ op: "entity.list", args: { after: a, limit: PAGE } }), after, got);
const linkPages = (after: number | null, got: (n: number) => void = () => {}) =>
  pages((a) => call({ op: "link.list", args: { after: a, limit: PAGE } }), after, got);

async function datePages(after: number | null): Promise<Dated[]> {
  const all: Dated[] = [];
  for (let from = after; ; ) {
    const { items, next } = await call({ op: "case.timeline", args: { after: from, limit: PAGE } });
    all.push(...items);
    if (next === null) return all;
    from = next;
  }
}

const byId = <T extends { id: number }>(rows: T[]) => new Map(rows.map((r) => [r.id, r]));

/** Sequence number of graph switches, only the latest one is applied. */
let turn = 0;
/** Sequence number of loads, so a slow one can't overwrite a newer one. */
let load = 0;

/** Reloads the whole case. */
export async function reload(): Promise<void> {
  forget();
  const mine = ++load;
  const [info, graphs] = await Promise.all([call({ op: "case.info" }), call({ op: "graph.list" })]);
  // Undo may have removed the current graph. Switch graph and positions together, otherwise the main graph
  // would be laid out from scratch.
  const was = get().graph;
  const graph = graphs.some((g) => g.id === was) ? was : MAIN;
  const first = get().info?.name !== info.name;
  const total = info.entities + info.links;
  let done = 0;
  const got = (n: number) => {
    done += n;
    if (first && mine === load && total > 2 * PAGE) set({ loading: { done, total } });
  };
  const [entities, links, places, dates] = await Promise.all([
    entityPages(null, got),
    linkPages(null, got),
    call({ op: "graph.positions", args: { graph } }),
    get().timeline ? datePages(null) : null
  ]);
  if (mine !== load) return;
  const known = byId(entities);
  set((s) => ({
    info,
    graphs,
    loading: null,
    entities: known,
    links: byId(links),
    ...(dates && s.timeline && { dates }),
    // The user may have switched graphs meanwhile.
    ...(s.graph === was && { graph, places: placesOf(places) }),
    selected: keep(s.selected, known),
    takenOut: keep(s.takenOut, known),
    line: null,
    edition: s.edition + 1
  }));
  await placeMissing();
  onlySeen();
  await readLabels();
}

const keep = (ids: ReadonlySet<number>, known: ReadonlyMap<number, unknown>): ReadonlySet<number> =>
  [...ids].every((i) => known.has(i)) ? ids : new Set([...ids].filter((i) => known.has(i)));

/** Loads new rows only, while lookups are running. */
async function more(): Promise<void> {
  forget();
  const mine = load;
  const { entities, links, dates } = get();
  const lastOf = (m: ReadonlyMap<number, unknown>) => {
    let n = 0;
    for (const id of m.keys()) if (id > n) n = id;
    return n || null;
  };
  const [e, l, d] = await Promise.all([entityPages(lastOf(entities)), linkPages(lastOf(links)), dates ? datePages(dates.at(-1)?.id ?? null) : []]);
  if (mine !== load) return;
  // The timeline may have been closed or reloaded meanwhile.
  if (d.length) set((s) => (s.dates === dates && s.dates ? { dates: [...s.dates, ...d] } : {}));
  if (!e.length && !l.length) return;
  set((s) => ({ entities: new Map([...s.entities, ...byId(e)]), links: new Map([...s.links, ...byId(l)]) }));
  await placeMissing();
  await readLabels();
}

const placesOf = (list: Position[]) => new Map(list.map((p) => [p.entity, p]));

/** Finds positions near the neighbours for entities that don't have one in this graph. */
function placed(ids: Iterable<number>, places: ReadonlyMap<number, Position>): Position[] {
  const { entities, links } = get();
  const missing = [...new Set(ids)].filter((id) => entities.has(id) && !places.has(id));
  if (!missing.length) return [];
  const known = new Map<number, Point>();
  for (const [id, p] of places) if (entities.has(id)) known.set(id, p);
  const edges = [...links.values()].map((l) => [l.from, l.to] as const);
  return [...placeNew(missing, edges, known)].map(([entity, p]) => ({ entity, x: p.x, y: p.y, pinned: false }));
}

/** The main graph contains everything, so every entity needs a position. */
async function placeMissing(): Promise<void> {
  const { entities, graph } = get();
  if (graph === MAIN) await settle(graph, entities.keys());
}

/** Automatic placement, not undoable. */
async function settle(graph: number, ids: Iterable<number>): Promise<void> {
  const name = get().info?.name;
  const list = [...ids];
  const places = graph === get().graph ? get().places : placesOf(await call({ op: "graph.positions", args: { graph } }));
  // Another case may have been opened meanwhile.
  if (get().info?.name !== name) return;
  const added = placed(list, places);
  if (!added.length) return;
  if (graph === get().graph) show(added);
  if (!get().info?.read_only) await call({ op: "graph.place", args: { graph, positions: added, automatic: true } });
}

function show(positions: Position[]): void {
  set((s) => {
    const places = new Map(s.places);
    for (const p of positions) places.set(p.entity, p);
    return { places };
  });
}

async function enter(open: () => Promise<unknown>, known?: Known): Promise<boolean> {
  return attempt(async () => {
    await open();
    load++;
    turn++;
    forget();
    startedIn.clear();
    set({ ...NO_CASE, loading: { done: 0, total: 0 }, page: "case" });
    try {
      await reload();
    } finally {
      set({ loading: null });
    }
  }, known);
}
export const openCase = (name: string) =>
  enter(() => call({ op: "case.open", args: { name } }), (code) => {
    if (code === "needs_password") set({ ask: { is: "password", name } });
    return code === "needs_password";
  });
export const unlockCase = (name: string, password: string, known: Known) => enter(() => call({ op: "case.open", args: { name, password } }), known);
export const createCase = (name: string, password: string | null = null) => enter(() => call({ op: "case.create", args: { name, password } }));

export const importCase = (name: string, password: string | null, text: string, known: Known) => enter(() => call({ op: "case.import", args: { name, password, text } }), known);

/** Opens the sample case, creating it on first use. Changes made in it are kept. */
export async function openSample(name: string): Promise<void> {
  // The visible list may be outdated.
  if (!(await attempt(listCases))) return;
  if (get().cases?.some((c) => c.name === name)) return void (await openCase(name));
  const { default: text } = await (get().lang === "uk" ? import("../sample/uk.json?raw") : import("../sample/en.json?raw"));
  await importCase(name, null, text, () => false);
}

/** The engine reopens the case afterwards. */
export async function protectCase(old: string | null, next: string | null, known: Known): Promise<boolean> {
  let closed = true;
  const ok = await enter(() => call({ op: "case.protect", args: { old, new: next } }), (code) => {
    closed = !known(code);
    return !closed;
  });
  if (ok) {
    say(next ? "say.protected" : "say.unprotected");
    await attempt(listCases);
  } else if (closed) {
    // The engine has closed the case and may have reopened it, so sync with its state.
    if (!await enter(async () => {}, () => true)) await attempt(left);
  }
  return ok;
}

export const describeCase = (details: CaseDetails) =>
  attempt(async () => {
    await call({ op: "case.describe", args: { details } });
    set({ info: await call({ op: "case.info" }) });
  });

async function left(): Promise<void> {
  load++;
  turn++;
  forget();
  set({ ...NO_CASE, page: "case" });
  await listCases();
}

export async function closeCase(): Promise<void> {
  await attempt(async () => {
    await call({ op: "case.close" });
    await left();
  });
}

export async function deleteCase(name: string): Promise<void> {
  const open = get().info?.name === name;
  await attempt(async () => {
    try {
      await call({ op: "case.delete", args: { name } });
      say("say.case_deleted", { name });
    } finally {
      // The case was closed even if deleting failed.
      if (open) await left();
      else await listCases();
    }
  });
}

/** Changes the case and reloads it. */
async function change(what: () => Promise<unknown>, known?: Known): Promise<boolean> {
  return attempt(async () => {
    await what();
    await reload();
  }, known);
}

// ---- Graphs

export async function showGraph(graph: number): Promise<void> {
  const mine = ++turn;
  if (graph === get().graph) return void set({ page: "case" });
  await attempt(async () => {
    const places = placesOf(await call({ op: "graph.positions", args: { graph } }));
    if (mine !== turn) return;
    set({ graph, places, line: null, menu: null, page: "case" });
    set((s) => ({ selected: keep(s.selected, inSight(s)) }));
    await placeMissing();
  });
}

/** Selects an entity, switching to the main graph if needed. */
export async function visit(id: number): Promise<void> {
  if (!inGraph(get()).has(id)) {
    await showGraph(MAIN);
    say("say.in_main");
  }
  reveal([id]);
  select([id]);
}

const refresh = async () => {
  const [info, graphs] = await Promise.all([call({ op: "case.info" }), call({ op: "graph.list" })]);
  set({ info, graphs });
};

/** Creates a graph from these entities, keeping their current positions. */
export const newGraph = (name: string, ids: number[]) =>
  attempt(async () => {
    forget();
    const { places } = get();
    const positions = ids.flatMap((id) => {
      const p = places.get(id);
      return p ? [{ ...p, pinned: false }] : [];
    });
    const graph = await call({ op: "graph.add", args: { name, positions } });
    await refresh();
    await showGraph(graph);
  });

export const putInto = (graph: number, ids: number[]) =>
  attempt(async () => {
    forget();
    const positions = placed(ids, placesOf(await call({ op: "graph.positions", args: { graph } })));
    if (!positions.length) return say("say.already_there");
    await call({ op: "graph.place", args: { graph, positions } });
    await refresh();
    say("say.put_into", { count: positions.length, name: get().graphs.find((g) => g.id === graph)?.name ?? "" }, { undo: true });
  });

export async function takeFromGraph(ids: number[]): Promise<void> {
  const { graph } = get();
  if (graph === MAIN || !ids.length) return;
  if (await change(() => call({ op: "graph.remove", args: { graph, entities: ids } }))) {
    set((s) => ({ selected: keep(s.selected, inGraph(s)) }));
    say("say.taken_from_graph", { count: ids.length }, { undo: true });
  }
}
export const renameGraph = (graph: number, name: string) =>
  attempt(async () => {
    forget();
    await call({ op: "graph.rename", args: { graph, name } });
    await refresh();
  });
export async function deleteGraph(graph: number): Promise<void> {
  if (graph === get().graph) await showGraph(MAIN);
  if (await change(() => call({ op: "graph.delete", args: { graph } }))) say("say.graph_deleted", undefined, { undo: true });
}

// ---- Selection

/** Selecting something also shows its details. */
const NOTHING_ELSE = { line: null, findingOpen: false, trail: null };
export const selectNothing = () => set({ selected: new Set(), menu: null, ...NOTHING_ELSE });

export function select(ids: Iterable<number>, add = false): void {
  const { selected } = get();
  if (!add) {
    set({ selected: new Set(ids), ...NOTHING_ELSE });
    return;
  }
  const next = new Set(selected);
  const list = [...ids];
  const on = !list.every((i) => next.has(i));
  for (const i of list) {
    if (on) next.add(i);
    else next.delete(i);
  }
  set({ selected: next, ...NOTHING_ELSE });
}
export const selectAll = () => select(inSight(get()).keys());
export const invert = () => select([...inSight(get()).keys()].filter((i) => !get().selected.has(i)));

function visibleLinks() {
  const gone = sightOf(get())?.outLinks;
  return linksIn(inSight(get()), get()).filter((l) => !gone?.has(l.id));
}
/** Extends the selection by parents, children or both. */
function selectAlong(back: boolean, on: boolean): void {
  const { selected } = get();
  if (!selected.size) return say("say.select_first");
  const next = new Set<number>(selected);
  for (const l of visibleLinks()) {
    if (on && selected.has(l.from)) next.add(l.to);
    if (back && selected.has(l.to)) next.add(l.from);
  }
  if (next.size === selected.size) return say("say.nothing_more");
  select(next);
}
export const selectNeighbours = () => selectAlong(true, true);
export const selectParents = () => selectAlong(true, false);
export const selectChildren = () => selectAlong(false, true);
export const selectType = (type: string) => select([...inSight(get()).values()].filter((e) => e.type === type).map((e) => e.id));
/** Selects both ends of all links of this type. */
export const selectRelation = (relation: string) => select(visibleLinks().flatMap((l) => (l.relation === relation ? [l.from, l.to] : [])));
/** Selects entities with a single neighbour. */
export function selectLeaves(): void {
  const near = new Map<number, Set<number>>();
  for (const l of visibleLinks()) {
    if (l.from === l.to) continue;
    for (const [a, b] of [[l.from, l.to], [l.to, l.from]] as const) near.set(a, (near.get(a) ?? new Set()).add(b));
  }
  select([...near].filter(([, n]) => n.size === 1).map(([id]) => id));
}

// ---- Connections

export function work(finding: Finding | null): void {
  if (!get().panels.right) setPanels({ right: true });
  set({ page: "case", finding, findingOpen: true, line: null });
}
export function connectSelected(): void {
  const [from, to, ...rest] = get().selected;
  if (from === undefined || to === undefined || rest.length) return say("say.select_two");
  work({ is: "ways", from, to, scope: { through_shared: false, least: get().confirmedOnly ? "confirmed" : "possible" } });
}

/** First link of each step. */
export const trailOf = (way: Way) => way.steps.flatMap((s) => s.links.map((l) => l.id));

/** Highlights a path. With `move`, switches to the main graph if parts of it are missing here. */
export const showWay = (from: number, way: Way, move: boolean) => light([from, ...way.steps.map((s) => s.to)], trailOf(way), move);

/** Don't expand collections for more entities than this. */
const MOST_TAKEN_OUT = 30;

/** Highlights entities and the links between them. Returns the node keys. */
export async function light(ids: number[], links: number[], move: boolean): Promise<ReadonlySet<string>> {
  if (!ids.every((i) => inGraph(get()).has(i))) {
    if (!move) return new Set();
    await showGraph(MAIN);
    say("say.in_main");
  }
  if (!move && ids.some((i) => sightOf(get())?.out.has(i))) return new Set();
  reveal(ids, links);
  // Members of a collection have no node of their own.
  const { keyOf } = shownOf(get());
  const inside = ids.length > MOST_TAKEN_OUT ? [] : ids.filter((i) => keyOf.get(i)?.startsWith("c"));
  set((s) => ({
    selected: new Set(ids),
    trail: links,
    line: null,
    ...(inside.length && { takenOut: new Set([...s.takenOut, ...inside]) }),
    ...(move && { view: "graph" as const })
  }));
  return new Set(ids.map((i) => (inside.length ? String(i) : keyOf.get(i) ?? String(i))));
}

/** Selects entities, switching to the main graph if some are missing here. */
export async function visitAll(ids: number[]): Promise<void> {
  const inside = inGraph(get());
  if (!ids.every((i) => inside.has(i))) {
    await showGraph(MAIN);
    say("say.in_main");
  }
  reveal(ids);
  select(ids);
}

/** Formatted period, or `undefined` if unknown. */
export function periodText(t: T, { from, to, from_within, to_within }: Period): string | null {
  if (from == null && to == null) return null;
  const v = { from: from == null ? "" : t.date(from, from_within), to: to == null ? "" : t.date(to, to_within) };
  if (v.from === v.to) return t(from_within ? "period.in" : "period.on", { day: v.from });
  return t(from == null ? "period.until" : to == null ? "period.since" : "period.between", v);
}

/** How the engine reads a date. `null` for an empty text. */
export const readDate = async (text: string, property?: string): Promise<DateRead | null> =>
  text.trim() ? call({ op: "date.read", args: { text, ...(property !== undefined && { property }) } }) : null;

// ---- The timeline

/** Toggles the timeline. Closing it clears the time filter. */
export async function showTimeline(on: boolean): Promise<void> {
  if (!on) return void set((s) => ({ timeline: false, dates: null, range: null, ...(s.finding?.is === "events" && { finding: null, findingOpen: false }) }));
  set({ page: "case", timeline: true });
  const ok = await attempt(async () => {
    // Reload, data may have changed since.
    for (let at = -1; at !== load && get().timeline; ) {
      at = load;
      const dates = await datePages(null);
      if (at === load && get().timeline) set({ dates });
    }
  });
  if (!ok) await showTimeline(false);
}

export function setRange(range: Range | null, began = get().began): void {
  set({ range: range?.from == null && range?.to == null ? null : range, began });
  onlySeen();
}

export function showConfirmed(only: boolean): void {
  set({ confirmedOnly: only });
  onlySeen();
}

/** Deselect hidden entities, so actions can't affect them by accident. */
function onlySeen(): void {
  const gone = sightOf(get());
  if (!gone) return;
  set((s) => ({ selected: keep(s.selected, inSight(s)), ...(s.line?.some((l) => gone.outLinks.has(l)) && { line: null }) }));
}

/** Clears the time filter if it would hide the target. */
function reveal(ids: number[], links: number[] = []): void {
  const gone = sightOf(get());
  if (!gone || !(ids.some((i) => gone.out.has(i)) || links.some((i) => gone.outLinks.has(i)))) return;
  set({ range: null });
  say("say.all_dates");
}

// ---- Node colours and sizes

/** Sequence number of label requests. */
let asked = 0;
async function readLabels(): Promise<void> {
  const by = get().colourBy;
  if (by !== "tag" && by !== "source") return;
  const mine = ++asked;
  const labels = await call({ op: "case.labels", args: { by } });
  if (mine === asked && get().colourBy === by) set({ labels });
}
export async function setColour(by: ColourBy): Promise<void> {
  set({ colourBy: by, labels: null });
  if (!(await attempt(readLabels))) set({ colourBy: "type" });
}

// ---- Collections

export function openCollection(key: string): void {
  set((s) => ({ opened: new Set([...s.opened, key]) }));
}
export const closeCollections = () => set({ opened: new Set<string>(), takenOut: new Set<number>() });
export function takeOut(ids: number[]): void {
  set((s) => ({ takenOut: new Set([...s.takenOut, ...ids]), selected: new Set(ids) }));
}

// ---- Positions

/** Saves positions as one undo step. */
export async function move(positions: Position[]): Promise<void> {
  if (!positions.length) return;
  forget();
  show(positions);
  const ok = await attempt(() => call({ op: "graph.place", args: { graph: get().graph, positions } }));
  if (ok) set({ info: await call({ op: "case.info" }) });
  else await attempt(reload);
}
export function pin(ids: Iterable<number>, pinned: boolean): Promise<void> {
  const { places } = get();
  return move([...ids].flatMap((id) => {
    const p = places.get(id);
    return p ? [{ ...p, pinned }] : [];
  }));
}

// ---- Entities

export type Entry = { type: string; value: string };
/** Adds entities near `at`. Returns whether all of them were added. */
export async function addEntities(list: Entry[], at?: Point): Promise<boolean> {
  const added: number[] = [];
  const { graph } = get();
  const ok = await attempt(async () => {
    for (const e of list) added.push(...(await call({ op: "entity.add", args: e })).entities.slice(0, 1));
  });
  if (at && added.length) {
    const fresh = added.filter((id) => !get().places.has(id));
    const positions = fresh.map((entity, i) => ({ entity, x: at.x + i * 100, y: at.y, pinned: false }));
    if (positions.length) await attempt(() => call({ op: "graph.place", args: { graph, positions, automatic: true } }));
  }
  if (added.length) {
    await attempt(async () => {
      await reload();
      await settle(graph, added);
    });
    select(added);
  }
  return ok;
}
export async function importTable(text: string, plan: TablePlan, known: Known): Promise<boolean> {
  const { graph } = get();
  let added: number[] = [];
  let bad = 0;
  const ok = await attempt(async () => {
    const done = await call({ op: "table.import", args: { text, plan } });
    added = done.saved.entities;
    bad = done.bad;
  }, known);
  if (!ok) return false;
  await attempt(async () => {
    await reload();
    await settle(graph, added);
  });
  select(added);
  say(bad ? "say.table_added_bad" : "say.table_added", { count: added.length, bad }, { undo: true });
  return true;
}
export async function addFile(file: FileFacts, picked: number[], known: Known): Promise<boolean> {
  const { graph } = get();
  let added: number[] = [];
  const ok = await attempt(async () => { added = (await call({ op: "file.add", args: { file: file.file, picked } })).entities; }, known);
  if (!ok) return false;
  await attempt(async () => {
    await reload();
    await settle(graph, added);
  });
  select(added.slice(0, 1));
  say("say.file_added", { name: file.name }, { undo: true });
  return true;
}
/** Imports a graph file. Shows its first graph if the layout is kept. */
export async function addGraphFile(file: GraphFacts, arranged: boolean, known: Known): Promise<boolean> {
  const { graph } = get();
  let done: GraphSaved | null = null;
  const ok = await attempt(async () => { done = await call({ op: "graph_file.add", args: { file: file.file, gap: arranged ? GAP : null } }); }, known);
  const { saved, graphs } = (done as GraphSaved | null) ?? { saved: null, graphs: [] };
  if (!ok || !saved) return false;
  await attempt(async () => {
    await reload();
    if (graphs[0] === undefined) await settle(graph, saved.entities);
  });
  if (graphs[0] !== undefined) {
    await showGraph(graphs[0]);
    // Switch from table or map to the graph.
    set({ view: "graph" });
  }
  selectNothing();
  say("say.graph_file_added", { name: file.name, count: saved.entities.length }, { undo: true });
  return true;
}
export async function addPage(visit: Visit, result: PageResult, known: Known): Promise<boolean> {
  const { graph } = get();
  let found: number[] = [];
  const ok = await attempt(async () => {
    const saved = await call({ op: "page.add", args: { source: visit.source, entity: visit.entity, result } });
    found = saved.entities.filter((id) => id !== visit.entity);
  }, known);
  if (!ok) return false;
  leaveVisit(visit);
  await attempt(async () => {
    await reload();
    await settle(graph, found);
  });
  select(found.length ? found : [visit.entity]);
  say(found.length ? "say.page_added" : result.fact ? "say.page_fact" : "say.page_nothing", { count: found.length, name: visit.name }, { undo: true });
  return true;
}
export async function deleteSelected(): Promise<void> {
  const ids = [...get().selected];
  if (!ids.length) return;
  if (await change(() => call({ op: "entity.delete", args: { entities: ids } }))) say("say.deleted", { count: ids.length }, { undo: true });
}
export const deleteLink = (link: number) => change(() => call({ op: "link.delete", args: { link } }));
export const deleteClaim = (claim: number) => change(() => call({ op: "claim.delete", args: { claim } }));
export const relate = (from: number, to: number, relation: string, confidence: Confidence, period: Period = { from: null, to: null }, share = "") =>
  change(() => call({ op: "link.add", args: { from, to, relation, confidence, period, ...(share && { share }) } }));
export const addFact = (entity: number, name: string, value: string, confidence: Confidence) =>
  change(() => call({ op: "property.add", args: { entity, name, value, confidence } }));
/** Overrides the shared infrastructure flag. Only stored if it differs from the sources. */
export const setShared = (entity: number, claims: readonly ClaimRow[], on: boolean) =>
  change(async () => {
    const said = claims.filter((c) => c.property === USED_BY_MANY);
    for (const c of said) if (c.maker === "user") await call({ op: "claim.delete", args: { claim: c.id } });
    if (said.some((c) => c.maker !== "user" && !isNot(c)) !== on) {
      await call({ op: "property.add", args: { entity, name: USED_BY_MANY, value: on ? "yes" : "no", confidence: "confirmed" } });
    }
  });
/** Sets the precision of a location, replacing an earlier setting. */
export const setPrecision = (entity: number, claims: readonly ClaimRow[], value: Precision) =>
  change(async () => {
    for (const c of claims) if (c.maker === "user" && c.property === "precision") await call({ op: "claim.delete", args: { claim: c.id } });
    await call({ op: "property.add", args: { entity, name: "precision", value, confidence: "confirmed" } });
  });
export const merge = (keepId: number, other: number, reason: string) =>
  change(() => call({ op: "entity.merge", args: { keep: keepId, other, reason } }));
/** Marks two entities as different. */
export const setApart = (one: number, other: number, reason: string) => change(() => call({ op: "same.reject", args: { one, other, reason } }));
export const unsetApart = (one: number, other: number) => change(() => call({ op: "same.restore", args: { one, other } }));
export const unmerge = (id: number) => change(() => call({ op: "entity.unmerge", args: { merge: id } }));
export const addNote = (entity: number, text: string) => change(() => call({ op: "note.add", args: { entity, text } }));
export const deleteNote = (note: number) => change(() => call({ op: "note.delete", args: { note } }));
export const addCapture = (entity: number, { file, ...rest }: Omit<NewCapture, "picture"> & { file: File | null }, known: Known) =>
  change(async () => call({ op: "capture.add", args: { entity, capture: { ...rest, picture: file ? await content(file) : null } } }), known);
export const deleteCapture = (capture: number) => change(() => call({ op: "capture.delete", args: { capture } }));
export const setTag = (entities: number[], tag: string, on: boolean) => change(() => call({ op: "tag.set", args: { entities, tag, on } }));
export const dismiss = ({ rule, about, count }: Insight, reason: string) => change(() => call({ op: "insight.dismiss", args: { rule, about, count, reason } }));
export const recall = ({ rule, about }: Insight) => change(() => call({ op: "insight.restore", args: { rule, about } }));
export const withdraw = (run: number) => change(() => call({ op: "run.withdraw", args: { run } }));

export async function travel(back: boolean): Promise<void> {
  await attempt(async () => {
    const kind = await call({ op: back ? "history.undo" : "history.redo" });
    if (!kind) return say(back ? "say.nothing_to_undo" : "say.nothing_to_redo");
    await reload();
    say(`${back ? "undone" : "redone"}.${kind}`);
  });
}

// ---- Lookups

export async function loadSources(): Promise<void> {
  const [sources, { credentials }] = await Promise.all([call({ op: "source.list", args: {} }), call({ op: "credential.list" })]);
  set({ sources, keys: new Set(credentials.filter((c) => c.has_key).map((c) => c.name)) });
}

/** Distinct types of these entities. */
export const typesOf = (ids: Iterable<number>): string[] => [...new Set([...ids].flatMap((i) => get().entities.get(i)?.type ?? []))];

/** Sources that accept all of these entities, runnable ones first. */
export function sourcesFor(ids: Iterable<number>) {
  const all = [...ids];
  const types = typesOf(all);
  if (all.some((i) => !get().entities.has(i))) return [];
  return get().sources
    .filter((s) => s.enabled && types.every((t) => s.inputs.includes(t)))
    .toSorted((a, b) => Number(a.kind === "link") - Number(b.kind === "link") || a.name.localeCompare(b.name));
}

/**
 * Whether a candidate has to be picked first: the source searches by name, and the entity has no number of a
 * register it knows.
 */
export function asksWho(requests: readonly Pick<SourceRequest, "choose" | "register">[] | undefined, value: string | undefined): boolean {
  if (!value || !requests?.some((r) => r.choose)) return false;
  return !requests.some((r) => r.register && value.startsWith(`${r.register}:`));
}

/** Register numbers these sources would use. Only people and companies have any. */
export async function numbersFor(sources: string[], entities: number[]): Promise<SourceNumbers[]> {
  const ids = entities.filter((id) => ["company", "person"].includes(get().entities.get(id)?.type ?? ""));
  return ids.length ? call({ op: "run.numbers", args: { sources, entities: ids } }) : [];
}

/** Name search. Nothing is saved before the user picks. */
export async function askWho(source: string, name: string, entity: number, fresh = false, graph = get().graph): Promise<void> {
  const ask: Extract<Ask, { is: "choose" }> = { is: "choose", source, name, entity, graph, list: null };
  set({ ask });
  const found = await attempt(async () => {
    const list = await call({ op: "candidate.find", args: { source, entity, fresh } });
    // The dialog may have been closed meanwhile.
    if (get().ask === ask) set({ ask: { ...ask, list } });
  });
  if (!found && get().ask === ask) set({ ask: null });
}

/** Saves the picked candidates. If one replaces the input, it is looked up next. */
export async function pickWho({ source, name, entity, graph, list }: Extract<Ask, { is: "choose" }>, picked: number[], same: boolean): Promise<void> {
  if (!list) return;
  let ids: number[] = [];
  const ok = await attempt(async () => {
    ids = (await call({ op: "candidate.choose", args: { list: list.list, picked, same } })).entities.filter((id) => id !== entity);
  });
  if (!ok) return;
  const chosen = list.found[picked[0] ?? -1];
  let next: number | undefined;
  await attempt(async () => {
    if (same && chosen) {
      for (const id of ids) {
        const { entity: e } = await call({ op: "entity.get", args: { entity: id } });
        if (chosen.id === null ? e.display === chosen.name : e.value === chosen.id) { next = id; break; }
      }
      const at = graph === get().graph ? get().places.get(entity) : undefined;
      if (next !== undefined && at) {
        const positions = [{ ...at, entity: next }];
        show(positions);
        await call({ op: "graph.place", args: { graph, positions, automatic: true } });
      }
    }
    await reload();
    await settle(graph, ids);
  });
  select(next !== undefined ? [next] : ids.length ? ids : [entity]);
  if (next !== undefined && chosen?.id) {
    say("say.chosen", { name: chosen.name });
    await attempt(() => begin(graph, run(source, next as number, false)));
  } else say(picked.length ? "say.candidates_added" : "say.none_of_them", { count: picked.length, name }, { undo: true });
}

/** Previews a lookup, and asks first if it is large, limited, active or public. */
export async function lookUp(sourceIds: string[], entityIds: number[], fresh = false, number: string | null = null): Promise<void> {
  await attempt(async () => {
    const sources = get().sources.filter((s) => sourceIds.includes(s.id));
    const quotas = call({ op: "source.quota", args: { sources: sourceIds } });
    const known = number === null ? numbersFor(sourceIds, entityIds) : Promise.resolve([]);
    const records = await Promise.all(sources.map(async (s) => (await call({ op: "source.get", args: { source: s.id } })).record));
    const previews = await Promise.all(records.map((record) => call({ op: "source.preview", args: { record } })));
    const left = new Map((await quotas).map((q) => [q.source, q]));
    const numbers = await known;
    // One lookup per number.
    const lookups = (source: string) => numbers.reduce((n, x) => n + (x.source === source ? x.lookups - 1 : 0), entityIds.length);
    const only = sourceIds.length === 1 && entityIds.length === 1 ? numbers[0] : undefined;
    const shares = sources.map((s, i) => ({ source: s.id, name: s.name, requests: (previews[i]?.requests ?? 0) * lookups(s.id), quota: left.get(s.id) ?? null }));
    const plan: RunPlan = {
      sources,
      entities: entityIds,
      fresh,
      number,
      ...(only?.pick && { pick: only.numbers }),
      choose: number === null && records.length === 1 && entityIds.length === 1 && !only?.numbers.length && asksWho(records[0]?.requests, get().entities.get(entityIds[0] ?? 0)?.value),
      shares,
      requests: shares.reduce((n, s) => n + s.requests, 0),
      hosts: [...new Set(previews.flatMap((p) => p.hosts))].toSorted(),
      keys: [...new Set(previews.flatMap((p) => (p.credential ? [p.credential] : [])))]
    };
    if (plan.requests > MANY || joined(shares).some(isTight) || sources.some((s) => s.contact === "active" || isShared(s, typesOf(entityIds)))) set({ ask: { is: "run", plan } });
    else await start(plan);
  });
}

export async function loadRecipes(): Promise<void> {
  set({ recipes: await call({ op: "recipe.list" }) });
}

export async function loadRules(): Promise<void> {
  set({ rules: await call({ op: "rule.list" }) });
}

/** Recipes that accept all of these entities. */
export function recipesFor(ids: Iterable<number>) {
  const all = [...ids];
  if (all.some((i) => !get().entities.has(i))) return [];
  return get().recipes.filter((r) => typesOf(all).every((t) => r.recipe.input.includes(t)));
}

/** Always confirms, since one recipe starts many lookups. */
export async function askRecipe(id: string, entityIds: number[], fresh = false): Promise<void> {
  await attempt(async () => {
    const plan = await call({ op: "recipe.preview", args: { id, entities: entityIds } });
    const requests = new Map<string, number>();
    for (const s of plan.steps.flatMap((s) => s.sources)) requests.set(s.source, (requests.get(s.source) ?? 0) + s.requests);
    const [quotas] = await Promise.all([call({ op: "source.quota", args: { sources: [...requests.keys()] } }), loadSources()]);
    const sources = get().sources.filter((s) => requests.has(s.id));
    const shares = sources.map((s) => ({ source: s.id, name: s.name, requests: requests.get(s.id) ?? 0, quota: quotas.find((q) => q.source === s.id) ?? null }));
    set({
      ask: {
        is: "run",
        plan: { sources, entities: entityIds, fresh, shares, requests: shares.reduce((n, s) => n + s.requests, 0), hosts: plan.hosts, keys: plan.credentials, recipe: { ...plan, id } }
      }
    });
  });
}

/**
 * Graph each job was started from (recipes and lookups share the id sequence). Results are added there as
 * well.
 */
const startedIn = new Map<number, number>();
const starting = new Set<Promise<unknown>>();
async function begin(graph: number, job: Promise<number | number[]>): Promise<void> {
  // Results may arrive before this response.
  const noted = job.then((ids) => { for (const id of [ids].flat()) startedIn.set(id, graph); }).catch(() => {}).finally(() => starting.delete(noted));
  starting.add(noted);
  await job;
}

const run = (source: string, entity: number, fresh: boolean, number: string | null = null) =>
  call({ op: "run.start", args: { source, entity, limit: get().results, fresh, number } });

const homeOf = (j: JobStatus) => startedIn.get(j.recipe ?? j.job);

/** Adds new results to the graphs their lookups were started from. */
async function arrive(jobs: JobStatus[]): Promise<void> {
  await Promise.all(starting);
  for (const j of jobs) {
    const graph = homeOf(j) ?? MAIN;
    if (graph === MAIN || j.run === null || !get().graphs.some((g) => g.id === graph)) continue;
    await settle(graph, await call({ op: "run.entities", args: { run: j.run } }));
  }
}

export async function start(plan: RunPlan): Promise<void> {
  const { results: limit, graph } = get();
  const { recipe, entities, fresh } = plan;
  const [first] = plan.sources;
  if (plan.pick && first && entities[0] !== undefined) return set({ ask: { is: "number", source: first.id, name: first.name, entity: entities[0], graph, fresh, numbers: plan.pick } });
  if (plan.choose && first && entities[0] !== undefined) return askWho(first.id, first.name, entities[0], fresh, graph);
  await attempt(async () => {
    if (recipe) return begin(graph, call({ op: "recipe.start", args: { id: recipe.id, entities, limit, fresh } }));
    for (const s of plan.sources) {
      for (const entity of entities) await begin(graph, run(s.id, entity, fresh, plan.number));
    }
  });
}
export const retry = (j: JobStatus) => attempt(() => begin(homeOf(j) ?? get().graph, run(j.source, j.entity, true, j.number)));
/** Opens the candidate dialog for a lookup that stopped with `needs_choice`. */
export const chooseFor = (j: JobStatus) => askWho(j.source, j.source_name, j.entity, false, homeOf(j) ?? get().graph);
/** Looks up with the picked number. */
export const runWith = ({ source, entity, graph, fresh }: Extract<Ask, { is: "number" }>, number: string) => attempt(() => begin(graph, run(source, entity, fresh, number)));
/** Opens the number dialog for a lookup that stopped with `needs_number`. */
export const numberFor = (j: JobStatus) => attempt(async () => {
  const [found] = await numbersFor([j.source], [j.entity]);
  set({ ask: { is: "number", source: j.source, name: j.source_name, entity: j.entity, graph: homeOf(j) ?? get().graph, fresh: false, numbers: found?.numbers ?? [] } });
});
export const cancelRecipe = (run: number) => attempt(() => call({ op: "recipe.cancel", args: { run } }));
export const cancel = (job: number) => attempt(() => call({ op: "job.cancel", args: { job } }));

const pause = (ms: number) => new Promise((r) => setTimeout(r, ms));

/** Merges job updates and keeps only the latest finished ones. */
function merged<T extends { state: JobStatus["state"] }>(known: T[], changed: T[], id: (x: T) => number): T[] {
  const all = new Map([...known, ...changed].map((x) => [id(x), x]));
  const list = [...all.values()].toSorted((a, b) => id(a) - id(b));
  return list.filter((x, i) => x.state !== "done" || i >= list.length - 1000);
}

/** Long polls jobs and loads their results. Runs until the app is closed. */
export async function followJobs(running = () => true): Promise<void> {
  let version: number | null = null;
  while (running()) {
    try {
      const list: Answer<"job.list"> = await call({ op: "job.list", args: { after: version, wait_ms: 25_000 } });
      const { jobs: before, chains, info } = get();
      const changed = list.version !== version;
      version = list.version;
      if (!changed) continue;
      if (list.waiting_pages !== get().waiting.length) await loadInbox();
      if (!info) continue;
      set({ jobs: merged(before, list.jobs, (j) => j.job), chains: merged(chains, list.recipes, (r) => r.run) });
      const was = new Map(before.map((j) => [j.job, j]));
      const ended = list.jobs.some((j) => j.state === "done" && was.get(j.job)?.state !== "done");
      const grew = list.jobs.some((j) => j.new_claims > (was.get(j.job)?.new_claims ?? 0));
      if (ended) await reload();
      else if (grew) await more();
      const news = (j: JobStatus) => j.results > (was.get(j.job)?.results ?? 0) || (j.state === "done" && was.get(j.job)?.state !== "done");
      await arrive(list.jobs.filter(news));
    } catch (e) {
      if (!(e instanceof ApiFailure)) throw e;
      await pause(1000);
    }
  }
}

// ---- Browser add-on

export async function loadInbox(): Promise<void> {
  set({ waiting: await call({ op: "inbox.list" }) });
}

/** Saves a waiting page for an existing or new entity. */
export async function keepPage(page: number, about: number | Entry): Promise<boolean> {
  const { graph } = get();
  let entity = typeof about === "number" ? about : 0;
  const ok = await attempt(async () => {
    if (typeof about !== "number") {
      const [id] = (await call({ op: "entity.add", args: about })).entities;
      if (id === undefined) throw new ApiFailure(undefined);
      entity = id;
    }
    await call({ op: "inbox.keep", args: { page, entity } });
    say("inbox.kept");
  });
  // Also after a failure: the new entity may have been created.
  await attempt(async () => {
    await loadInbox();
    await reload();
    if (entity) await settle(graph, [entity]);
  });
  if (ok) select([entity]);
  return ok;
}
export const dropPage = (page: number) => attempt(async () => {
  await call({ op: "inbox.delete", args: { page } });
  await loadInbox();
});

// ---- UI settings

export function setLanguage(lang: Lang): void {
  storeLanguage(lang);
  set({ lang });
}
export function setTheme(theme: Theme): void {
  localStorage.setItem("theme", theme);
  set({ theme });
}
export function setNumber(name: "results" | "groupAt", n: number): void {
  localStorage.setItem(name, String(n));
  set({ [name]: n });
}

export function setPanels(change: Partial<Panels>): void {
  const panels = { ...get().panels, ...change };
  panels.leftWidth = inPanel(panels.leftWidth);
  panels.rightWidth = inPanel(panels.rightWidth);
  for (const [name, value] of Object.entries(panels)) localStorage.setItem(name, String(Number(value)));
  set({ panels });
}

/** Visible entities behind these nodes. */
export const membersOf = (keys: Iterable<string>): number[] => {
  const wanted = new Set(keys);
  return drawnOf(get()).nodes.flatMap((n) => (wanted.has(n.key) ? n.members : []));
};

/** Shows the address of a source page and asks before opening it. */
export const openPage = (source: string, input: Sample | null = null, page: SourcePage = "link", entity: number | null = null) =>
  attempt(async () => {
    const url = await call({ op: "source.link", args: { source, input, page } });
    set({ ask: { is: "page", url, source, input, page, entity } });
  });
/** The shell rebuilds the address, so the page can't make it open anything else. */
export const showPage = (source: string, input: Sample | null, page: SourcePage): Promise<boolean> =>
  attempt(() => client.openPage(source, input, page));

/** Suggested provider. Not used without consent. */
export const suggested: OnlineMap = { on: false, ...service };
export const chosenMap = (saved: OnlineMap | null): OnlineMap => (saved?.address ? saved : suggested);
export const readOnlineMap = (): Promise<boolean> => attempt(async () => {
  const onlineMap = await call({ op: "map.get" });
  // Changing this re-creates the tile layer.
  if (JSON.stringify(onlineMap) !== JSON.stringify(get().onlineMap)) set({ onlineMap });
});
export async function setOnlineMap(map: OnlineMap): Promise<void> {
  const onlineMap = await call({ op: "map.set", args: { map } });
  set({ onlineMap });
  say(onlineMap.on ? "say.map_online" : "say.map_offline");
}
/** Ask before enabling: the provider sees which area is viewed. */
export function toggleOnlineMap(): void {
  const { onlineMap } = get();
  const map = chosenMap(onlineMap);
  if (onlineMap?.on) return void attempt(() => setOnlineMap({ ...map, on: false }));
  set({ ask: { is: "confirm", title: "map.online_title", text: "map.online_text", yes: "map.online_yes", values: { host: hostOf(map.address) }, run: () => attempt(() => setOnlineMap({ ...map, on: true })) } });
}
export const openClaim = (claim: number) =>
  attempt(async () => {
    const page = await call({ op: "claim.page", args: { claim } });
    set({ ask: { is: "confirm", title: "page.title", text: "page.claim_text", yes: "page.open", values: { page }, run: () => attempt(() => client.openClaim(claim)) } });
  });
export const openReleases = () => attempt(() => client.openReleases());
export function openCredit(page: string): void {
  set({ ask: { is: "confirm", title: "page.title", text: "map.credit_text", yes: "page.open", values: { page }, run: () => attempt(() => client.openCredit()) } });
}
function hostOf(address: string): string {
  try {
    return new URL(address).host;
  } catch {
    return address;
  }
}

/** Maximum number of remembered pages. */
const VISITS = 5;
const other = (v: Visit) => (x: Visit) => x.source !== v.source || x.entity !== v.entity;
/** Remembers an opened page, to offer "Add result". */
export function noteVisit(visit: Visit): void {
  if (get().info?.read_only ?? true) return;
  set((s) => ({ visits: [visit, ...s.visits.filter(other(visit))].slice(0, VISITS) }));
}
export const leaveVisit = (visit: Visit) => set((s) => ({ visits: s.visits.filter(other(visit)) }));
