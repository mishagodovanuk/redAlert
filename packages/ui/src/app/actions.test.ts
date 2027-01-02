import { ApiFailure, type ClaimRow, Client, type EntityRow, type JobStatus, type LinkRow, type Position, type SourceEntry, type SourceRecord, type SourceRow } from "@osint/client";
import { mockWith } from "@osint/client/mock";
import { beforeEach, expect, test, vi } from "vitest";

// `state.ts` reads localStorage on import.
vi.stubGlobal("localStorage", { getItem: () => null, setItem: () => {} });
const act = await import("./actions");
const { drawnOf, get, inGraph, inSight, MAIN, NO_CASE, set, shownOf, useApp } = await import("./state");
const does = await import("../sources/do");
const { fromField, isDue, toField } = await import("../work/CaseAsks");
const { blocksOf } = await import("../parts/guide");
const { default: guideEn } = await import("../i18n/guide.en.md?raw");
const { default: guideUk } = await import("../i18n/guide.uk.md?raw");
const { isWebPage } = await import("../work/Pages");
const { decode, withRole } = await import("../work/Exchange");

const row = (id: string, more: Partial<SourceRow> = {}) =>
  ({ id, name: id, enabled: true, credential: null, key_optional: false, test_passed: null, categories: [], ...more }) as SourceRow;
let asked: string[] = [];
let list: SourceRow[] = [];
beforeEach(() => {
  asked = [];
  list = [row("a"), row("b", { enabled: false })];
  const change = (id: string, enabled: boolean) => {
    list = list.map((s) => (s.id === id ? { ...s, enabled } : s));
    return null;
  };
  act.connect(new Client(mockWith({
    "source.list": () => list,
    "credential.list": () => ({ credentials: [], lasting: true }),
    "source.delete": ({ args }) => { asked.push(`delete ${args.source}`); return null; },
    "source.restore": ({ args }) => { asked.push(`restore ${args.source}`); return change(args.source, false); },
    "source.enable": ({ args }) => { asked.push(`${args.on ? "on" : "off"} ${args.source}`); return change(args.source, args.on); }
  } as Parameters<typeof mockWith>[0])));
  set({ sources: list, ask: null, unsaved: false, toast: null, page: "sources", editing: null });
});

test("undoing a deletion brings sources back as they were", async () => {
  await does.remove(["a", "b"]);
  const undo = get().toast?.undo;
  if (typeof undo !== "function") throw new Error("nothing offered");
  await undo();
  expect(asked).toEqual(["delete a", "delete b", "restore a", "on a", "restore b"]);
  expect(get().sources.map((s) => s.enabled)).toEqual([true, false]);
});

test("a source from the trash arrives switched off", async () => {
  await does.restore(["a"]);
  expect(asked).toEqual(["restore a"]);
  expect(get().toast?.key).toBe("say.restored_off");
});

test("an old offer to undo goes away with the next change", async () => {
  await does.remove(["a"]);
  await does.enable(["b"], true);
  expect(get().toast).toBeNull();
});

test("a failure is said and does not stop the window", async () => {
  expect(await does.change(() => act.call({ op: "source.defaults" }))).toBe(false);
  expect(get().toast).toMatchObject({ key: "error.no_case_open", bad: true });
});

test("nothing unsaved is left without asking", () => {
  set({ editing: "a", unsaved: true });
  act.go("keys");
  expect(get().page).toBe("sources");
  const { ask } = get();
  if (ask?.is !== "confirm") throw new Error("not asked");
  ask.run();
  expect(get()).toMatchObject({ page: "keys", editing: null, unsaved: false });
});

test("what a source is waiting for", () => {
  const keys = new Set(["Mine"]);
  const status = (more: Partial<SourceRow>) => does.statusOf(row("x", more), keys);
  expect(status({ enabled: false, credential: "Other" })).toBe("off");
  expect(status({ credential: "Other" })).toBe("needs_key");
  expect(status({ credential: "Other", key_optional: true })).toBe("untested");
  expect(status({ credential: "Mine", test_passed: true })).toBe("tested");
  expect(status({ test_passed: false })).toBe("failing");
});

const entity = (id: number) =>
  [id, { id, type: "domain", value: `v${id}`, display: `e${id}`, support: { confidence: "confirmed", sources: 1, origins: 1 }, notes: 0, tags: 0, shared: false }] as [number, EntityRow];
const place = (id: number, x = 0) => [id, { entity: id, x, y: 0, pinned: false }] as [number, Position];
const link = (id: number, from: number, to: number) =>
  [id, { id, from, to, relation: "r", support: { confidence: "confirmed", sources: 1, origins: 1 } }] as [number, LinkRow];
/** Three linked entities, the first two in graph 2. */
const inSecond = () =>
  set({
    ...NO_CASE, page: "case", graph: 2, graphs: [{ id: 1, name: "" }, { id: 2, name: "Mail" }],
    info: { name: "Case", protected: false, details: { purpose: "", out_of_scope: "", review: null }, read_only: false, entities: 3, links: 2, undo: null, redo: null },
    entities: new Map([entity(1), entity(2), entity(3)]), links: new Map([link(1, 1, 2), link(2, 2, 3)]), places: new Map([place(1), place(2)])
  });

