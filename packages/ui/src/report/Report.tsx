// Report editor with a live preview.
import { type Dispatch, type KeyboardEvent, type SetStateAction, useCallback, useEffect, useRef, useState } from "react";
import type { Basis, Citable, Conclusion, EntityRow, Odds, Report, ReportBuilt, ReportView } from "@osint/client";
import * as act from "../app/actions";
import { get, MAIN, set, useApp } from "../app/state";
import { useT } from "../app/text";
import { LANGUAGES, type Lang } from "../i18n";
import { Field, Icon, TypeIcon } from "../parts/parts";
import { download } from "../sources/do";
import { Attach } from "./Attach";
import { called, type Inside, isBlank, keyOf, leaveOutPersonal, moved, noConclusion } from "./draft";
import { People, whereIn } from "./People";
import { BASES, css, file, LADDER, mapOf, paper } from "./render";

const STEPS = ["write", "people", "read"] as const;
type Step = (typeof STEPS)[number];
const build = (report: Report) => act.call({ op: "report.build", args: { report } });

/** Keyed by case. */
export function ReportPage() {
  const t = useT();
  const name = useApp((s) => s.info?.name);
  const [begin, setBegin] = useState<{ report: Report; citable: Citable; merged: ReadonlyMap<number, EntityRow> } | null>(null);
  useEffect(() => {
    let current = true;
    void act.attempt(async () => {
      const [kept, citable] = await Promise.all([act.call({ op: "report.get" }), act.call({ op: "report.citable" })]);
      const { info, lang, entities } = get();
      // Resolve citations of entities that have been merged since.
      const old = [...new Set(kept.conclusions.flatMap((c) => c.evidence.flatMap((e) => ("entity" in e && !entities.has(e.entity) ? [e.entity] : []))))];
      const merged = new Map<number, EntityRow>();
      await Promise.all(old.map((entity) => act.call({ op: "entity.get", args: { entity } }).then((d) => merged.set(entity, d.entity), () => null)));
      const report = isBlank(kept) ? { ...kept, language: lang, title: info?.name ?? "", conclusions: [noConclusion()] } : kept;
      if (current) setBegin({ report, citable, merged });
    });
    return () => { current = false; };
  }, [name]);
  return begin ? <Editor key={name} {...begin} /> : <p className="pad muted" role="status">{t("report.loading")}</p>;
}

