import type { Share } from "../work/quota";
import { type ColourBy, type Colouring, colouring, type SizeBy } from "../graph/views";
import type { Candidates, CaseInfo, CaseSummary, Dated, EntityRow, GraphRow, JobStatus, KnownNumber, Label, LinkRow, OnlineMap, PathScope, Position, RecipePlan, RecipeRow, RecipeStatus, RuleRow, Sample, SourceKind, SourcePage, SourceRow, WaitingPage, Why } from "@osint/client";
import { create } from "zustand";
import { narrow, type Range, type Sight, sight } from "../work/time";
import { type Picture, picture } from "../graph/collapse";
import { firstLanguage, type Key, type Lang, type Values } from "../i18n";

export type Page = "case" | "sources" | "recipes" | "rules" | "keys" | "settings" | "help" | "report";
export type Theme = "system" | "light" | "dark";
/** `undo` is the latest step of the case or a custom action. */
export type Toast = { key: Key; values?: Values; undo?: boolean | (() => unknown); bad?: boolean; id: number };

/** Open dialog. */
export type Ask =
  | { is: "add"; type?: string; at?: { x: number; y: number } }
  | { is: "run"; plan: RunPlan }
  /** Origin that needs approval. `again` retries the action. */
  | { is: "local"; source: string; name: string; address: string; again: () => unknown }
  | { is: "key"; source: string; name: string; address: string; again: () => unknown }
  /** Candidates. No list while loading. */
  | { is: "choose"; source: string; name: string; entity: number; graph: number; list: Candidates | null }
  /** Several numbers of one register. */
  | { is: "number"; source: string; name: string; entity: number; graph: number; fresh: boolean; numbers: KnownNumber[] }
  | { is: "merge"; ids: [number, number]; why?: Why[] }
  | { is: "relate"; ids: [number, number] }
  | { is: "fact"; id: number }
  | { is: "case" }
  | { is: "password"; name: string }
  | { is: "protect"; remove: boolean }
  | { is: "delete_case"; name: string }
  /** Import or export. */
  | { is: "import_case" }
  | { is: "export" }
  | { is: "import_table" }
  /** File metadata. Starts with a file picker if empty. `more`: files over the limit. */
  | { is: "files"; files: File[]; more: number }
  | { is: "put"; ids: number[] }
  | { is: "graph"; graph: GraphRow }
  | { is: "confirm"; title: Key; text: Key; yes: Key; no?: Key; values?: Values; danger?: boolean; run: () => unknown }
  | { is: "page"; url: string; source: string; input: Sample | null; page: SourcePage; entity: number | null }
  | { is: "result"; visit: Visit }
  /** Create or view a capture. */
  | { is: "capture"; id: number }
  | { is: "seen"; capture: number }
  /** Assign a waiting browser page. */
  | { is: "inbox"; page: WaitingPage };

/** Opened source page without notes yet. */
export type Visit = { source: string; name: string; entity: number; page: string };

/** The looked-up value becomes visible to others. */
export const isShared = (s: { shares: string[] }, types: Iterable<string>) => [...types].some((t) => s.shares.includes(t));

/**
 * Lookup preview. For recipes, `requests` is an upper bound. `choose`: pick a candidate first. `pick`: pick one of
 * these numbers first. `number`: use only this one.
 */
export type RunPlan = { sources: SourceRow[]; entities: number[]; requests: number; shares: Share[]; hosts: string[]; keys: string[]; fresh: boolean; choose?: boolean; pick?: KnownNumber[]; number?: string | null; recipe?: RecipePlan & { id: string } };

export type SourceStatus = "tested" | "untested" | "failing" | "needs_key" | "off";
/** Filters of the source list. Kept while a source is open. */
export type Library = { find: string; category: string | null; trash: boolean; favourites: boolean; kind: SourceKind | ""; input: string; status: SourceStatus | "" };
export const ALL_SOURCES: Library = { find: "", category: null, trash: false, favourites: false, kind: "", input: "", status: "" };

/** Result panel: paths, structure, timeline, insights, duplicates, accounts, changes or lookups. */
export type Finding = { is: "ways"; from: number; to: number; scope: PathScope } | { is: "whole" } | { is: "events" } | { is: "insights" } | { is: "same" } | { is: "changes"; entity: number } | { is: "lookups" };