test("a graph holds what has a place in it, and the main one everything", () => {
  inSecond();
  const before = inGraph(get());
  expect([...before.keys()]).toEqual([1, 2]);
  expect(shownOf(get()).lines.map((l) => l.key)).toEqual(["1>2"]);
  const picture = shownOf(get());
  set({ places: new Map([place(1, 50), place(2)]) });
  expect(inGraph(get())).toBe(before);
  expect(shownOf(get())).toBe(picture);
  set({ places: new Map([place(1), place(3)]) });
  expect([...inGraph(get()).keys()]).toEqual([1, 3]);
  set({ graph: MAIN });
  expect(inGraph(get())).toBe(get().entities);
});

test("selecting stays inside the graph", () => {
  inSecond();
  act.select([2]);
  act.selectNeighbours();
  expect([...get().selected].toSorted()).toEqual([1, 2]);
  act.select([1]);
  act.invert();
  expect([...get().selected]).toEqual([2]);
});

test("results go to the graph their lookup was started from, also if another is on the screen", async () => {
  inSecond();
  const placed: [number | null | undefined, number[]][] = [];
  const kept = new Map<number, Position[]>([[1, [1, 2, 3].map((i) => place(i)[1])], [2, [1, 2].map((i) => place(i)[1])]]);
  let polls = 0;
  let running = true;
  const job = { job: 7, recipe: null, entity: 2, source: "a", source_name: "a", number: null, instead_of: null, run: 5, results: 1, new_claims: 1, problem: null, detail: null };
  act.connect(new Client(mockWith({
    "run.start": () => [7],
    "run.entities": () => [2, 3],
    "case.info": () => ({ name: "Case", protected: false, details: { purpose: "", out_of_scope: "", review: null }, read_only: false, entities: 3, links: 2, undo: null, redo: null }),
    "graph.list": () => [{ id: 1, name: "" }, { id: 2, name: "Mail" }],
    "graph.positions": ({ args }) => kept.get(args.graph ?? 1) ?? [],
    "graph.place": ({ args }) => {
      placed.push([args.graph, args.positions.map((p) => p.entity)]);
      return null;
    },
    "entity.list": () => [1, 2, 3].map((i) => entity(i)[1]),
    "link.list": () => [link(1, 1, 2)[1], link(2, 2, 3)[1]],
    "job.list": () => {
      if (polls++) running = false;
      return { version: polls, waiting_pages: 0, recipes: [], jobs: polls > 1 ? [] : [{ ...job, state: "done", outcome: "found" }] };
    }
  } as Parameters<typeof mockWith>[0])));
  await act.start({ sources: [row("a")], entities: [2], requests: 1, shares: [], hosts: [], keys: [], fresh: false });
  await act.showGraph(MAIN);
  await act.followJobs(() => running);
  expect(placed).toEqual([[2, [3]]]);
  expect(get().graph).toBe(MAIN);
});

test("a graph that undo took away leaves the screen together with its places", async () => {
  inSecond();
  const seen: [number, number][] = [];
  const stop = useApp.subscribe((s) => seen.push([s.graph, s.places.size]));
  let placed = 0;
  act.connect(new Client(mockWith({
    "case.info": () => ({ name: "Case", protected: false, details: { purpose: "", out_of_scope: "", review: null }, read_only: false, entities: 3, links: 0, undo: null, redo: null }),
    "graph.list": () => [{ id: 1, name: "" }],
    "graph.positions": () => [1, 2, 3].map((i) => place(i)[1]),
    "graph.place": () => { placed++; return null; },
    "entity.list": () => [1, 2, 3].map((i) => entity(i)[1]),
    "link.list": () => []
  } as Parameters<typeof mockWith>[0])));
  await act.reload();
  stop();
  expect(get().graph).toBe(MAIN);
  expect(seen.every(([graph, places]) => graph !== MAIN || places === 3)).toBe(true);
  expect(placed).toBe(0);
});

test("a graph that arrives after its case was closed is not shown", async () => {
  inSecond();
  let answer: (places: Position[]) => void = () => {};
  act.connect(new Client(async (request) => {
    if (request.op === "graph.positions") return { op: request.op, data: await new Promise<Position[]>((r) => { answer = r; }) };
    return { op: request.op, data: request.op === "case.list" ? [] : null } as never;
  }));
  const showing = act.showGraph(MAIN);
  await act.closeCase();
  answer([place(9)[1]]);
  await showing;
  expect(get().places.size).toBe(0);
});

