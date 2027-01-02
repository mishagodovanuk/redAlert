// Comparison of two lookups.
import type { Difference, Named, RunChanges, RunRow, Said } from "@osint/client";
import { type ReactNode, useState } from "react";
import * as act from "../app/actions";
import { set, useApp } from "../app/state";
import { type T, useT } from "../app/text";
import { OutcomeTag, TypeIcon } from "../parts/parts";
import { Entity, useAnswer } from "./answer";
import { numberText } from "./Numbers";
import { said } from "./said";

/** Lookups with different numbers are about different entries. */
const asked = (r: RunRow) => `${r.source} ${r.asked_with && (r.asked_with.by_user || r.asked_with.by.length) ? r.asked_with.number : r.input}`;

const answered = (r: RunRow) => r.outcome !== null && r.outcome !== "could_not_check";

export function Changes({ entity: id }: { entity: number }) {
  const t = useT();
  const entity = useApp((s) => s.entities.get(id));
  const runs = useAnswer(() => act.call({ op: "run.history", args: { entity: id } }), String(id));
  if (!entity || runs === "failed") return <div id="info"><p className="muted">{t("ways.gone")}</p></div>;
  const sources = Map.groupBy(runs ?? [], asked);
  return (
    <div id="info" className="ways" aria-busy={!runs}>
      <h2>{t("changes.title")}</h2>
      <Entity of={entity} />
      <p className="small muted">{t("changes.text")}</p>
      {runs && !runs.length ? <p className="muted">{t("changes.none_yet")}</p> : null}
      {[...sources].map(([key, list]) => <OneSource key={key} entity={id} runs={list} />)}
    </div>
  );
}

/** Newest first. */
function OneSource({ entity, runs }: { entity: number; runs: RunRow[] }) {
  const t = useT();
  const readOnly = useApp((s) => s.info?.read_only ?? true);
  const known = useApp((s) => s.sources.some((x) => x.id === runs[0]?.source && x.enabled));
  const [chosen, setChosen] = useState<number | null>(null);
  const [last] = runs;
  if (!last) return null;
  // Skip failed lookups.
  const after = runs.find(answered);
  const earlier = after ? runs.filter((r) => r.id < after.id && answered(r)) : [];
  const before = earlier.find((r) => r.id === chosen) ?? earlier[0];
  return (
    <section className="way" data-source={last.source}>
      <header className="row">
        <h3>{last.source_name}</h3><OutcomeTag of={last.outcome} />
        {readOnly || !known ? null : <button type="button" className="quiet" onClick={() => void act.lookUp([last.source], [entity], true, last.asked_with?.number)}>{t("changes.again")}</button>}
      </header>
      {last.asked_with ? <p className="small muted">{numberText(t, last.asked_with.number)}</p> : null}
      {last === after ? null : <p className="note warn">{t("changes.last_failed", { time: t.moment(last.started) })}{last.problem ? ` ${t(`problem.${last.problem}`)}` : ""}</p>}
      {!after ? null : !before ? <p className="when">{t("changes.once", { time: t.moment(after.started) })}</p> : (
        <>
          <p className="when">
            {earlier.length > 1 ? (
              <label>{t("changes.between")}{" "}
                <select name="compare-with" value={before.id} onChange={(e) => setChosen(Number(e.target.value))}>
                  {earlier.map((r) => <option key={r.id} value={r.id}>{t.moment(r.started)}</option>)}
                </select>
              </label>
            ) : <>{t("changes.between")} {t.moment(before.started)}</>}
            {" "}{t("changes.and")} {t.moment(after.started)}
          </p>
          <Compared before={before.id} after={after.id} />
        </>
      )}
    </section>
  );
}

