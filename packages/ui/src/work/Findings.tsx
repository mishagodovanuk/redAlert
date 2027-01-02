import type { Answer, Confidence, EntityRow, PathScope, Step, Way } from "@osint/client";
import { Fragment, useEffect, useMemo, useState } from "react";
import * as act from "../app/actions";
import { type Finding, get, inGraph, linksIn, set, useApp } from "../app/state";
import { type T, useT } from "../app/text";
import { LineSample, Sure, TypeIcon } from "../parts/parts";
import { Entity, useAnswer } from "./answer";
import { Changes } from "./Changes";
import { MANY_NAMES } from "./facts";
import { Insights } from "./Insights";
import { Lookups } from "./Lookups";
import { Same } from "./Same";
import { fits, moments } from "./time";
import { goTo } from "./Workspace";

const SURE: Confidence[] = ["possible", "likely", "confirmed"];

export function Findings({ of }: { of: Finding }) {
  return of.is === "ways" ? <Ways {...of} key={`${of.from} ${of.to}`} /> : of.is === "events" ? <Events /> : of.is === "insights" ? <Insights /> : of.is === "same" ? <Same /> : of.is === "changes" ? <Changes entity={of.entity} key={of.entity} /> : of.is === "lookups" ? <Lookups /> : <Whole />;
}

function Ways({ from, to, scope }: Extract<Finding, { is: "ways" }>) {
  const t = useT();
  const entities = useApp((s) => s.entities);
  const trail = useApp((s) => s.trail);
  const readOnly = useApp((s) => s.info?.read_only ?? true);
  const setScope = (wanted: PathScope) => act.work({ is: "ways", from, to, scope: wanted });
  const answer = useAnswer(() => act.call({ op: "path.find", args: { from, to, ...scope } }), JSON.stringify(scope));
  const [a, b] = [entities.get(from), entities.get(to)];
  // Highlight the first path, unless that would mean switching graphs.
  const first = answer && answer !== "failed" ? answer.ways[0] : undefined;
  useEffect(() => { if (first && !get().trail) void act.showWay(from, first, false); }, [first, from]);
  if (!a || !b || answer === "failed") return <div id="info"><p className="muted">{t("ways.gone")}</p></div>;
  return (
    <div id="info" className="ways" aria-busy={!answer}>
      <h2>{t("ways.title")}</h2>
      <Entity of={a} label={t("links.from")} />
      <Entity of={b} label={t("links.to")} />
      <div className="scope">
        <label>{t("ways.least")}{" "}
          <select name="least" value={scope.least} onChange={(e) => setScope({ ...scope, least: e.target.value as Confidence })}>
            {SURE.map((c) => <option key={c} value={c}>{t(`ways.least_${c}`)}</option>)}
          </select>
        </label>
        <label className="check"><input type="checkbox" name="through-shared" checked={scope.through_shared} onChange={(e) => setScope({ ...scope, through_shared: e.target.checked })} /> {t("ways.shared")}</label>
      </div>
      <div aria-live="polite">
        {answer && !answer.ways.length ? (
          <div className="note" id="no-way">
            <p><b>{t("ways.none", { most: answer.most_steps })}</b></p>
            {answer.wider ? (
              <>
                {answer.wider.through_shared && !scope.through_shared ? <p>{t("ways.wider_shared")}</p> : null}
                {answer.wider.least === scope.least ? null : <p>{t(`ways.wider_${answer.wider.least === "likely" ? "likely" : "possible"}`)}</p>}
                <button type="button" className="btn" onClick={() => setScope(answer.wider ?? scope)}>{t("ways.widen")}</button>
              </>
            ) : (
              <>
                <p>{t("ways.look_further")}</p>
                {readOnly ? null : (
                  <button type="button" className="btn" aria-haspopup="menu" onClick={(e) => {
                    const r = e.currentTarget.getBoundingClientRect();
                    set({ menu: { x: r.left, y: r.bottom + 4, ids: [from, to] } });
                  }}>{t("details.look_up")}</button>
                )}
              </>
            )}
          </div>
        ) : null}
        {answer ? answer.ways.map((w) => <OneWay key={act.trailOf(w).join()} from={a} way={w} entities={entities} shown={trail?.join() === act.trailOf(w).join()} />) : null}
        {answer?.more ? <p className="muted">{t("ways.more")}</p> : null}
      </div>
    </div>
  );
}

function since(t: T, w: Way): string {
  const missing = w.steps.length - w.dated;
  if (!w.dated) return t("ways.undated");
  if (w.since === null) return t("ways.since_unknown");
  const since = t(w.unsure ? "ways.since_unsure" : "ways.since", { day: t.date(w.since.at, w.since.within) });
  return missing ? `${since} ${t("ways.missing", { count: missing })}` : since;
}

function OneWay({ from, way, entities, shown }: { from: EntityRow; way: Way; entities: ReadonlyMap<number, EntityRow>; shown: boolean }) {
  const t = useT();
  return (
    <section className={shown ? "way on" : "way"}>
      <header className="row">
        <h3>{t("graph.links", { count: way.steps.length })}</h3>
        <span title={t("ways.weakest")}><Sure of={way.weakest} /></span>
        <button type="button" className="quiet" aria-pressed={shown} onClick={() => void act.showWay(from.id, way, true).then(goTo)}>{t("ways.show")}</button>
      </header>
      <p className={way.apart ? "note warn" : "when"}>{way.apart ? t("ways.apart") : since(t, way)}</p>
      <ol>
        <li><Entity of={from} /></li>
        {way.steps.map((s, i) => {
          const e = entities.get(s.to);
          return e ? <Fragment key={s.to}><Between step={s} /><li><Entity of={e} />{i < way.steps.length - 1 ? <Busy of={e} step={s} /> : null}</li></Fragment> : null;
        })}
      </ol>
    </section>
  );
}