test("a key is tried until a source can tell whether it works", async () => {
  const says: Record<string, { outcome: string; problem: string | null }> = {
    down: { outcome: "could_not_check", problem: "unavailable" }, no: { outcome: "could_not_check", problem: "bad_key" },
    empty: { outcome: "nothing_found", problem: null }, partly: { outcome: "partly_done", problem: "bad_key" }
  };
  act.connect(new Client(mockWith({
    "source.test": ({ args }) => { asked.push(args.source ?? ""); return says[args.source ?? ""]; }
  } as Parameters<typeof mockWith>[0])));
  const user = (id: string, sample = true) => ({ id, record: { name: id, auth: sample ? { sample: { type: "domain", value: "example.com" } } : {} } as SourceRecord });
  expect(await does.tryKey([user("down"), user("empty"), user("no")])).toMatchObject({ is: "works", source: "empty" });
  expect(asked).toEqual(["down", "empty"]);
  expect(await does.tryKey([user("no")])).toMatchObject({ is: "wrong" });
  expect(await does.tryKey([user("partly")])).toMatchObject({ is: "wrong" });
  expect(await does.tryKey([user("down")])).toMatchObject({ is: "unclear", problem: "unavailable" });
  expect(await does.tryKey([user("x", false)])).toBeNull();
});

test("a small lookup is asked about only if a limit is in the way", async () => {
  let left = 1;
  const started: string[] = [];
  act.connect(new Client(mockWith({
    "source.get": () => ({ record: {} as SourceRecord }) as SourceEntry,
    "source.preview": () => ({ requests: 1, hosts: [], credential: null }),
    "source.quota": ({ args }) => args.sources.map((source) => ({ source, paused_until: null, key: null, shared_with: [], allowances: [{ span: "day", limit: 5, left }] })),
    "run.start": ({ args }) => { started.push(args.source); return [started.length]; }
  } as Parameters<typeof mockWith>[0])));
  const sources = [row("a", { contact: "passive", shares: [] })];
  set({ ...NO_CASE, sources, ask: null, entities: new Map([entity(1), entity(2)]) });
  await act.lookUp(["a"], [1]);
  expect([started, get().ask]).toEqual([["a"], null]);
  left = 0;
  await act.lookUp(["a"], [1]);
  expect(started).toEqual(["a"]);
  expect(get().ask).toMatchObject({ is: "run", plan: { requests: 1, shares: [{ source: "a", requests: 1, quota: { allowances: [{ left: 0 }] } }] } });
});

test("the user's word about shared use is kept only where the sources say something else", async () => {
  const done: string[] = [];
  act.connect(new Client(mockWith({
    "claim.delete": ({ args }) => { done.push(`delete ${args.claim}`); return null; },
    "property.add": ({ args }) => { done.push(`${args.name} ${args.value}`); return null; },
    "case.info": () => ({ name: "Case", protected: false, details: { purpose: "", out_of_scope: "", review: null }, read_only: false, entities: 0, links: 0, undo: null, redo: null }),
    "graph.list": () => [{ id: 1, name: "" }], "graph.positions": () => [], "entity.list": () => [], "link.list": () => []
  } as Parameters<typeof mockWith>[0])));
  const claim = (id: number, maker: string, value: string) => ({ id, maker, value, property: "used_by_many" }) as ClaimRow;
  await act.setShared(1, [], true);
  await act.setShared(1, [claim(1, "source", "CDN")], false);
  await act.setShared(1, [claim(1, "source", "CDN"), claim(2, "user", "no")], true);
  expect(done).toEqual(["used_by_many yes", "used_by_many no", "delete 2"]);
});

const lookup = (job: number, state: string, recipe: number | null = null) =>
  ({ job, recipe, state, entity: 2, source: "a", source_name: "a", number: null, instead_of: null, run: state === "done" ? job : null, results: 0, new_claims: 0, outcome: null, problem: null, detail: null }) as JobStatus;

test("lookups that did not change stay in the list", async () => {
  inSecond();
  const answers = [[lookup(1, "running"), lookup(2, "waiting")], [lookup(2, "running")], [lookup(3, "waiting")]];
  let polls = 0;
  act.connect(new Client(mockWith({ "job.list": () => ({ version: ++polls, waiting_pages: 0, recipes: [], jobs: answers[polls - 1] ?? [] }) } as Parameters<typeof mockWith>[0])));
  await act.followJobs(() => polls < 3);
  expect(get().jobs.map((j) => [j.job, j.state])).toEqual([[1, "running"], [2, "running"], [3, "waiting"]]);
});