function Compared({ before, after }: { before: number; after: number }) {
  const t = useT();
  const c = useAnswer<RunChanges>(() => act.call({ op: "run.compare", args: { before, after } }), `${before} ${after}`);
  if (c === "failed") return <p className="muted">{t("ways.gone")}</p>;
  if (!c || c.before.id !== before || c.after.id !== after) return <p className="muted" aria-busy="true">…</p>;
  const nothing = !c.new_count && !c.gone_count && !c.changed_count;
  return (
    <div aria-live="polite">
      {c.same_reply ? <p className="note">{t("changes.same_reply")}</p> : null}
      {c.edited ? <p className="note warn">{t("changes.edited")}</p> : null}
      {nothing ? <p><b>{t(c.new_is_sure && c.gone_is_sure ? "changes.nothing" : "changes.nothing_seen")}</b></p> : null}
      <Names of={c.new} count={c.new_count} kind="new" sure={c.new_is_sure} />
      <Names of={c.gone} count={c.gone_count} kind="gone" sure={c.gone_is_sure} />
      {c.changed_count ? (
        <section className="fact" data-change="changed">
          <h3>{t("changes.changed", { count: c.changed_count })}</h3>
          {c.new_is_sure && c.gone_is_sure ? null : <p className="small muted">{t("changes.changed_unsure")}</p>}
          <Some of={c.changed} count={c.changed_count}>{(d, i) => <Differs key={i} of={d} in={c} />}</Some>
        </section>
      ) : null}
      {c.same ? <p className="small muted">{t("changes.same", { count: c.same })}</p> : null}
    </div>
  );
}

const SHOWN = 10;

/** Collapsed list. The engine returns at most 500 items. */
function Some<X>({ of, count, children }: { of: X[]; count: number; children: (x: X, i: number) => ReactNode }) {
  const t = useT();
  const [all, setAll] = useState(false);
  return (
    <>
      {(all ? of : of.slice(0, SHOWN)).map(children)}
      {!all && of.length > SHOWN ? <button type="button" className="btn" onClick={() => setAll(true)}>{t("more", { count: of.length - SHOWN })}</button> : null}
      {all && count > of.length ? <p className="small muted">{t("many.rest", { count: count - of.length })}</p> : null}
    </>
  );
}

function Names({ of, count, kind, sure }: { of: Named[]; count: number; kind: "new" | "gone"; sure: boolean }) {
  const t = useT();
  const entities = useApp((s) => s.entities);
  if (!count) return null;
  return (
    <section className="fact" data-change={kind}>
      <h3>{t(sure ? `changes.${kind}` : `changes.${kind}_unsure`, { count })}
        <button type="button" className="quiet" onClick={() => void act.visitAll(of.map((n) => n.entity))}>{t("ways.show")}</button>
      </h3>
      {sure ? null : <p className="small muted">{t(`changes.${kind}_why`)}</p>}
      <Some of={of} count={count}>{(n) => {
        const e = entities.get(n.entity);
        return e ? (
          <button type="button" className="lrow" key={n.entity} onClick={() => void act.visit(e.id)}>
            <span className={`sign ${kind}`} aria-hidden="true">{kind === "new" ? "+" : "−"}</span><TypeIcon type={e.type} /><span className="clip">{e.display}</span>
            {n.relation ? <span className="small muted">{t.named("relation", n.relation)}</span> : null}
          </button>
        ) : null;
      }}</Some>
    </section>
  );
}

function values(t: T, property: string | null, of: Said[]): string {
  return of.map((s) => [
    property && s.value !== null ? said(t, property, s.value) : null,
    act.periodText(t, s.period)
  ].filter(Boolean).join(", ") || t("changes.stated")).join("; ");
}

function Differs({ of: d, in: c }: { of: Difference; in: RunChanges }) {
  const t = useT();
  const entities = useApp((s) => s.entities);
  const link = "link" in d.about ? d.about.link : null;
  const e = "entity" in d.about ? entities.get(d.about.entity) : undefined;
  return (
    <div className="ev">
      {e ? <button type="button" className="lrow" onClick={() => void act.visit(e.id)}><TypeIcon type={e.type} /><span className="clip">{e.display}</span></button> : link ? (
        <button type="button" className="lrow" onClick={() => set({ line: [link.id] })}>
          <span className="wrap">{entities.get(link.from)?.display} <b>{t.named("relation", link.relation)}</b> {entities.get(link.to)?.display}</span>
        </button>
      ) : null}
      <p>
        {d.property ? <>{t.named("property", d.property)}: </> : null}
        {d.before.length ? <span className="was">{values(t, d.property, d.before)}</span> : <span className="tag">{t(c.new_is_sure ? "changes.is_new" : "changes.not_before")}</span>}{" "}
        {d.before.length && d.after.length ? <><span role="img" aria-label={t("changes.became")}>→</span>{" "}</> : null}
        {d.after.length ? <b>{values(t, d.property, d.after)}</b> : <span className="tag">{t(c.gone_is_sure ? "changes.not_named" : "changes.not_seen")}</span>}
      </p>
    </div>
  );
}
