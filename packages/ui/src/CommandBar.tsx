import type { EntityRow } from "@osint/client";
import { type KeyboardEvent, useEffect, useRef, useState } from "react";
import * as act from "./app/actions";
import { get, MAIN, set, useApp } from "./app/state";
import { type T, useT } from "./app/text";
import type { Key } from "./i18n";
import { LAYOUTS } from "./work/layouts";
import { screen } from "./work/Workspace";

type Command = { id: string; kind: Key; name: string; run: () => unknown };

function actions(t: T): Command[] {
  const s = get();
  const open = s.info !== null;
  const write = open && !s.info?.read_only;
  const list: [boolean, Key, () => unknown][] = [
    [write, "add.open", () => set({ page: "case", ask: { is: "add" } })],
    [write && s.info?.undo != null, "tool.undo", () => act.travel(true)],
    [write && s.info?.redo != null, "tool.redo", () => act.travel(false)],
    [open, "command.select_all", act.selectAll],
    [open, "command.neighbours", act.selectNeighbours],
    [open, "command.parents", act.selectParents],
    [open, "command.children", act.selectChildren],
    [open, "command.leaves", act.selectLeaves],
    [open && s.selected.size === 2, "command.ways", act.connectSelected],
    [open && s.entities.size > 0, "command.whole", () => act.work({ is: "whole" })],
    [open && s.entities.size > 0, "command.insights", () => act.work({ is: "insights" })],
    [open && s.entities.size > 0, "command.same", () => act.work({ is: "same" })],
    [open && s.entities.size > 0, "command.lookups", () => act.work({ is: "lookups" })],
    [open && !s.timeline, "command.timeline", () => act.showTimeline(true)],
    [open && s.timeline, "command.no_timeline", () => act.showTimeline(false)],
    [open, "command.fit", () => { set({ page: "case", view: "graph" }); screen.graph?.fit(); }],
    [write && !s.frozen, "command.organic", LAYOUTS.organic],
    [write && !s.frozen, "command.hierarchical", LAYOUTS.hierarchical],
    [write && !s.frozen, "command.circular", LAYOUTS.circular],
    [write && !s.frozen, "command.grid", LAYOUTS.grid],
    [open, "command.graph", () => set({ page: "case", view: "graph" })],
    [open, "command.table", () => set({ page: "case", view: "table" })],
    [open, "command.map", () => set({ page: "case", view: "map" })],
    [open, "command.owners", () => set({ page: "case", view: "owners" })],
    [write, "command.new_graph", () => set({ page: "case", ask: { is: "put", ids: [...s.selected] } })],
    [open, "command.confirmed", () => act.showConfirmed(!s.confirmedOnly)],
    [open, "command.case", () => set({ ask: { is: "case" } })],
    [write, "command.import_table", () => set({ page: "case", ask: { is: "import_table" } })],
    [write, "command.import_graph", () => set({ page: "case", ask: { is: "files", files: [], more: 0 } })],
    [write, "command.read_files", () => set({ page: "case", ask: { is: "files", files: [], more: 0 } })],
    [open, "command.report", () => act.go("report")],
    [open, "command.export", () => set({ ask: { is: "export" } })],
    [true, "command.import_case", () => set({ ask: { is: "import_case" } })],
    [open, "case.close", act.closeCase],
    [true, "nav.sources", () => act.go("sources")],
    [true, "command.new_source", () => act.go("sources", "")],
    [true, "nav.recipes", () => act.go("recipes")],
    [true, "command.new_recipe", () => act.go("recipes", "")],
    [true, "nav.rules", () => act.go("rules")],
    [true, "command.new_rule", () => act.go("rules", "")],
    [true, "nav.keys", () => act.go("keys")],
    [true, "nav.settings", () => act.go("settings")],
    [true, "nav.help", () => act.go("help")],
    [true, "command.theme", () => act.setTheme(getComputedStyle(document.documentElement).colorScheme === "dark" ? "light" : "dark")]
  ];
  return list.filter(([on]) => on).map(([, key, run]) => ({ id: key, kind: "command.action", name: t(key), run }));
}

/** Exact match, then prefix, then shortest. */
export function best(rows: EntityRow[], wanted: string): EntityRow[] {
  const far = ({ display }: EntityRow) => {
    const d = display.toLowerCase();
    return (d === wanted ? 0 : d.startsWith(wanted) ? 1000 : 2000) + Math.min(999, d.length);
  };
  return rows.toSorted((a, b) => far(a) - far(b)).slice(0, 8);
}

export function CommandBar() {
  const open = useApp((s) => s.commands);
  return open ? <Bar /> : null;
}