test("a recipe says first what it does at most, and its results go where it was started", async () => {
  inSecond();
  const recipe = { id: "r", revision: 1, recipe: { name: "R", description: "", input: ["domain"], steps: [] } };
  const plan = {
    name: "R", hosts: ["https://a.example"], credentials: [], left_out: [{ source: "x", name: "X", because: "needs_key" }],
    steps: [{ types: ["domain"], most: 1, sources: [{ source: "a", requests: 2 }] }, { types: ["ip"], most: 10, sources: [{ source: "a", requests: 20 }, { source: "c", requests: 10 }] }]
  };
  const done: string[] = [];
  let polls = 0;
  act.connect(new Client(mockWith({
    "source.list": () => [row("a", { shares: [] }), row("c", { shares: [] })], "credential.list": () => ({ credentials: [], lasting: true }),
    "source.quota": () => [], "recipe.preview": () => plan,
    "recipe.start": ({ args }: { args: { id: string; entities: number[] } }) => { done.push(`start ${args.id} ${args.entities}`); return 50; },
    "run.entities": () => [2, 3], "case.info": () => get().info, "graph.list": () => get().graphs,
    "graph.positions": () => [1, 2].map((i) => place(i)[1]),
    "graph.place": ({ args }: { args: { graph: number; positions: Position[] } }) => { done.push(`place ${args.graph} ${args.positions.map((p) => p.entity)}`); return null; },
    "entity.list": () => [1, 2, 3].map((i) => entity(i)[1]), "link.list": () => [],
    "job.list": () => ({ version: ++polls, waiting_pages: 0, jobs: polls > 1 ? [] : [lookup(51, "done", 50)], recipes: polls > 1 ? [] : [{ run: 50, name: "R", state: "done", step: 1, steps: 2, lookups: 1, left: 0, shared: 0, problem: null }] })
  } as unknown as Parameters<typeof mockWith>[0])));
  set({ recipes: [recipe], ask: null });
  expect(act.recipesFor([1, 2])).toEqual([recipe]);
  expect(act.recipesFor([9])).toEqual([]);
  await act.askRecipe("r", [1]);
  const { ask } = get();
  if (ask?.is !== "run") throw new Error("not asked");
  expect(done).toEqual([]);
  expect(ask.plan).toMatchObject({ requests: 32, shares: [{ source: "a", requests: 22 }, { source: "c", requests: 10 }], recipe: { id: "r" } });
  await act.start(ask.plan);
  await act.followJobs(() => polls < 2);
  expect(done).toEqual(["start r 1", "place 2 3"]);
  expect(get().chains).toMatchObject([{ run: 50, state: "done" }]);
});

const details = { purpose: "", out_of_scope: "", review: null };
const info = { name: "Quay", protected: true, details, read_only: false, entities: 0, links: 0, undo: null, redo: null };

test("a case with a password asks for it, and a wrong one is not opened", async () => {
  const tried: (string | null | undefined)[] = [];
  act.connect(new Client(mockWith({
    "case.open": ({ args }: { args: { password?: string | null } }) => {
      tried.push(args.password);
      if (!args.password) throw new ApiFailure({ code: "needs_password" });
      throw new ApiFailure({ code: "wrong_password" });
    }
  } as Parameters<typeof mockWith>[0])));
  set({ ...NO_CASE, info: null });
  expect(await act.openCase("Quay")).toBe(false);
  expect(get().ask).toEqual({ is: "password", name: "Quay" });
  let said = "";
  expect(await act.unlockCase("Quay", "not this one", (code) => { said = code; return true; })).toBe(false);
  expect([said, get().toast, get().info, tried]).toEqual(["wrong_password", null, null, [undefined, "not this one"]]);
});

test("if a password cannot be set and the case stays closed, it leaves the screen", async () => {
  act.connect(new Client(mockWith({
    "case.protect": () => { throw new ApiFailure({ code: "storage" }); },
    "case.info": () => { throw new ApiFailure({ code: "no_case_open" }); },
    "case.list": () => []
  } as Parameters<typeof mockWith>[0])));
  set({ ...NO_CASE, info });
  expect(await act.protectCase(null, "ten characters", (code) => code === "wrong_password")).toBe(false);
  expect(get().info).toBeNull();
  expect(get().toast).toMatchObject({ key: "error.storage", bad: true });
});

test("a day is kept as the start of the day in UTC, and is due from then on", () => {
  const day = Date.UTC(2027, 0, 31);
  expect([toField(day), fromField("2027-01-31"), toField(null), fromField("")]).toEqual(["2027-01-31", day, "", null]);
  const due = (now: number) => isDue({ ...info, details: { ...details, review: day } }, now);
  expect([due(day - 1), due(day), isDue(info, day)]).toEqual([false, true, false]);
});

test("tables of spreadsheets are read in the encoding they have", () => {
  const word = "Їжак, €";
  expect(decode(new TextEncoder().encode(word), "uk")).toBe(word);
  expect(decode(Uint8Array.of(0xaf, 0xe6, 0xe0, 0xea), "uk")).toBe("Їжак");
  expect(decode(Uint8Array.of(0x63, 0x61, 0x66, 0xe9), "en")).toBe("café");
  expect(decode(Uint8Array.of(0xff, 0xfe, 0x07, 0x04), "en")).toBe("Ї");
  expect(decode(Uint8Array.of(0xfe, 0xff, 0x04, 0x07), "en")).toBe("Ї");
});

test("a meaning stands over one column only, a property over many", () => {
  const start = [{ is: "value" }, { is: "property", name: "a" }, { is: "skip" }] as const;
  expect(withRole([...start], 2, "value", "c")).toEqual([{ is: "skip" }, { is: "property", name: "a" }, { is: "value" }]);
  expect(withRole([...start], 2, "property", "c")).toEqual([{ is: "value" }, { is: "property", name: "a" }, { is: "property", name: "c" }]);
});

