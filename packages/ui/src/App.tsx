import type { Client } from "@osint/client";
import { lazy, Suspense, useEffect } from "react";
import * as act from "./app/actions";
import { get, MAIN, type Page, set, useApp } from "./app/state";
import { useT } from "./app/text";
import { CommandBar } from "./CommandBar";
import { Mark, Toasts } from "./parts/parts";
import { Help } from "./Help";
import { Keys } from "./Keys";
import { Recipes } from "./Recipes";
import { Rules } from "./Rules";
import { Settings } from "./Settings";
import { Sources } from "./sources/Sources";
import { Start } from "./Start";
import { Asks } from "./work/Asks";
import { isDue } from "./work/CaseAsks";
import { DropFiles } from "./work/Files";
import { InboxStrip } from "./work/Inbox";
import { screen, Workspace } from "./work/Workspace";

/** Lazy, rarely needed. */
const ReportPage = lazy(() => import("./report/Report").then((m) => ({ default: m.ReportPage })));

/** The report is opened from the case, not from the navigation. */
const PAGES: Exclude<Page, "report">[] = ["case", "sources", "recipes", "rules", "keys", "settings", "help"];

let begun = false;
/** Runs once, also in strict mode. */
function begin(client: Client) {
  act.connect(client);
  if (begun) return;
  begun = true;
  act.guardClosing();
  client.call({ op: "app.info" }).then(
    (info) => {
      set({ engine: "ready", version: info.version });
      void act.attempt(act.loadSources);
      void act.attempt(act.loadRecipes);
      void act.followJobs();
    },
    () => set({ engine: "failed" })
  );
  addEventListener("online", () => set({ offline: false }));
  addEventListener("offline", () => set({ offline: true }));
}

const typing = (e: KeyboardEvent) => e.target instanceof HTMLElement && e.target.matches("input, textarea, select, [contenteditable]");

function shortcuts(e: KeyboardEvent) {
  const s = get();
  const ctrl = e.ctrlKey || e.metaKey;
  const key = e.key.toLowerCase();
  if (ctrl && (e.code === "KeyK" || (e.code === "KeyF" && !e.shiftKey))) {
    e.preventDefault();
    if (s.engine === "ready" && !s.ask) set({ commands: !s.commands });
    return;
  }
  if (typing(e) || s.commands || s.ask || s.page !== "case" || !s.info || s.menu) return;
  const write = !s.info.read_only;
  // `code` instead of `key`, so shortcuts work with a Ukrainian layout.
  if (ctrl && e.code === "KeyZ") {
    e.preventDefault();
    if (write) void act.travel(!e.shiftKey);
  } else if (ctrl && e.code === "KeyY") {
    e.preventDefault();
    if (write) void act.travel(false);
  } else if (ctrl && e.code === "KeyA") {
    e.preventDefault();
    act.selectAll();
  } else if (key === "delete" && write) {
    // In a custom graph, Delete only removes the entity from that graph.
    void (s.graph === MAIN ? act.deleteSelected() : act.takeFromGraph([...s.selected]));
  } else if (key === "escape") {
    act.select([]);
  } else if (key === "0" && !ctrl) {
    screen.graph?.fit();
  }
}

export function App({ client }: { client: Client }) {
  const t = useT();
  const { engine, page, info, lang, theme, loading } = useApp();
  useEffect(() => begin(client), [client]);
  useEffect(() => { document.documentElement.lang = lang; }, [lang]);
  // Before paint: the graph reads its colours from CSS variables.
  document.documentElement.dataset.theme = theme;
  useEffect(() => {
    addEventListener("keydown", shortcuts);
    return () => removeEventListener("keydown", shortcuts);
  }, []);

  if (engine !== "ready") return <main id="start"><h1 role="status" data-state={engine}>{t(`app.${engine}`)}</h1></main>;
  return (
    <>
      <header id="top" data-state="ready">
        <span className="name"><Mark /><b>{t("app.name")}</b></span>
        <nav aria-label={t("nav.label")}>
          {PAGES.map((p) => (
            <button type="button" key={p} className="nav" aria-current={page === p || (p === "case" && page === "report") ? "page" : undefined} onClick={() => act.go(p)}>{t(`nav.${p}`)}</button>
          ))}
        </nav>
        {info && (page === "case" || page === "report") ? (
          <div id="case">
            <button type="button" className="nav clip" onClick={() => set({ ask: { is: "case" } })}>{t("case.named", { name: info.name })}</button>
            {isDue(info) ? <button type="button" className="tag warn" onClick={() => set({ ask: { is: "case" } })}>{t("case.due")}</button> : null}
            <button type="button" className="nav" onClick={() => act.leave(act.closeCase)}>{t("case.close")}</button>
          </div>
        ) : null}
        <button type="button" id="find" aria-label={t("command.open")} onClick={() => set({ commands: true })}><span>{t("command.open")}</span><kbd>Ctrl K</kbd></button>
      </header>
      <InboxStrip />
      <div id="page">
        {page === "report" && info ? <Suspense><ReportPage /></Suspense> : page === "case" || page === "report" ? (info || loading ? <Workspace /> : <Start />) : page === "settings" ? <Settings /> : page === "help" ? <Help /> : page === "keys" ? <Keys /> : page === "recipes" ? <Recipes /> : page === "rules" ? <Rules /> : <Sources />}
      </div>
      <Asks />
      <CommandBar />
      <DropFiles />
      <Toasts />
    </>
  );
}
