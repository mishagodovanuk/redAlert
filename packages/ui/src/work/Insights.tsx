import type { Insight, Rule, RuleRow, Thing } from "@osint/client";
import { useState } from "react";
import * as act from "../app/actions";
import { set, useApp } from "../app/state";
import { useT } from "../app/text";
import { Sure } from "../parts/parts";
import { textIn } from "../sources/record";
import { Entity, Line, useAnswer } from "./answer";
import { conditions, sentence, whenText } from "./rule";
import { goTo } from "./Workspace";

/** Results of the insight rules. */
export function Insights() {
  const t = useT();
  const answer = useAnswer(async () => {
    const [rules, found] = await Promise.all([act.call({ op: "rule.list" }), act.call({ op: "insight.list" })]);
    set({ rules });
    return { rules, ...found };
  }, "");
  if (answer === "failed") return <div id="info"><p className="muted">{t("insights.failed")}</p></div>;
  const open = answer?.items.filter((i) => !i.dismissed) ?? [];
  const gone = answer?.items.filter((i) => i.dismissed) ?? [];
  const some = (of: Insight[]) => answer?.rules.flatMap((rule) => {
    const items = of.filter((i) => i.rule === rule.id);
    return items.length ? [<OfRule key={rule.id} rule={rule} items={items} />] : [];
  });
  return (
    <div id="info" className="ways insights" aria-busy={!answer}>
      <header className="row">
        <h2 className="grow">{t("insights.title")}</h2>
        <button type="button" className="quiet" onClick={() => act.go("rules")}>{t("insights.edit_rules")}</button>
      </header>
      <p className="note">{t("insights.caution")}</p>
      {answer ? (
        <>
          {open.length ? some(open) : <p className="muted" id="no-insights">{t(answer.rules.length ? "insights.none" : "insights.no_rules")}</p>}
          {answer.more ? <p className="small muted">{t("insights.more", { count: answer.more })}</p> : null}
          {gone.length ? <details id="dismissed"><summary>{t("insights.dismissed", { count: gone.length })}</summary>{some(gone)}</details> : null}
        </>
      ) : null}
    </div>
  );
}

function OfRule({ rule: { id, rule }, items }: { rule: RuleRow; items: Insight[] }) {
  const t = useT();
  return (
    <section className="fact">
      <h3>{textIn(rule.name, t.lang)}</h3>
      <details className="small why">
        <summary>{t("insights.why")}</summary>
        <p>{textIn(rule.description, t.lang)}</p>
        <ul className="conditions">{conditions(t, rule).map((c) => <li key={c}>{c}</li>)}</ul>
        <button type="button" className="quiet" aria-label={`${t("insights.edit_rule")}: ${textIn(rule.name, t.lang)}`} onClick={() => act.go("rules", id)}>{t("insights.edit_rule")}</button>
      </details>
      {items.map((i) => <One key={i.about} of={i} rule={rule} />)}
    </section>
  );
}

const SHOWN = 5;

function One({ of, rule }: { of: Insight; rule: Rule }) {
  const t = useT();
  const entities = useApp((s) => s.entities);
  const trail = useApp((s) => s.trail);
  const readOnly = useApp((s) => s.info?.read_only ?? true);
  const [all, setAll] = useState(false);
  const [asks, setAsks] = useState<"tag" | "dismiss" | null>(null);
  const e = entities.get(of.about);
  if (!e) return null;
  const { things, dismissed } = of;
  const links = things.flatMap((x) => x.links);
  const lit = trail !== null && links.length > 0 && trail.join() === links.join();
  const ids = [...new Set([of.about, ...things.map((x) => x.entity)])];
  const show = async () => goTo(await act.light(ids, links, true));
  // Keep the panel open to show the result.
  const done = (what: Promise<boolean>) => what.then((ok) => { if (ok) setAsks(null); });
  return (
    <section className={lit ? "way on" : "way"}>
      <Entity of={e} />
      {rule.common === null ? <Dated of={things[0]} rule={rule} /> : (
        <>
          <p className="small">{t("insights.linked", { count: of.count })}{" "}
            {of.neighbours > things.length ? <span className="muted">{t("insights.neighbours", { count: of.neighbours })}</span> : null}
            {of.weakest ? <span title={t("ways.weakest")}> <Sure of={of.weakest} /></span> : null}
          </p>
          <ul className="things">
            {things.slice(0, all ? undefined : SHOWN).map((x) => {
              const thing = entities.get(x.entity);
              return thing ? <li key={x.entity}><Entity of={thing} /><Dated of={x} rule={rule} /></li> : null;
            })}
          </ul>
          {!all && things.length > SHOWN ? <button type="button" className="quiet" onClick={() => setAll(true)}>{t("insights.all", { count: things.length })}</button> : null}
        </>
      )}
      {dismissed ? (
        <p className="small wrap">{t("insights.because", { day: t.day(dismissed.at), reason: dismissed.reason })}{dismissed.count < of.count ? <><br /><b>{t("insights.grew", { was: dismissed.count, now: of.count })}</b></> : null}</p>
      ) : null}
      <div className="row acts">
        <button type="button" className="btn" onClick={() => void show()}>{t("insights.show")}</button>
        {readOnly ? null : dismissed ? <button type="button" className="btn" onClick={() => void act.recall(of)}>{t("insights.recall")}</button> : (
          <>
            <button type="button" className="btn" aria-expanded={asks === "tag"} onClick={() => setAsks(asks === "tag" ? null : "tag")}>{t("insights.tag")}</button>
            <button type="button" className="btn" aria-expanded={asks === "dismiss"} onClick={() => setAsks(asks === "dismiss" ? null : "dismiss")}>{t("insights.dismiss")}</button>
          </>
        )}
      </div>
      {asks === "tag" ? <Line label={t("insights.tag_label", { count: things.length })} yes={t("insights.tag_yes")} hints={[t("tag.important"), t("tag.follow_up")]} onDone={(tag) => done(act.setTag(things.map((x) => x.entity), tag, true))} />
        : asks === "dismiss" ? <Line label={t("insights.reason")} yes={t("insights.dismiss_yes")} onDone={(reason) => done(act.dismiss(of, reason))} /> : null}
    </section>
  );
}

function Dated({ of, rule: { dates } }: { of: Thing | undefined; rule: Rule }) {
  const t = useT();
  if (!of || !dates || of.first === null) return null;
  const { first, second } = of;
  return (
    <p className="small muted">
      {t("insights.dates", { what: sentence(whenText(t, dates.first)), day: t.date(first.at, first.within) })}
      {dates.second && second !== null ? <><br />{t("insights.dates", { what: sentence(whenText(t, dates.second)), day: t.date(second.at, second.within) })}</> : null}
    </p>
  );
}