test("an imported table says what was left out and can be undone at once", async () => {
  const plan = { separator: "comma", header: false, columns: [{ is: "value" }], confidence: "possible" } as const;
  act.connect(new Client(mockWith({
    "table.import": () => ({ saved: { entities: [], links: [], new_claims: 0, hidden: 0 }, bad: 2 }),
    "case.info": () => { throw new ApiFailure({ code: "no_case_open" }); }
  } as unknown as Parameters<typeof mockWith>[0])));
  expect(await act.importTable("a", { ...plan, columns: [...plan.columns] }, () => true)).toBe(true);
  expect(get().toast).toMatchObject({ key: "say.table_added_bad", values: { bad: 2 }, undo: true });
  act.connect(new Client(mockWith({ "table.import": () => { throw new ApiFailure({ code: "too_large" }); } } as unknown as Parameters<typeof mockWith>[0])));
  let seen = "";
  expect(await act.importTable("a", { ...plan, columns: [...plan.columns] }, (c) => { seen = c; return true; })).toBe(false);
  expect(seen).toBe("too_large");
});

test("a graph of another program opens as it was drawn, or joins the one on the screen", async () => {
  const facts = { file: 7, name: "a.mtgx" } as unknown as Parameters<typeof act.addGraphFile>[0];
  const asked: unknown[] = [];
  const answers = {
    "graph_file.add": ({ args }: { args: { gap: number | null } }) => { asked.push(args); return { saved: { entities: [1, 2], links: [], new_claims: 3, hidden: 0 }, graphs: args.gap ? [5] : [] }; },
    "graph.positions": () => [],
    "case.info": () => { throw new ApiFailure({ code: "storage" }); }
  };
  act.connect(new Client(mockWith(answers as unknown as Parameters<typeof mockWith>[0])));
  set({ ...NO_CASE, info });
  expect(await act.addGraphFile(facts, false, () => true)).toBe(true);
  expect(get().graph).toBe(1);
  set({ view: "table" });
  expect(await act.addGraphFile(facts, true, () => true)).toBe(true);
  expect(get().view).toBe("graph");
  expect(get().graph).toBe(5);
  expect(asked).toEqual([{ file: 7, gap: null }, { file: 7, gap: 90 }]);
  expect(get().toast).toMatchObject({ key: "say.graph_file_added", undo: true });
  act.connect(new Client(mockWith({ "graph_file.add": () => { throw new ApiFailure({ code: "not_found" }); } } as unknown as Parameters<typeof mockWith>[0])));
  let seen = "";
  expect(await act.addGraphFile(facts, true, (c) => { seen = c; return true; })).toBe(false);
  expect(seen).toBe("not_found");
});

const visit = (source: string, entity = 1) => ({ source, name: source, entity, page: `https://pages.example/${source}` });

test("the last pages that were opened are remembered, each once", () => {
  set({ ...NO_CASE, info });
  for (const s of ["a", "b", "a", "c", "d", "e", "f"]) act.noteVisit(visit(s));
  act.noteVisit(visit("f", 2));
  expect(get().visits.map((v) => `${v.source}${v.entity}`)).toEqual(["f2", "f1", "e1", "d1", "c1"]);
  act.leaveVisit(visit("f"));
  expect(get().visits.map((v) => v.source)).toEqual(["f", "e", "d", "c"]);
  set({ ...NO_CASE, info: { ...info, read_only: true } });
  act.noteVisit(visit("a"));
  expect(get().visits).toEqual([]);
});

test("what a page said is added once, and a refused result keeps the page", async () => {
  const result = { page: "https://pages.example/a", found: [], relation: "related_to", share: null, fact: null, quote: null, picture: null, confidence: "likely" } as const;
  const sent: unknown[] = [];
  const answer = (entities: number[]) => act.connect(new Client(mockWith({
    "page.add": ({ args }: { args: unknown }) => { sent.push(args); return { entities, links: [], new_claims: 0, hidden: 0 }; },
    "case.info": () => { throw new ApiFailure({ code: "no_case_open" }); }
  } as unknown as Parameters<typeof mockWith>[0])));
  set({ ...NO_CASE, info, visits: [visit("a"), visit("b")] });
  act.connect(new Client(mockWith({ "page.add": () => { throw new ApiFailure({ code: "invalid_value" }); } } as unknown as Parameters<typeof mockWith>[0])));
  expect(await act.addPage(visit("a"), { ...result, found: [] }, (c) => c === "invalid_value")).toBe(false);
  expect(get().visits).toHaveLength(2);
  answer([1, 7]);
  expect(await act.addPage(visit("a"), { ...result, found: [] }, () => false)).toBe(true);
  expect(sent).toEqual([{ source: "a", entity: 1, result }]);
  expect(get().visits.map((v) => v.source)).toEqual(["b"]);
  // The input doesn't count as a result.
  expect(get().toast).toMatchObject({ key: "say.page_added", values: { count: 1 }, undo: true });
  answer([1]);
  await act.addPage(visit("b"), { ...result, found: [] }, () => false);
  expect(get().toast?.key).toBe("say.page_nothing");
});