function Editor({ report: first, citable, merged }: { report: Report; citable: Citable; merged: ReadonlyMap<number, EntityRow> }) {
  const t = useT();
  const readOnly = useApp((s) => s.info?.read_only ?? false);
  const caseName = useApp((s) => s.info?.name ?? "");
  const entities = useApp((s) => s.entities);
  const links = useApp((s) => s.links);
  const [base, setBase] = useState(first);
  const [report, setReport] = useState(first);
  const [step, setStep] = useState<Step>("write");
  const [busy, setBusy] = useState(false);
  const built = useBuilt(report, step !== "write");
  const unsaved = !readOnly && JSON.stringify(report) !== JSON.stringify(base);
  useEffect(() => { set({ unsaved }); }, [unsaved]);
  useEffect(() => () => set({ unsaved: false }), []);

  const save = async () => {
    if (busy || !unsaved) return;
    setBusy(true);
    const sent = report;
    if (await act.attempt(() => act.call({ op: "report.save", args: { report: sent } }))) {
      setBase(sent);
      act.say("report.saved");
    }
    setBusy(false);
  };
  const saving = useRef(save);
  saving.current = save;
  useEffect(() => {
    const keys = (e: globalThis.KeyboardEvent) => {
      if (!(e.ctrlKey || e.metaKey) || e.code !== "KeyS") return;
      e.preventDefault();
      if (!document.querySelector("dialog[open]")) void saving.current();
    };
    addEventListener("keydown", keys);
    return () => removeEventListener("keydown", keys);
  }, []);
  const hideAll = async () => {
    setBusy(true);
    await act.attempt(async () => {
      let next = report;
      // Hiding someone can reveal new hints to them, so repeat until nothing changes.
      for (let round = 0; round < 4; round++) {
        const then = leaveOutPersonal(next, (await build(next)).items);
        if (then.hidden.length === next.hidden.length && then.hidden_facts.length === next.hidden_facts.length) break;
        next = then;
      }
      setReport(next);
    });
    setBusy(false);
  };
  const go = (to: Step) => {
    setStep(to);
    document.getElementById("report-step")?.scrollTo(0, 0);
  };
  const arrows = (e: KeyboardEvent<HTMLElement>) => {
    const by = e.key === "ArrowRight" ? 1 : e.key === "ArrowLeft" ? -1 : 0;
    if (!by) return;
    e.preventDefault();
    const to = STEPS[(STEPS.indexOf(step) + by + STEPS.length) % STEPS.length] as Step;
    go(to);
    document.getElementById(`step-${to}`)?.focus();
  };
  return (
    <main id="conclusions">
      <div className="head">
        <button type="button" className="quiet" onClick={() => act.go("case")}><Icon name="back" /> {t("report.back")}</button>
        <h1>{t("report.title")}</h1>
        <div role="tablist" aria-label={t("report.steps")} onKeyDown={arrows}>
          {STEPS.map((s) => <button type="button" role="tab" key={s} id={`step-${s}`} className="quiet" aria-selected={step === s} aria-controls="report-step" tabIndex={step === s ? 0 : -1} onClick={() => go(s)}>{t(`report.${s}`)}</button>)}
        </div>
        <span className="grow" />
        {unsaved ? <span className="tag warn">{t("edit.unsaved")}</span> : null}
        {readOnly ? null : <button type="button" className={`btn${step === "read" ? "" : " main"}`} id="save-report" title={t("tool.keys", { keys: "Ctrl S" })} disabled={busy || !unsaved} onClick={() => void save()}>{t("edit.save")}</button>}
        {step === "read" && built ? <SaveFile built={built} name={caseName} /> : null}
      </div>
      {readOnly ? <p className="strip" role="status">{t("report.read_only")}</p> : null}
      <div id="report-step" role="tabpanel" aria-labelledby={`step-${step}`} tabIndex={-1}>
        {step === "write" ? <Write report={report} change={setReport} inside={{ entities, links, citable, merged }} /> :
         !built ? <p className="pad muted" role="status">{t("report.building")}</p> :
         step === "people" ? <People report={report} built={built} captures={citable.captures} change={setReport} hideAll={() => void hideAll()} /> :
         <Read built={built} />}
      </div>
    </main>
  );
}

/** Latest rendering. The old one stays visible while loading. */
function useBuilt(report: Report, on: boolean): ReportBuilt | null {
  const [built, setBuilt] = useState<ReportBuilt | null>(null);
  useEffect(() => {
    if (!on) return;
    let current = true;
    void act.attempt(async () => {
      const next = await build(report);
      if (current) setBuilt(next);
    });
    return () => { current = false; };
  }, [report, on]);
  return on ? built : null;
}

function SaveFile({ built, name }: { built: ReportBuilt; name: string }) {
  const t = useT();
  const go = () => act.attempt(async () => {
    download(`${built.view.title || name}.html`, file(built.view, await mapOf(built.view)), "text/html");
    act.say("report.file_saved");
  });
  return <button type="button" className="btn main" id="save-file" onClick={() => void go()}>{t("report.save_file")}</button>;
}

function Read({ built }: { built: ReportBuilt }) {
  const t = useT();
  const weak = built.view.conclusions.filter((c) => c.standing !== "evidence").length;
  const near = built.items.filter((i) => i.near).length;
  const personal = built.items.filter((i) => i.personal && !i.hidden).length;
  return (
    <>
      <div className="desk" id="report-notes">
        {weak ? <p className="note warn">{t("report.weak", { count: weak })}</p> : null}
        {built.struck.length ? <p className="note warn">{t("report.struck", { where: whereIn(t, built.struck) })}</p> : null}
        {near ? <p className="note warn">{t("report.nears", { count: near })}</p> : null}
        {personal ? <p className="note">{t("report.personal_in", { count: personal })}</p> : null}
        {built.pictures_left ? <p className="note warn">{t("report.pictures_left", { count: built.pictures_left })}</p> : null}
        <p className="muted">{t("report.not_protected")} {t("report.pdf")}</p>
      </div>
      <Paper view={built.view} />
    </>
  );
}