export type App = {
  lang: Lang;
  theme: Theme;
  engine: "starting" | "ready" | "failed";
  version: string;
  page: Page;
  /** Id in the editor, empty for a new record. */
  editing: string | null;
  unsaved: boolean;
  library: Library;
  cases: CaseSummary[] | null;
  info: CaseInfo | null;
  loading: { done: number; total: number } | null;
  entities: ReadonlyMap<number, EntityRow>;
  links: ReadonlyMap<number, LinkRow>;
  graphs: GraphRow[];
  graph: number;
  /** Positions in the current graph. */
  places: ReadonlyMap<number, Position>;
  selected: ReadonlySet<number>;
  /** Links of the selected line. */
  line: number[] | null;
  /** Last result, kept so the user can return to it. */
  finding: Finding | null;
  findingOpen: boolean;
  /** Highlighted links. */
  trail: number[] | null;
  /** Dated claims, loaded when the timeline is opened. */
  timeline: boolean;
  dates: readonly Dated[] | null;
  /** Selected time range, `null` for all. */
  range: Range | null;
  /** Only what started in the range, instead of everything valid in it. */
  began: boolean;
  jobs: JobStatus[];
  chains: RecipeStatus[];
  recipes: RecipeRow[];
  rules: RuleRow[];
  /** Newest first. */
  visits: Visit[];
  sources: SourceRow[];
  /** Names of stored keys. */
  keys: ReadonlySet<string>;
  view: "graph" | "table" | "map" | "owners";
  /** Centre of the ownership view, chosen automatically if unset. */
  owner: number | null;
  /** `null` while loading. */
  onlineMap: OnlineMap | null;
  colourBy: ColourBy;
  sizeBy: SizeBy;
  /** Tags or sources, when used for colours. `null` while loading. */
  labels: readonly Label[] | null;
  confirmedOnly: boolean;
  frozen: boolean;
  /** Result limit per lookup. */
  results: number;
  groupAt: number;
  opened: ReadonlySet<string>;
  takenOut: ReadonlySet<number>;
  /** Incremented on every change of the case. */
  edition: number;
  ask: Ask | null;
  menu: { x: number; y: number; ids: number[] } | null;
  commands: boolean;
  toast: Toast | null;
  offline: boolean;
  /** Waiting browser pages. Independent of the open case. */
  waiting: readonly WaitingPage[];
  panels: Panels;
};

/** Visibility and width of the side panels. */
export type Panels = { left: boolean; right: boolean; leftWidth: number; rightWidth: number };
export const PANEL = { min: 170, max: 520 };
export const inPanel = (width: number) => Math.round(Math.min(PANEL.max, Math.max(PANEL.min, width)));

const read = (name: string) => localStorage.getItem(name);
const numeric = (name: string, normal: number, allowed?: number[]) => {
  const n = Number(read(name) ?? Number.NaN);
  return Number.isInteger(n) && (allowed ? allowed.includes(n) : n >= 0 && n <= 1000) ? n : normal;
};

export const RESULTS = [12, 50, 256, 1000, 10_000];
const theme = read("theme");
const width = (name: string, normal: number) => inPanel(Number(read(name) ?? normal) || normal);

/** Shows the whole case. Other graphs are subsets. */
export const MAIN = 1;

export const NO_CASE = {
  info: null,
  loading: null,
  entities: new Map(),
  links: new Map(),
  graphs: [],
  graph: MAIN,
  places: new Map(),
  selected: new Set<number>(),
  line: null,
  finding: null,
  findingOpen: false,
  trail: null,
  timeline: false,
  dates: null,
  range: null,
  began: false,
  colourBy: "type",
  sizeBy: "same",
  labels: null,
  opened: new Set<string>(),
  takenOut: new Set<number>(),
  jobs: [],
  chains: [],
  visits: [],
  menu: null
} satisfies Partial<App>;

export const useApp = create<App>(() => ({
  ...NO_CASE,
  lang: firstLanguage(),
  theme: theme === "light" || theme === "dark" ? theme : "system",
  engine: "starting",
  version: "",
  page: "case",
  editing: null,
  cases: null,
  unsaved: false,
  library: ALL_SOURCES,
  sources: [],
  recipes: [],
  rules: [],
  keys: new Set<string>(),
  view: "graph",
  owner: null,
  onlineMap: null,
  confirmedOnly: false,
  frozen: false,
  results: numeric("results", 256, RESULTS),
  groupAt: numeric("groupAt", 10),
  edition: 0,
  ask: null,
  commands: false,
  toast: null,
  offline: !navigator.onLine,
  waiting: [],
  panels: { left: read("left") !== "0", right: read("right") !== "0", leftWidth: width("leftWidth", 214), rightWidth: width("rightWidth", 300) }
}));