test("a name is asked about, a number of the right register is not", () => {
  const requests = [{ choose: true }, { choose: false, register: "lei" }];
  expect(["?harbour:harbour", "gb_coh:1", "leicester:1", "lei:1"].map((v) => act.asksWho(requests, v))).toEqual([true, true, true, false]);
  expect(act.asksWho([{ choose: false }], "?a:a")).toBe(false);
  expect(act.asksWho(undefined, "?a:a")).toBe(false);
});

test("the picked one takes the place of the name and is looked up", async () => {
  const sent: unknown[] = [];
  const named = { ...entity(1)[1], type: "company", value: "?harbour:harbour", display: "Harbour" };
  const found = [{ name: "Harbour Ltd", id: "lei:1", facts: [], links: [] }, { name: "Harbour GmbH", id: "lei:2", facts: [], links: [] }];
  const answers = {
    "source.get": () => ({ record: { requests: [{ choose: true }, { register: "lei" }] } as unknown as SourceRecord }) as SourceEntry,
    "source.preview": () => ({ requests: 1, hosts: [], credential: null }),
    "source.quota": () => [],
    "candidate.find": () => ({ list: 4, outcome: "found", problem: null, detail: null, found }),
    "candidate.choose": ({ args }: { args: unknown }) => { sent.push(args); return { entities: [9, 8], links: [], new_claims: 1, hidden: 0 }; },
    "entity.get": ({ args }: { args: { entity: number } }) => ({ entity: { ...named, id: args.entity, value: args.entity === 8 ? "lei:2" : "Quay 1" } }),
    "graph.place": ({ args }: { args: unknown }) => { sent.push(args); return null; },
    "graph.positions": () => [],
    "run.numbers": () => [],
    "run.start": ({ args }: { args: unknown }) => { sent.push(args); return [1]; }
  };
  act.connect(new Client(mockWith(answers as unknown as Parameters<typeof mockWith>[0])));
  const start = () => set({ ...NO_CASE, info, ask: null, sources: [row("a", { contact: "passive", shares: [] })], entities: new Map([[1, named]]), places: new Map([[1, { entity: 1, x: 3, y: 4, pinned: false }]]) });
  start();
  await act.lookUp(["a"], [1]);
  expect(sent).toEqual([]);
  const ask = get().ask;
  if (ask?.is !== "choose") throw new Error("not asked");
  expect(ask.list?.found).toHaveLength(2);
  await act.pickWho(ask, [1], true);
  expect(sent).toEqual([
    { list: 4, picked: [1], same: true },
    { graph: MAIN, positions: [{ entity: 8, x: 3, y: 4, pinned: false }], automatic: true },
    expect.objectContaining({ source: "a", entity: 8 })
  ]);
  start();
  sent.length = 0;
  await act.pickWho(ask, [], false);
  expect(sent).toEqual([{ list: 4, picked: [], same: false }]);
  expect(get().toast).toMatchObject({ key: "say.none_of_them", undo: true });
});

test("a known number is used, several are for the user to pick, and each counts as a request", async () => {
  const sent: unknown[] = [];
  const number = (n: string) => ({ with: { number: n, by: ["b"], by_user: false, confidence: "likely" }, stated: true });
  let numbers = { numbers: [number("lei:1")], pick: false, lookups: 1 };
  const answers = {
    "source.get": () => ({ record: { requests: [{ choose: true }, { register: "lei" }] } as unknown as SourceRecord }) as SourceEntry,
    "source.preview": () => ({ requests: 8, hosts: [], credential: null }),
    "source.quota": () => [],
    "run.numbers": () => [{ source: "a", entity: 1, ...numbers }],
    "run.start": ({ args }: { args: unknown }) => { sent.push(args); return [1]; }
  };
  act.connect(new Client(mockWith(answers as unknown as Parameters<typeof mockWith>[0])));
  const named = { ...entity(1)[1], type: "company", value: "wikidata:Q1", display: "Harbour" };
  set({ ...NO_CASE, info, ask: null, sources: [row("a", { contact: "passive", shares: [] })], entities: new Map([[1, named]]) });
  await act.lookUp(["a"], [1]);
  expect(get().ask).toBeNull();
  expect(sent).toEqual([expect.objectContaining({ source: "a", entity: 1, number: null })]);

  numbers = { numbers: [number("lei:1"), number("lei:2")], pick: true, lookups: 1 };
  await act.lookUp(["a"], [1]);
  const ask = get().ask;
  if (ask?.is !== "number") throw new Error("not asked");
  expect(sent).toHaveLength(1);
  await act.runWith(ask, "lei:2");
  expect(sent[1]).toMatchObject({ source: "a", entity: 1, number: "lei:2" });

  set({ ask: null });
  numbers = { numbers: [number("lei:1"), number("gb:2"), number("us:3")], pick: false, lookups: 3 };
  await act.lookUp(["a"], [1]);
  expect(get().ask).toMatchObject({ is: "run", plan: { requests: 24 } });
});

