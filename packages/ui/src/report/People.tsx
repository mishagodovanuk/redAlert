// Personal data in the report and what is hidden.
import { useMemo, useState } from "react";
import type { CaptureRow, Report, ReportBuilt, ReportItem } from "@osint/client";
import { type Ask, set } from "../app/state";
import { type T, useT } from "../app/text";
import { said } from "../work/said";
import { TypeIcon } from "../parts/parts";
import { leaveOut } from "./draft";

const MOST = 200;

/** Redacted places in the author's text. */
export const whereIn = (t: T, struck: ReportBuilt["struck"]) =>
  struck.map((s) => (typeof s === "object" ? t("report.conclusion", { number: s.conclusion }) : t(({ title: "report.name", author: "report.author", summary: "report.summary", open: "paper.open", purpose: "paper.purpose" } as const)[s]))).join(", ");

export function People({ report, built, captures, change, hideAll }: { report: Report; built: ReportBuilt; captures: readonly CaptureRow[]; change: (r: Report) => void; hideAll: () => void }) {
  const t = useT();
  const [only, setOnly] = useState(true);
  const [find, setFind] = useState("");
  const wanted = find.trim().toLowerCase();
  const groups = useMemo(() => [...Map.groupBy(built.items, (i) => i.entity).values()].filter((all) =>
    (!only || all.some((i) => i.personal || i.hidden || i.near)) && (!wanted || all.some((i) => i.display.toLowerCase().includes(wanted) || i.values.some((v) => v.toLowerCase().includes(wanted))))
  ), [built, only, wanted]);
  const check = (i: ReportItem, name: string) => <label className="hit"><input type="checkbox" checked={i.hidden} aria-label={t("report.leave_out_of", { name })} onChange={(e) => change(leaveOut(report, i, e.target.checked))} /></label>;
  const near = (i: ReportItem) => (i.near ? <span className="tag warn">{t("report.near")}</span> : null);
  const cited = new Set(report.conclusions.flatMap((c) => c.evidence.flatMap((e) => ("capture" in e ? [e.capture] : []))));
  const pages = captures.filter((c) => cited.has(c.id) && c.has_picture);
  const out = new Set(built.items.flatMap((i) => (i.property === null && i.hidden ? [i.entity] : [])));
  return (
    <div className="desk" id="report-people">
      <p>{t("report.people_text")}</p>
      <p className="muted">{t("report.own_words")}</p>
      {built.struck.length ? <p className="note warn" role="status">{t("report.struck", { where: whereIn(t, built.struck) })}</p> : null}
      <div className="row">
        <button type="button" className="btn main" id="hide-all" disabled={!built.items.some((i) => !i.hidden && (i.personal || i.near))} onClick={hideAll}>{t("report.hide_all")}</button>
        <button type="button" className="btn" disabled={!report.hidden.length && !report.hidden_facts.length} onClick={() => change({ ...report, hidden: [], hidden_facts: [] })}>{t("report.show_all")}</button>
        <label className="check"><input type="checkbox" checked={only} onChange={(e) => setOnly(e.target.checked)} /> {t("report.only_personal")}</label>
        <input type="search" className="grow" name="personal" autoComplete="off" spellCheck={false} aria-label={t("report.filter")} placeholder={t("report.filter")} value={find} onChange={(e) => setFind(e.target.value)} />
      </div>
      {groups.length ? (
        <table className="leave">
          <thead><tr><th scope="col">{t("report.leave_out")}</th><th scope="col">{t("paper.says")}</th></tr></thead>
          {groups.slice(0, MOST).map((all) => (
            <tbody key={all[0]?.entity}>
              {all.filter((i) => i.property === null || !only || i.personal || i.hidden || i.near).map((i) => {
                const name = i.property === null ? i.display : `${i.display}, ${t.named("property", i.property)}`;
                return (
                  <tr key={i.property ?? ""} className={i.hidden ? "out" : undefined}>
                    <td>{check(i, name)}</td>
                    <td className="wrap">{i.property === null ? <><TypeIcon type={i.type} /> <b>{i.display}</b> <span className="muted small">{t.named("type", i.type)}</span></> : <span className="part">{t.named("property", i.property)}: {i.values.map((v) => said(t, i.property ?? "", v)).join("; ")}</span>} {near(i)}</td>
                  </tr>
                );
              })}
            </tbody>
          ))}
        </table>
      ) : <p>{t(wanted ? "report.pick_nothing" : "report.nothing_personal")}</p>}
      {groups.length > MOST ? <p className="muted">{t("report.more_items", { count: groups.length - MOST })}</p> : null}
      {pages.length ? (
        <fieldset>
          <legend>{t("report.pictures")}</legend>
          <p className="muted">{t("report.pictures_text")}</p>
          {pages.map((p) => (
            <div className="row" key={p.id}>
              <label className="check"><input type="checkbox" disabled={out.has(p.entity)} checked={report.pictures.includes(p.id) && !out.has(p.entity)} onChange={(e) => change({ ...report, pictures: [...report.pictures.filter((id) => id !== p.id), ...(e.target.checked ? [p.id] : [])] })} /> <span className="wrap">{p.title || p.page}</span></label>
              <button type="button" className="quiet" aria-haspopup="dialog" onClick={() => set({ ask: { is: "seen", capture: p.id } satisfies Ask })}>{t("capture.show")}</button>
              {out.has(p.entity) ? <small className="muted">{t("report.picture_hidden")}</small> : null}
            </div>
          ))}
        </fieldset>
      ) : null}
    </div>
  );
}