/** Preview in an iframe, to isolate its styles. */
function Paper({ view }: { view: ReportView }) {
  const ref = useRef<HTMLDivElement>(null);
  useEffect(() => {
    const host = ref.current;
    if (!host) return;
    let current = true;
    void act.attempt(async () => {
      const map = await mapOf(view);
      if (!current) return;
      const root = host.shadowRoot ?? host.attachShadow({ mode: "open" });
      if (!root.adoptedStyleSheets.length) {
        const sheet = new CSSStyleSheet();
        sheet.replaceSync(css);
        root.adoptedStyleSheets = [sheet];
      }
      // All values are escaped (html.ts), and the CSP blocks scripts as well.
      root.innerHTML = paper(view, map).text;
    });
    return () => { current = false; };
  }, [view]);
  useEffect(() => {
    const host = ref.current;
    // Handle anchor links here, so the location doesn't change.
    const follow = (e: Event) => {
      const a = e.composedPath().find((n): n is HTMLAnchorElement => n instanceof HTMLAnchorElement);
      if (!a) return;
      e.preventDefault();
      const to = host?.shadowRoot?.getElementById((a.getAttribute("href") ?? "").slice(1));
      host?.shadowRoot?.querySelector(".found")?.classList.remove("found");
      to?.classList.add("found");
      to?.scrollIntoView({ block: "center" });
    };
    host?.addEventListener("click", follow);
    return () => host?.removeEventListener("click", follow);
  }, []);
  return <div id="paper" ref={ref} />;
}