test("only the address of a web page is taken as one", () => {
  expect(["https://a.example/x?y=1", " http://a.example "].map(isWebPage)).toEqual([true, true]);
  expect(["", "a.example", "https://", "file:///c:/a", "javascript:alert(1)"].map(isWebPage)).toEqual([false, false, false, false, false]);
});

test("the guide says the same in both languages, in the form the app can show", () => {
  const [a, b] = [blocksOf(guideEn), blocksOf(guideUk)];
  const form = (x: typeof a) => x.map((y) => ("items" in y ? `${y.is} ${y.items.length}` : y.is));
  expect(form(b)).toEqual(form(a));
  expect(a.filter((x) => x.is === "title")).toHaveLength(5);
  // No Markdown left, each list is a block of its own.
  for (const x of [...a, ...b]) if (x.is === "text") expect(x.text).not.toMatch(/^(#|-|\d+\.) | - /);
});

test("the sample case is made once and then opened again", async () => {
  const done: string[] = [];
  let there: unknown[] = [];
  act.connect(new Client(mockWith({
    "case.list": () => there,
    "case.import": ({ args }: { args: { name: string; text: string } }) => { done.push(`import ${args.name} ${JSON.parse(args.text).format}`); throw new ApiFailure({ code: "storage" }); },
    "case.open": ({ args }: { args: { name: string } }) => { done.push(`open ${args.name}`); throw new ApiFailure({ code: "storage" }); }
  } as unknown as Parameters<typeof mockWith>[0])));
  set({ ...NO_CASE, cases: [] });
  await act.openSample("Sample");
  // The start page still has the old list.
  there = [{ name: "Sample", modified: 0, protected: false }];
  await act.openSample("Sample");
  expect(done).toEqual(["import Sample osint-graph-case", "open Sample"]);
});

test("a favourite is marked in the list without reading it again", async () => {
  const marked: unknown[] = [];
  act.connect(new Client(mockWith({ "source.favourite": ({ args }: { args: unknown }) => { marked.push(args); return null; } } as unknown as Parameters<typeof mockWith>[0])));
  await does.favourite("b", true);
  expect(marked).toEqual([{ source: "b", on: true }]);
  expect(get().sources.map((s) => s.favourite ?? false)).toEqual([false, true]);
});

test("a connection is lit as a whole, and looking at something else puts it away but keeps the way back", async () => {
  const entity = (id: number) => ({ id, type: "domain", value: `d${id}`, display: `d${id}`, support: { confidence: "likely", sources: 1, origins: 1 }, notes: 0, tags: 0, shared: false }) as EntityRow;
  const link = (id: number, from: number, to: number) => ({ id, from, to, relation: "x", support: { confidence: "likely", sources: 1, origins: 1 } }) as LinkRow;
  // Twelve similar neighbours of 1, one of them linked to 20.
  const alike = Array.from({ length: 12 }, (_, i) => i + 2);
  const entities = new Map([1, ...alike, 20].map((id) => [id, entity(id)]));
  const links = new Map(alike.flatMap((id) => [link(id, 1, id), link(id + 100, id, 20)]).map((l) => [l.id, l]));
  set({ ...NO_CASE, entities, links, groupAt: 10 });
  expect(shownOf(get()).keyOf.get(5)).toMatch(/^c/);
  act.select([1]);
  act.connectSelected();
  expect(get().finding).toBeNull();
  act.select([20], true);
  act.connectSelected();
  expect(get().finding).toMatchObject({ is: "ways", from: 1, to: 20 });
  const step = (to: number, id: number) => ({ to, neighbours: 2, confidence: "likely" as const, periods: [], links: [{ id, relation: "x", forward: true, confidence: "likely" as const }] });
  const keys = await act.showWay(1, { steps: [step(5, 5), step(20, 105)], weakest: "likely", dated: 0, since: null, unsure: false, apart: false }, true);
  expect([...keys]).toEqual(["1", "5", "20"]);
  // The middle one is no longer collapsed, so there is something to highlight.
  expect(shownOf(get()).keyOf.get(5)).toBe("5");
  expect(get()).toMatchObject({ trail: [5, 105], findingOpen: true });
  act.select([20]);
  expect(get()).toMatchObject({ trail: null, findingOpen: false, finding: { is: "ways" } });
});

test("a chosen time hides the rest everywhere, and going to something hidden shows all again", async () => {
  const entity = (id: number) => ({ id, type: "domain", value: `d${id}`, display: `d${id}`, support: { confidence: "likely", sources: 1, origins: 1 }, notes: 0, tags: 0, shared: false }) as EntityRow;
  const link = (id: number, from: number, to: number) => ({ id, from, to, relation: "x", support: { confidence: "likely", sources: 1, origins: 1 } }) as LinkRow;
  const items = [{ id: 1, link: 1, from: 10 }, { id: 2, link: 2, from: 90 }].map(({ id, link, from }) => ({ id, link, entity: null, property: null, value: null, period: { from, to: null } }));
  // Two pages, one without any dates.
  act.connect(new Client(mockWith({
    "case.timeline": ({ args }: { args: { after: number | null } }) => args.after === null ? { items: [], next: 5 } : { items, next: null }
  } as unknown as Parameters<typeof mockWith>[0])));
  set({ ...NO_CASE, entities: new Map([1, 2, 3, 4].map((id) => [id, entity(id)])), links: new Map([link(1, 1, 2), link(2, 1, 3)].map((l) => [l.id, l])) });
  await act.showTimeline(true);
  expect(get().dates).toHaveLength(2);
  act.select([2, 3]);
  act.setRange({ from: 0, to: 50 });
  expect([[...get().selected], [...inSight(get()).keys()]]).toEqual([[2], [1, 2, 4]]);
  expect(drawnOf(get()).lines.map((l) => l.key)).toEqual(["1>2"]);
  act.selectAll();
  expect([...get().selected]).toEqual([1, 2, 4]);
  act.select([1]);
  act.selectNeighbours();
  expect([...get().selected]).toEqual([1, 2]);
  await act.visit(3);
  expect(get()).toMatchObject({ range: null, toast: { key: "say.all_dates" } });
  expect([...get().selected]).toEqual([3]);
  act.setRange({ from: 0, to: 50 });
  await act.showTimeline(false);
  expect([get().range, inSight(get()).size]).toEqual([null, 4]);
});

test("selecting along links follows their direction, and colours read what they show only once it is wanted", async () => {
  const entity = (id: number) => ({ id, type: id > 2 ? "ip" : "domain", value: `d${id}`, display: `d${id}`, support: { confidence: "likely", sources: 1, origins: 1 }, notes: 0, tags: 0, shared: false }) as EntityRow;
  const link = (id: number, from: number, to: number) => ({ id, from, to, relation: id > 1 ? "y" : "x", support: { confidence: "likely", sources: 1, origins: 1 } }) as LinkRow;
  const wanted: string[] = [];
  let answer: (v: unknown) => void = () => {};
  act.connect(new Client(mockWith({
    "case.labels": ({ args }: { args: { by: string } }) => {
      wanted.push(args.by);
      return args.by === "tag" ? new Promise((r) => { answer = r; }) : [{ id: "s", name: "S", members: [1] }];
    }
  } as unknown as Parameters<typeof mockWith>[0])));
  set({ ...NO_CASE, entities: new Map([1, 2, 3, 4].map((id) => [id, entity(id)])), links: new Map([link(1, 1, 2), link(2, 2, 3), link(3, 3, 4)].map((l) => [l.id, l])) });
  const now = () => [...get().selected].toSorted((a, b) => a - b);
  act.select([2]);
  act.selectParents();
  expect(now()).toEqual([1, 2]);
  act.selectParents();
  expect(get().toast?.key).toBe("say.nothing_more");
  act.select([2]);
  act.selectChildren();
  expect(now()).toEqual([2, 3]);
  act.selectRelation("y");
  expect(now()).toEqual([2, 3, 4]);
  act.selectType("domain");
  expect(now()).toEqual([1, 2]);

  // A slow response must not overwrite a newer one.
  const slow = act.setColour("tag");
  await vi.waitFor(() => expect(wanted).toEqual(["tag"]));
  await act.setColour("source");
  answer([{ id: "t", name: "t", members: [2] }]);
  await slow;
  expect(get().labels?.map((l) => l.name)).toEqual(["S"]);
  await act.setColour("confidence");
  expect([wanted, get().labels]).toEqual([["tag", "source"], null]);
});

test("a page from the browser is not lost when it cannot be saved", async () => {
  const page = { id: 7, page: "https://a.example/", title: "A", at: 1 };
  const steps: string[] = [];
  let waiting = [page];
  let works = false;
  act.connect(new Client(mockWith({
    "inbox.list": () => waiting,
    "entity.add": ({ args }: { args: { value: string } }) => { steps.push(`add ${args.value}`); return { claims: [], entities: [4], links: [] }; },
    "inbox.keep": ({ args }: { args: { page: number; entity: number } }) => {
      if (!works) throw Object.assign(new Error("full"), { code: "storage" });
      steps.push(`keep ${args.page} about ${args.entity}`);
      waiting = [];
      return 1;
    }
  } as unknown as Parameters<typeof mockWith>[0])));
  set({ waiting: [page] });
  expect(await act.keepPage(7, 3)).toBe(false);
  expect(get().waiting).toEqual([page]);
  works = true;
  expect(await act.keepPage(7, { type: "domain", value: "a.example" })).toBe(true);
  expect(steps).toEqual(["add a.example", "keep 7 about 4"]);
  expect(get().waiting).toEqual([]);
});
