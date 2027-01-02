import type { JobStatus, RecipeStatus } from "@osint/client";
import { useState } from "react";
import * as act from "../app/actions";
import { drawnOf, inSight, set, sightOf, useApp } from "../app/state";
import { useT } from "../app/text";
import { numberText } from "./Numbers";
import { Icon, OutcomeTag, TypeIcon } from "../parts/parts";

export function StatusBar() {
  const t = useT();
  const s = useApp();
  const [open, setOpen] = useState(false);
  const { nodes, lines } = drawnOf(s);
  const outside = sightOf(s)?.out.size ?? 0;
  const drawn = lines.reduce((n, l) => n + l.links.length, 0);
  const busy = s.jobs.filter((j) => j.state !== "done");
  const chains = s.chains.filter((r) => r.state !== "done");
  const chain = chains[0];
  const bad = s.jobs.filter((j) => j.outcome === "could_not_check").length;
  const last = s.jobs.at(-1);
  return (
    <>
      {open ? (
        <section id="jobs" aria-label={t("jobs.label")}>
          <div className="row">
            <h2 className="grow">{t("jobs.label")}</h2>
            <button type="button" className="quiet" id="all-lookups" onClick={() => { setOpen(false); act.work({ is: "lookups" }); }}>{t("lookups.open")}</button>
            <button type="button" className="quiet" aria-label={t("close")} onClick={() => setOpen(false)}><Icon name="close" /></button>
          </div>
          {s.chains.toReversed().map((r) => <Chain key={r.run} r={r} />)}
          {s.jobs.length ? s.jobs.toReversed().slice(0, 200).map((j) => <Job key={j.job} j={j} />) : <p className="muted">{t("jobs.none")}</p>}
        </section>
      ) : null}
      <footer id="act">
        <button type="button" className="quiet" aria-expanded={open} onClick={() => setOpen(!open)}>
          {chain ? <span className="job"><span className="spin" />{t("recipe.step", { name: chain.name, step: chain.step, steps: chain.steps })}, {t("many.lookups", { count: chain.lookups })}</span>
            : busy.length ? <span className="job"><span className="spin" />{t("jobs.running", { count: busy.length, name: busy[0]?.source_name ?? "" })}</span>
            : last ? <span className="job">{last.source_name}: {last.outcome ? t(`outcome.${last.outcome}`) : ""}{bad ? <span className="tag bad">{t("jobs.failed", { count: bad })}</span> : null}</span>
              : t("jobs.idle")}
        </button>
        {busy.length || chain ? <button type="button" className="quiet" id="stop" onClick={() => void Promise.all([...chains.map((r) => act.cancelRecipe(r.run)), ...busy.filter((j) => j.recipe === null).map((j) => act.cancel(j.job))])}>{t("jobs.stop")}</button> : null}
        <span className="grow" />
        <span className="num" aria-live="off">
          {t("status.entities", { count: inSight(s).size, nodes: nodes.length })}, {t("status.links", { count: drawn, lines: lines.length })}
          {outside ? `, ${t("status.outside", { count: outside })}` : ""}
          {s.selected.size ? `, ${t("status.selected", { count: s.selected.size })}` : ""}
        </span>
      </footer>
    </>
  );
}

function Chain({ r }: { r: RecipeStatus }) {
  const t = useT();
  const done = r.state === "done";
  return (
    <div className="jobrow">
      <div className="row">
        {done ? <span className={r.problem ? "tag warn" : "tag ok"}>{t(r.problem === "cancelled" ? "recipe.stopped" : r.problem ? `problem.${r.problem}` : "recipe.done")}</span> : <span className="tag"><span className="spin" />{t("jobs.now")}</span>}
        <b>{t("recipe.step", { name: r.name, step: r.step, steps: r.steps })}</b>
        <span className="grow" />
        <span className="muted num">{t("many.lookups", { count: r.lookups })}</span>
        {done ? null : <button type="button" className="quiet" onClick={() => void act.cancelRecipe(r.run)}>{t("cancel")}</button>}
      </div>
      {r.left ? <p className="small muted">{t("recipe.left", { count: r.left })}</p> : null}
      {r.shared ? <p className="small muted">{t("recipe.shared", { count: r.shared })}</p> : null}
    </div>
  );
}

function Job({ j }: { j: JobStatus }) {
  const t = useT();
  const entity = useApp((s) => s.entities.get(j.entity));
  const readOnly = useApp((s) => s.info?.read_only ?? true);
  const { problem, detail } = j;
  return (
    <div className="jobrow">
      <div className="row">
        {j.state === "done" ? <OutcomeTag of={j.outcome} /> : <span className="tag"><span className="spin" />{t(j.state === "waiting" ? "jobs.waiting" : "jobs.now")}</span>}
        <b>{j.source_name}</b>
        {entity ? <button type="button" className="quiet clip" onClick={() => void act.visit(entity.id)}><TypeIcon type={entity.type} /> {entity.display}</button> : null}
        <span className="grow" />
        <span className="muted num">{t("jobs.results", { count: j.results })}</span>
        {j.state !== "done" ? <button type="button" className="quiet" onClick={() => void act.cancel(j.job)}>{t("cancel")}</button>
          : problem === "needs_choice" && !readOnly ? <button type="button" className="quiet" onClick={() => void act.chooseFor(j)}>{t("choose.open")}</button>
          : problem === "needs_number" && !readOnly ? <button type="button" className="quiet" onClick={() => void act.numberFor(j)}>{t("choose.open")}</button>
          : problem && !readOnly ? <button type="button" className="quiet" onClick={() => void act.retry(j)}>{t("jobs.retry")}</button>
          : entity && !problem ? <button type="button" className="quiet" onClick={() => act.work({ is: "changes", entity: entity.id })}>{t("changes.title")}</button> : null}
      </div>
      {j.number ? <p className="small muted">{numberText(t, j.number)}</p> : null}
      {j.instead_of ? <p className="small muted">{t("jobs.instead", { name: j.instead_of })}</p> : null}
      {problem ? (
        <p className="small">
          {t(`problem.${problem}`)}{detail ? <span className="mono"> {detail}</span> : null}{" "}
          {problem === "local_address" && detail ? <button type="button" className="quiet" onClick={() => set({ ask: { is: "local", source: j.source, name: j.source_name, address: detail, again: () => act.retry(j) } })}>{t("ask.review")}</button> : null}
          {problem === "key_not_approved" && detail ? <button type="button" className="quiet" onClick={() => set({ ask: { is: "key", source: j.source, name: j.source_name, address: detail, again: () => act.retry(j) } })}>{t("ask.review")}</button> : null}
          {problem === "needs_key" || problem === "bad_key" ? <button type="button" className="quiet" onClick={() => set({ page: "keys" })}>{t("nav.keys")}</button> : null}
        </p>
      ) : null}
    </div>
  );
}