function Bar() {
  const t = useT();
  const ref = useRef<HTMLDialogElement>(null);
  const [text, setText] = useState("");
  const [found, setFound] = useState<EntityRow[]>([]);
  const [at, setAt] = useState(0);
  const { sources, cases, info, selected, graphs } = useApp();
  const hasCase = info !== null;
  useEffect(() => { ref.current?.showModal(); }, []);
  const wanted = text.trim().toLowerCase();
  useEffect(() => {
    if (!wanted || !hasCase) return setFound([]);
    let current = true;
    const timer = setTimeout(() => {
      act.call({ op: "entity.search", args: { text: wanted, limit: 50 } }).then((r) => current && setFound(best(r, wanted)), () => current && setFound([]));
    }, 80);
    return () => { current = false; clearTimeout(timer); };
  }, [wanted, hasCase]);

  const has = (name: string) => name.toLowerCase().includes(wanted);
  const runnable = selected.size && !info?.read_only ? act.sourcesFor(selected).filter((s) => s.kind !== "link") : [];
  const list: Command[] = [
    ...found.map((e): Command => ({ id: `e${e.id}`, kind: "command.entity", name: e.display, run: () => {
      set({ page: "case" });
      // The graph may not be mounted yet.
      void act.visit(e.id).then(() => setTimeout(() => { const p = get().places.get(e.id); if (p) screen.graph?.centre(p); }, 60));
    } })),
    ...runnable.filter((s) => has(s.name)).map((s): Command => ({ id: `r${s.id}`, kind: "command.run", name: t("command.run_on", { name: s.name, count: selected.size }), run: () => act.lookUp([s.id], [...selected]) })),
    ...(selected.size && !info?.read_only ? act.recipesFor(selected) : []).filter((r) => has(r.recipe.name)).map((r): Command => ({ id: `p${r.id}`, kind: "command.recipe", name: t("command.run_on", { name: r.recipe.name, count: selected.size }), run: () => act.askRecipe(r.id, [...selected]) })),
    ...actions(t).filter((c) => has(c.name)),
    ...(graphs.length > 1 ? graphs : []).map((g): Command => ({ id: `g${g.id}`, kind: "command.go_graph", name: g.id === MAIN ? t("graphs.main") : g.name, run: () => act.showGraph(g.id) })).filter((c) => has(c.name)),
    ...(wanted ? sources.filter((s) => has(s.name)).slice(0, 8).map((s): Command => ({ id: `s${s.id}`, kind: "command.source", name: s.name, run: () => act.go("sources", s.id) })) : []),
    ...(cases ?? []).filter((c) => c.name !== info?.name && has(c.name)).slice(0, 5).map((c): Command => ({ id: `c${c.name}`, kind: "command.open_case", name: c.name, run: () => act.openCase(c.name) }))
  ];
  const chosen = Math.min(at, list.length - 1);
  const close = () => set({ commands: false });
  const go = (c: Command | undefined) => {
    if (!c) return;
    close();
    // Changing the theme doesn't leave the editor.
    if (c.id === "command.theme") void c.run();
    else act.leave(c.run);
  };
  const keys = (e: KeyboardEvent) => {
    const step = e.key === "ArrowDown" ? 1 : e.key === "ArrowUp" ? -1 : 0;
    if (step && list.length) {
      e.preventDefault();
      const next = (chosen + step + list.length) % list.length;
      setAt(next);
      document.getElementById(`command-${next}`)?.scrollIntoView({ block: "nearest" });
    } else if (e.key === "Enter") {
      e.preventDefault();
      go(list[chosen]);
    } else if (e.key === "Escape") {
      // Escape would only clear a search input.
      e.preventDefault();
      close();
    }
  };
  return (
    <dialog ref={ref} className="commands" aria-label={t("command.label")} onCancel={(e) => { e.preventDefault(); close(); }} onClick={(e) => { if (e.target === ref.current) close(); }}>
      <input type="search" name="command" autoComplete="off" role="combobox" aria-expanded="true" aria-controls="commands" aria-activedescendant={list.length ? `command-${chosen}` : undefined}
        aria-label={t("command.label")} placeholder={t("command.placeholder")} value={text} onChange={(e) => { setText(e.target.value); setAt(0); }} onKeyDown={keys} />
      <div className="cmd" id="commands" role="listbox" aria-label={t("command.label")}>
        {list.map((c, i) => (
          <div role="option" id={`command-${i}`} key={c.id} aria-selected={i === chosen} className={i === chosen ? "on" : undefined} onPointerMove={() => i !== chosen && setAt(i)} onClick={() => go(c)}>
            <span>{t(c.kind)}</span><span className="clip">{c.name}</span>
          </div>
        ))}
        {list.length ? null : <p className="muted pad">{t("command.none")}</p>}
      </div>
    </dialog>
  );
}