export const get = useApp.getState;
export const set = useApp.setState;

type Inside = Pick<App, "entities" | "places" | "graph">;
let within: { entities: App["entities"]; places: App["places"]; graph: number; is: App["entities"] } | null = null;

/** Entities of the current graph, memoised. */
export function inGraph(s: Inside): App["entities"] {
  if (s.graph === MAIN) return s.entities;
  const w = within;
  if (w && w.entities === s.entities && w.graph === s.graph) {
    if (w.places === s.places) return w.is;
    // Moving nodes changes positions, not members.
    let n = 0;
    for (const id of s.places.keys()) if (s.entities.has(id)) n += w.is.has(id) ? 1 : Number.POSITIVE_INFINITY;
    if (n === w.is.size) {
      w.places = s.places;
      return w.is;
    }
  }
  within = { entities: s.entities, places: s.places, graph: s.graph, is: new Map([...s.entities].filter(([id]) => s.places.has(id))) };
  return within.is;
}

type Shown = Inside & Pick<App, "links" | "groupAt" | "opened" | "takenOut" | "confirmedOnly">;
let last: { from: Shown; inside: App["entities"]; pins: string; is: Picture } | null = null;

/** Collapsed graph, memoised. */
export function shownOf(s: Shown): Picture {
  const l = last;
  const inside = inGraph(s);
  const same = l !== null && l.inside === inside && (["links", "groupAt", "opened", "takenOut", "confirmedOnly"] as const).every((k) => l.from[k] === s[k]);
  if (l && same && l.from.places === s.places) return l.is;
  const pinned = [...s.places.values()].filter((p) => p.pinned).map((p) => p.entity);
  const pins = pinned.join();
  // Moving a node must not recompute this for 10,000 entities.
  if (l && same && l.pins === pins) {
    l.from = s;
    return l.is;
  }
  last = { from: s, inside, pins, is: picture(inside, s.links, { ...s, alone: new Set([...s.takenOut, ...pinned]) }) };
  return last.is;
}

type Timed = Inside & Pick<App, "links" | "confirmedOnly" | "dates" | "range" | "began">;
let sighted: { from: Timed; inside: App["entities"]; is: Sight } | null = null;

export const linksIn = (inside: App["entities"], { links, confirmedOnly }: Pick<App, "links" | "confirmedOnly">) =>
  [...links.values()].filter((l) => inside.has(l.from) && inside.has(l.to) && (!confirmedOnly || l.support.confidence === "confirmed"));

/** Entities and links hidden by the time filter, and undated ones. `null` if the timeline is closed. */
export function sightOf(s: Timed): Sight | null {
  if (!s.dates) return null;
  const inside = inGraph(s);
  const now = sighted;
  if (now && now.inside === inside && (["links", "confirmedOnly", "dates", "range", "began"] as const).every((k) => now.from[k] === s[k])) return now.is;
  sighted = { from: s, inside, is: sight(inside, linksIn(inside, s), s.dates, s.range, s.began) };
  return sighted.is;
}

let seen: { inside: App["entities"]; sight: Sight; is: App["entities"] } | null = null;
/** Visible entities of the current graph. */
export function inSight(s: Timed): App["entities"] {
  const inside = inGraph(s);
  const now = sightOf(s);
  if (!now?.out.size) return inside;
  if (seen?.inside !== inside || seen.sight !== now) seen = { inside, sight: now, is: new Map([...inside].filter(([id]) => !now.out.has(id))) };
  return seen.is;
}

let narrowed: { all: Picture; sight: Sight; is: Picture } | null = null;
export function drawnOf(s: Shown & Timed): Picture {
  const all = shownOf(s);
  const now = sightOf(s);
  if (!now) return all;
  if (narrowed?.all !== all || narrowed.sight !== now) narrowed = { all, sight: now, is: narrow(all, now, s.links) };
  return narrowed.is;
}

let coloured: { inside: App["entities"]; by: ColourBy; labels: App["labels"]; is: Colouring | null } | null = null;
/** Visible colour groups, `null` when colouring by type. */
export function coloursOf(s: Timed & Pick<App, "colourBy" | "labels">): Colouring | null {
  if (s.colourBy === "type" || (s.colourBy !== "confidence" && !s.labels)) return null;
  const inside = inSight(s);
  const c = coloured;
  if (c?.inside !== inside || c.by !== s.colourBy || c.labels !== s.labels) coloured = { inside, by: s.colourBy, labels: s.labels, is: colouring(s.colourBy, inside, s.labels ?? []) };
  return coloured?.is ?? null;
}