/** Links of a step. The arrow shows their direction. */
function Between({ step }: { step: Step }) {
  const t = useT();
  const when = step.periods.map((p) => act.periodText(t, p)).filter(Boolean).join("; ");
  return (
    <li className="between">
      {step.links.map((l) => (
        <button type="button" key={l.id} className="lrow" title={t(`confidence.${l.confidence}`)} onClick={() => set({ line: step.links.map((x) => x.id).toSorted((a, b) => Number(b === l.id) - Number(a === l.id)) })}>
          <LineSample of={l.confidence} /><span className="clip">{t.named("relation", l.relation)}</span>
          <span role="img" aria-label={t(l.forward ? "ways.down" : "ways.up")}>{l.forward ? "↓" : "↑"}</span>
        </button>
      ))}
      <span className="small muted">{when || t("ways.no_date")}</span>
    </li>
  );
}

/** Warns about highly connected nodes on the path. */
function Busy({ of, step }: { of: EntityRow; step: Step }) {
  const t = useT();
  if (of.shared) return <p className="small busy"><span className="tag warn">{t("shared.tag")}</span></p>;
  return step.neighbours >= MANY_NAMES ? <p className="small busy">{t("ways.busy", { count: step.neighbours })}</p> : null;
}

const EVENTS = 100;

/** Timeline as a list. */
function Events() {
  const t = useT();
  const inside = useApp(inGraph);
  const { entities, links, dates, range, began, confirmedOnly } = useApp();
  const [most, setMost] = useState(EVENTS);
  const all = useMemo(() => {
    const shown = new Set(linksIn(inside, { links, confirmedOnly }).map((l) => l.id));
    return moments(inside, shown, dates ?? []).filter((m) => !range || fits(m.of.period, range, began));
  }, [inside, links, confirmedOnly, dates, range, began]);
  return (
    <div id="info" className="ways" aria-busy={!dates}>
      <h2>{t("events.title")}</h2>
      <p className="small muted">{t(range ? "events.some" : "events.all", { count: all.length })}</p>
      <ol className="events">
        {all.slice(0, most).map(({ of: d }) => {
          const e = d.entity === null ? undefined : entities.get(d.entity);
          const l = d.link === null ? undefined : links.get(d.link);
          return (
            <li key={d.id}>
              <span className="small muted">{act.periodText(t, d.period)}</span>
              {e ? <Entity of={e} /> : l ? (
                <button type="button" className="lrow" onClick={() => set({ line: [l.id] })}>
                  <span className="wrap">{entities.get(l.from)?.display} <b>{t.named("relation", l.relation)}</b> {entities.get(l.to)?.display}</span>
                </button>
              ) : null}
              {e && d.property ? <p className="small wrap">{t.named("property", d.property)}{d.value ? `: ${d.value}` : ""}</p> : null}
            </li>
          );
        })}
      </ol>
      {all.length > most ? <button type="button" className="btn" onClick={() => setMost(most + EVENTS)}>{t("events.more")}</button> : null}
    </div>
  );
}

const SHOWN = 8;

/** Components and key entities. */
function Whole() {
  const t = useT();
  const entities = useApp((s) => s.entities);
  const [through, setThrough] = useState(false);
  const [all, setAll] = useState(false);
  const answer = useAnswer<Answer<"case.structure">>(() => act.call({ op: "case.structure", args: { through_shared: through } }), String(through));
  if (answer === "failed") return <div id="info"><p className="muted">{t("ways.gone")}</p></div>;
  const list = <X,>(of: X[]) => (all ? of : of.slice(0, SHOWN));
  return (
    <div id="info" className="ways" aria-busy={!answer}>
      <h2>{t("whole.title")}</h2>
      <label className="check scope"><input type="checkbox" name="through-shared" checked={through} onChange={(e) => setThrough(e.target.checked)} /> {t("ways.shared")}</label>
      {answer ? (
        <>
          <section className="fact" id="keys">
            <h3>{t("whole.keys")}</h3>
            <p className="small muted">{t(answer.keys.length ? "whole.keys_text" : "whole.no_keys")}</p>
            {list(answer.keys).map((k) => {
              const e = entities.get(k.entity);
              return e ? (
                <div className="ev" key={k.entity}>
                  <Entity of={e} />
                  <p className="small muted">{t("whole.parts", { count: k.parts.length, sizes: sizes(t, k.parts) })}</p>
                </div>
              ) : null;
            })}
          </section>
          <section className="fact" id="groups">
            <h3>{t("whole.groups")}</h3>
            <p className="small muted">{t("whole.groups_text", { count: answer.group_count })}</p>
            {list(answer.groups).map((g) => {
              const e = entities.get(g.members[0] ?? -1);
              return e ? (
                <button type="button" className="lrow" key={e.id} onClick={() => void act.visitAll(g.members)}>
                  <span className="num">{t.number(g.members.length)}</span><TypeIcon type={e.type} /><span className="clip">{t("whole.around", { name: e.display })}</span>
                </button>
              ) : null;
            })}
          </section>
          {all || Math.max(answer.keys.length, answer.groups.length) <= SHOWN ? null : <button type="button" className="btn" onClick={() => setAll(true)}>{t("whole.all")}</button>}
          {answer.alone ? <p className="small muted">{t("whole.alone", { count: answer.alone })}</p> : null}
          {answer.left_out ? <p className="small muted">{t("whole.left_out", { count: answer.left_out })}</p> : null}
          <p className="small muted">{t("whole.caution")}</p>
        </>
      ) : null}
    </div>
  );
}

const sizes = (t: T, parts: number[]) => parts.slice(0, 5).map((n) => t.number(n)).join(", ") + (parts.length > 5 ? "…" : "");