function Write({ report, change, inside }: { report: Report; change: Dispatch<SetStateAction<Report>>; inside: Inside }) {
  const t = useT();
  const graphs = useApp((s) => s.graphs);
  const purpose = useApp((s) => !!(s.info?.details.purpose || s.info?.details.out_of_scope));
  const [attach, setAttach] = useState<number | null>(null);
  const edit = (part: Partial<Report>) => change({ ...report, ...part });
  const list = report.conclusions;
  const put = (at: number, part: Partial<Conclusion>) => edit({ conclusions: list.map((c, i) => (i === at ? { ...c, ...part } : c)) });
  const close = useCallback(() => setAttach(null), []);
  return (
    <div className="desk" id="report-write">
      <Field label={t("report.name")}><input type="text" name="title" autoComplete="off" maxLength={300} value={report.title} onChange={(e) => edit({ title: e.target.value })} /></Field>
      <div className="two">
        <Field label={t("report.author")} hint={t("report.author_hint")}><input type="text" name="author" autoComplete="off" maxLength={300} value={report.author} onChange={(e) => edit({ author: e.target.value })} /></Field>
        <Field label={t("report.language")} hint={t("report.language_hint")}>
          <select name="report-language" value={report.language} onChange={(e) => edit({ language: e.target.value as Lang })}>{(Object.keys(LANGUAGES) as Lang[]).map((l) => <option key={l} value={l}>{LANGUAGES[l]}</option>)}</select>
        </Field>
      </div>
      <Field label={t("report.summary")} hint={t("report.summary_hint")}><textarea name="summary" rows={4} maxLength={20_000} value={report.summary} onChange={(e) => edit({ summary: e.target.value })} /></Field>

      <h2>{t("report.conclusions")}</h2>
      <p className="muted">{t("report.conclusions_hint")}</p>
      {list.map((c, i) => {
        const number = i + 1;
        return (
          // oxlint-disable-next-line react/no-array-index-key -- a conclusion is its place in the list
          <section className="concl" key={i} aria-label={t("report.conclusion", { number })}>
            <div className="row">
              <h3 className="grow">{t("report.conclusion", { number })}</h3>
              <button type="button" className="quiet" aria-label={t("report.up", { number })} title={t("report.up", { number })} disabled={i === 0} onClick={() => edit({ conclusions: moved(list, i, i - 1) })}><Icon name="up" /></button>
              <button type="button" className="quiet" aria-label={t("report.down", { number })} title={t("report.down", { number })} disabled={i === list.length - 1} onClick={() => edit({ conclusions: moved(list, i, i + 1) })}><Icon name="down" /></button>
              <button type="button" className="quiet" aria-label={t("report.remove", { number })} title={t("report.remove", { number })} onClick={() => {
                edit({ conclusions: list.filter((_, n) => n !== i) });
                if (c.text || c.evidence.length) act.say("report.removed", undefined, { undo: () => change((now) => ({ ...now, conclusions: now.conclusions.toSpliced(i, 0, c) })) });
              }}><Icon name="bin" /></button>
            </div>
            <textarea name={`conclusion-${number}`} rows={3} maxLength={20_000} aria-label={t("report.conclusion", { number })} value={c.text} onChange={(e) => put(i, { text: e.target.value })} />
            <div className="three">
              <Field label={t("report.odds")}>
                <select name={`odds-${number}`} value={c.odds ?? ""} onChange={(e) => put(i, { odds: (e.target.value || null) as Odds | null })}>
                  <option value="">{t("report.observed")}</option>
                  {LADDER.toReversed().map(([o, chance]) => <option key={o} value={o}>{t(`odds.${o}`)} ({chance})</option>)}
                </select>
              </Field>
              <Field label={t("report.basis")}>
                <select name={`basis-${number}`} value={c.basis ?? ""} onChange={(e) => put(i, { basis: (e.target.value || null) as Basis | null })}>
                  <option value="">{t("report.no_basis")}</option>
                  {BASES.map((b) => <option key={b} value={b} title={t(`basis.${b}_text`)}>{t(`basis.${b}`)}</option>)}
                </select>
              </Field>
              <Field label={t("report.why")}><input type="text" name={`why-${number}`} autoComplete="off" maxLength={300} value={c.why} onChange={(e) => put(i, { why: e.target.value })} /></Field>
            </div>
            <div className="row" role="group" aria-label={t("report.evidence")}>
              {c.evidence.map((e) => {
                const is = called(t, e, inside);
                const name = is?.name ?? t("report.gone");
                return (
                  <span className={`tag${is ? "" : " bad"}`} key={keyOf(e)} title={is?.more}>
                    {is?.type ? <TypeIcon type={is.type} /> : null}<span className="clip">{name}</span>
                    <button type="button" className="x" aria-label={t("report.detach", { name })} onClick={() => put(i, { evidence: c.evidence.filter((x) => x !== e) })}><Icon name="close" /></button>
                  </span>
                );
              })}
              {c.evidence.length ? null : <span className="muted small">{t("report.none")}</span>}
              <button type="button" className="btn" aria-haspopup="dialog" id={`attach-${number}`} onClick={() => setAttach(i)}>{t("report.attach")}</button>
            </div>
          </section>
        );
      })}
      <p><button type="button" className="btn" id="add-conclusion" onClick={() => edit({ conclusions: [...list, noConclusion()] })}>{t("report.add")}</button></p>
      <Field label={t("report.open")} hint={t("report.open_hint")}><textarea name="open" rows={3} maxLength={20_000} value={report.open} onChange={(e) => edit({ open: e.target.value })} /></Field>

      <h2>{t("report.also")}</h2>
      <Field label={t("report.graph")}>
        <select name="report-graph" value={report.graph ?? ""} onChange={(e) => edit({ graph: e.target.value ? Number(e.target.value) : null })}>
          <option value="">{t("report.no_graph")}</option>
          {graphs.map((g) => <option key={g.id} value={g.id}>{g.id === MAIN ? t("graphs.main") : g.name}</option>)}
        </select>
      </Field>
      <label className="check"><input type="checkbox" name="report-map" checked={report.map} onChange={(e) => edit({ map: e.target.checked })} /> {t("report.map")}</label>
      {purpose || report.purpose ? <label className="check"><input type="checkbox" name="report-purpose" checked={report.purpose} onChange={(e) => edit({ purpose: e.target.checked })} /> {t("report.purpose")}</label> : null}
      <p className="muted">{t("report.always")}</p>
      {attach !== null && list[attach] ? <Attach inside={inside} has={list[attach].evidence} onClose={close} onPick={(more) => { put(attach, { evidence: [...(list[attach]?.evidence ?? []), ...more] }); close(); }} /> : null}
    </div>
  );
}
