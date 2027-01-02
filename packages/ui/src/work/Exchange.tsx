// Import and export of cases and tables.
import { useEffect, useMemo, useRef, useState } from "react";
import type { Column, ErrorCode, Separator, Table, TablePlan, TablePreview } from "@osint/client";
import * as act from "../app/actions";
import { set, useApp } from "../app/state";
import { type T, useT } from "../app/text";
import { readPalette } from "../graph/icons";
import { onScreen, picture } from "../graph/picture";
import { LOOKS } from "../graph/types";
import type { Lang } from "../i18n";
import { NewPassword } from "../parts/Password";
import { ConfidenceSelect, Dialog, Field, TypeIcon } from "../parts/parts";
import { download } from "../sources/do";

const close = () => set({ ask: null });
const MB = 1 << 20;
/** Same limit as in the engine, checked before reading the file. */
const MOST = { case: 128 * MB, table: 32 * MB };
const SEPARATORS: Separator[] = ["comma", "semicolon", "tab"];
const TABLES: Table[] = ["entities", "links", "facts"];
type What = "case" | "picture" | "graphml" | Table;
/** Hide link labels in the picture beyond this. */
const FEW = 40;

/** Decodes a file. Spreadsheets may still save Windows-1251. */
export function decode(bytes: Uint8Array, lang: Lang): string {
  if (bytes[0] === 0xff && bytes[1] === 0xfe) return new TextDecoder("utf-16le").decode(bytes);
  if (bytes[0] === 0xfe && bytes[1] === 0xff) return new TextDecoder("utf-16be").decode(bytes);
  try {
    return new TextDecoder("utf-8", { fatal: true }).decode(bytes);
  } catch {
    return new TextDecoder(lang === "uk" ? "windows-1251" : "windows-1252").decode(bytes);
  }
}

/** Shows an error next to its field. */
function useErrors() {
  const [code, setCode] = useState<ErrorCode | "unavailable" | null>(null);
  const known = (c: ErrorCode | "unavailable") => {
    setCode(c);
    return true;
  };
  return { code, known, clear: () => setCode(null) };
}

export function ImportCase() {
  const t = useT();
  const { code, known, clear } = useErrors();
  const [file, setFile] = useState<File | null>(null);
  const [name, setName] = useState("");
  const [locked, setLocked] = useState(false);
  const [password, setPassword] = useState("");
  const [busy, setBusy] = useState(false);
  const large = file !== null && file.size > MOST.case;
  const ready = file !== null && !large && name.trim() !== "" && (!locked || password !== "") && !busy;
  const go = async () => {
    if (!ready) return;
    clear();
    setBusy(true);
    const text = await file.text().catch(() => null);
    if (text === null) known("storage");
    else if (await act.importCase(name.trim(), locked ? password : null, text, known)) close();
    setBusy(false);
  };
  const aboutName = code === "already_exists" || code === "bad_name";
  const error = (is: boolean) => (code && is ? t(`error.${code}`) : undefined);
  return (
    <Dialog title={t("case_in.title")} onClose={close} onSubmit={() => void go()} actions={
      <>
        <button type="button" className="btn" onClick={close}>{t("cancel")}</button>
        <button type="submit" className="btn main" disabled={!ready}>{t(busy ? "case_in.busy" : "case_in.go")}</button>
      </>
    }>
      <p>{t("case_in.text")}</p>
      <Field label={t("case_in.file")} error={large ? t("error.too_large") : error(!aboutName)}>
        <input type="file" name="case-file" accept=".json" autoFocus onChange={(e) => {
          const chosen = e.target.files?.[0] ?? null;
          clear();
          setFile(chosen);
          if (chosen) setName(chosen.name.replace(/\.json$/i, ""));
        }} />
      </Field>
      <Field label={t("start.name")} error={error(aboutName)}><input type="text" name="import-name" autoComplete="off" value={name} onChange={(e) => { clear(); setName(e.target.value); }} /></Field>
      <label className="check"><input type="checkbox" name="import-password" checked={locked} onChange={(e) => { setLocked(e.target.checked); setPassword(""); }} /> {t("start.password")}</label>
      {locked ? <NewPassword focus onChange={setPassword} /> : null}
      <p className="note">{t("case_in.trust")}</p>
    </Dialog>
  );
}

export function ExportCase() {
  const t = useT();
  const info = useApp((s) => s.info);
  const { code, known, clear } = useErrors();
  const graph = useApp((s) => s.graph);
  const graphs = useApp((s) => s.graphs);
  const [what, setWhat] = useState<What>("case");
  // The dialog covers the graph, so the picture can't change meanwhile.
  const [drawn] = useState(onScreen);
  const [names, setNames] = useState((drawn?.lines.length ?? 0) <= FEW);
  const [notes, setNotes] = useState(true);
  const [replies, setReplies] = useState(true);
  const [captures, setCaptures] = useState(true);
  // With a Ukrainian locale, the comma is the decimal separator.
  const [separator, setSeparator] = useState<Separator>(t.lang === "uk" ? "semicolon" : "comma");
  const [busy, setBusy] = useState(false);
  if (!info) return null;
  const own = graphs.find((g) => g.id === graph)?.name;
  const called = own ? `${info.name}, ${own}` : info.name;
  const go = async () => {
    if (busy) return;
    clear();
    setBusy(true);
    const ok = await act.attempt(async () => {
      if (what === "case") {
        download(`${info.name}.json`, await act.call({ op: "case.export", args: { notes, replies, captures } }), "application/json");
      } else if (what === "picture") {
        if (drawn) download(`${called}.png`, await picture(drawn, readPalette(), names, { confirmed: t("confidence.confirmed"), likely: t("confidence.likely"), possible: t("confidence.possible") }));
      } else if (what === "graphml") {
        download(`${called}.graphml`, await act.call({ op: "graph.export", args: { graph } }), "application/xml");
      } else {
        const type = separator === "tab" ? "text/tab-separated-values" : "text/csv";
        download(`${info.name}, ${t(`csv.${what}`)}.${separator === "tab" ? "tsv" : "csv"}`, await act.call({ op: "table.export", args: { table: what, separator } }), type);
      }
    }, known);
    setBusy(false);
    if (!ok) return;
    close();
    act.say("say.exported");
  };
  return (
    <Dialog title={t("case_out.title", { name: info.name })} onClose={close} onSubmit={() => void go()} actions={
      <>
        <button type="button" className="btn" onClick={close}>{t("cancel")}</button>
        <button type="submit" className="btn main" disabled={busy}>{t("export.file")}</button>
      </>
    }>
      <fieldset className="opts">
        <legend>{t("case_out.what")}</legend>
        {(["case", "picture", "graphml", ...TABLES] as const).map((w) => (
          <label className="opt" key={w}>
            <input type="radio" name="export-what" value={w} autoFocus={w === "case"} checked={what === w} disabled={w === "picture" && !drawn} onChange={() => { clear(); setWhat(w); }} />
            <span><b>{t(w === "case" ? "case_out.whole" : `csv.${w}`)}</b><br /><span className="muted">{t(w === "case" ? "case_out.whole_text" : w === "picture" && !drawn ? "case_out.no_picture" : `csv.${w}_text`)}</span></span>
          </label>
        ))}
      </fieldset>
      {what === "case" ? (
        <div className="opts outopts">
          <label className="check"><input type="checkbox" name="export-notes" checked={notes} onChange={(e) => setNotes(e.target.checked)} /> {t("case_out.notes")}</label>
          <label className="check"><input type="checkbox" name="export-replies" checked={replies} onChange={(e) => { clear(); setReplies(e.target.checked); }} /> {t("case_out.replies")}</label>
          <label className="check"><input type="checkbox" name="export-captures" checked={captures} onChange={(e) => { clear(); setCaptures(e.target.checked); }} /> {t("case_out.captures")}</label>
          <p className="muted">{t("case_out.replies_hint")}</p>
        </div>
      ) : what === "picture" ? (
        <div className="opts outopts">
          <label className="check"><input type="checkbox" name="export-names" checked={names} onChange={(e) => setNames(e.target.checked)} /> {t("case_out.names")}</label>
        </div>
      ) : what === "graphml" ? null : <div className="outopts"><Between value={separator} onChange={setSeparator} /></div>}
      {code ? <p className="err" role="alert">{t(code === "too_large" ? "case_out.too_large" : `error.${code}`)}</p> : null}
      <p className={info.protected ? "note warn" : "note"}>{t(info.protected ? "case_out.open_protected" : "case_out.open")}</p>
    </Dialog>
  );
}

function Between({ value, onChange }: { value: Separator; onChange: (s: Separator) => void }) {
  const t = useT();
  return (
    <Field label={t("csv.separator")}>
      <select name="separator" value={value} onChange={(e) => onChange(e.target.value as Separator)}>
        {SEPARATORS.map((s) => <option key={s} value={s}>{t(`csv.${s}`)}</option>)}
      </select>
    </Field>
  );
}

const ROLES = ["skip", "value", "type", "official", "to_value", "to_type", "to_official", "relation", "share", "true_from", "true_to", "confidence", "tags", "note", "property", "fact", "says"] as const satisfies Column["is"][];

/** Each role except "property" is unique, so take it from the other column. */
export function withRole(columns: Column[], at: number, is: Column["is"], name: string): Column[] {
  const once = is !== "skip" && is !== "property";
  return columns.map((c, i): Column => (i === at ? (is === "property" ? { is, name } : { is }) : once && c.is === is ? { is: "skip" } : c));
}

const isWhole = (plan: TablePlan) => plan.columns.some((c) => c.is === "value") && plan.columns.every((c) => c.is !== "property" || c.name.trim() !== "");

/** CSV import with a preview. */
export function ImportTable() {
  const t = useT();
  const { code, known, clear } = useErrors();
  const [text, setText] = useState<string | null>(null);
  const [pasted, setPasted] = useState("");
  const [plan, setPlan] = useState<TablePlan | null>(null);
  const [seen, setSeen] = useState<TablePreview | null>(null);
  const [busy, setBusy] = useState(false);
  /** Only use the latest response. */
  const turn = useRef(0);

  const look = async (of: string, how: { plan?: TablePlan; separator?: Separator }) => {
    const mine = ++turn.current;
    setBusy(true);
    clear();
    const ok = await act.attempt(async () => {
      const next = await act.call({ op: "table.preview", args: { text: of, ...how } });
      if (mine !== turn.current) return;
      setSeen(next);
      setPlan((p) => (how.plan ? p : next.plan));
      setText(of);
    }, known);
    if (mine === turn.current) setBusy(false);
    return ok;
  };
  const change = (next: TablePlan) => setPlan(next);
  useEffect(() => {
    // The guessed plan is displayed already.
    if (text === null || !plan || plan === seen?.plan || !isWhole(plan)) return;
    turn.current++;
    setBusy(true);
    const timer = setTimeout(() => void look(text, { plan }), 250);
    return () => clearTimeout(timer);
  }, [plan]);

  const open = async (file: File | undefined) => {
    if (!file) return;
    if (file.size > MOST.table) return void known("too_large");
    const bytes = await file.arrayBuffer().catch(() => null);
    if (bytes) await look(decode(new Uint8Array(bytes), t.lang), {});
    else known("storage");
  };
  const error = code ? t(code === "too_large" ? "table_in.too_large" : `error.${code}`) : undefined;

  if (text === null || !plan || !seen) {
    return (
      <Dialog wide title={t("table_in.title")} onClose={close} onSubmit={() => { if (pasted.trim() && !busy) void look(pasted, {}); }} actions={
        <>
          <button type="button" className="btn" onClick={close}>{t("cancel")}</button>
          <button type="submit" className="btn main" disabled={!pasted.trim() || busy}>{t("table_in.look")}</button>
        </>
      }>
        <p>{t("table_in.text")}</p>
        <Field label={t("table_in.file")} error={error}><input type="file" name="table-file" accept=".csv,.tsv,.txt" autoFocus onChange={(e) => void open(e.target.files?.[0])} /></Field>
        <Field label={t("table_in.paste")}><textarea className="mono" name="table-text" rows={9} spellCheck={false} value={pasted} onChange={(e) => setPasted(e.target.value)} /></Field>
      </Dialog>
    );
  }
  const whole = isWhole(plan);
  const good = seen.total - seen.bad;
  const go = async () => {
    if (!whole || busy || !good) return;
    setBusy(true);
    if (await act.importTable(text, plan, known)) close();
    else setBusy(false);
  };
  return (
    <Dialog wide title={t("table_in.title")} onClose={close} onSubmit={() => void go()} actions={
      <>
        <button type="button" className="btn" onClick={() => { turn.current++; clear(); setText(null); setBusy(false); }}>{t("table_in.other")}</button>
        <span className="grow" />
        <button type="button" className="btn" onClick={close}>{t("cancel")}</button>
        <button type="submit" className="btn main" disabled={!whole || busy || !good}>{t("table_in.go", { count: good })}</button>
      </>
    }>
      <Rows plan={plan} seen={seen} onChange={change} />
      {whole ? null : <p className="err" role="alert">{t(plan.columns.some((c) => c.is === "value") ? "table_in.nameless" : "table_in.no_value")}</p>}
      <Rules plan={plan} onChange={change} onSeparator={(separator) => void look(text, { separator })} />
      {error ? <p className="err" role="alert">{error}</p> : null}
      <Outlook seen={seen} busy={busy || !whole} />
    </Dialog>
  );
}

/** First rows with the column roles. */
function Rows({ plan, seen, onChange }: { plan: TablePlan; seen: TablePreview; onChange: (p: TablePlan) => void }) {
  const t = useT();
  const called = (i: number) => seen.names[i]?.trim() || t("table_in.column", { number: i + 1 });
  return (
    <div className="sheet" tabIndex={0} role="region" aria-label={t("table_in.rows")}>
      <table className="plain">
        <thead>
          <tr>
            {plan.columns.map((c, i) => (
              <th key={i} scope="col">
                <span className="clip">{called(i)}</span>
                <select aria-label={t("table_in.holds", { name: called(i) })} value={c.is} onChange={(e) => onChange({ ...plan, columns: withRole(plan.columns, i, e.target.value as Column["is"], called(i)) })}>
                  {ROLES.map((r) => <option key={r} value={r}>{t(`role.${r}`)}</option>)}
                </select>
                {c.is === "property" ? <input type="text" aria-label={t("table_in.property", { name: called(i) })} autoComplete="off" maxLength={60} value={c.name} onChange={(e) => onChange({ ...plan, columns: plan.columns.with(i, { is: "property", name: e.target.value }) })} /> : null}
              </th>
            ))}
          </tr>
        </thead>
        <tbody>
          {seen.rows.map((r, n) => <tr key={n}>{plan.columns.map((c, i) => <td key={i} className={c.is === "skip" ? "muted" : undefined}><div>{r[i] ?? ""}</div></td>)}</tr>)}
        </tbody>
      </table>
      {seen.total > seen.rows.length ? <p className="muted">{t("table_in.more", { count: seen.total - seen.rows.length })}</p> : null}
    </div>
  );
}

/** Defaults for rows without a value. */
function Rules({ plan, onChange, onSeparator }: { plan: TablePlan; onChange: (p: TablePlan) => void; onSeparator: (s: Separator) => void }) {
  const t = useT();
  const has = (is: Column["is"]) => plan.columns.some((c) => c.is === is);
  const type = (label: string, name: string, value: string | null | undefined, set: (v: string | null) => void) => (
    <Field label={label}>
      <select name={name} value={value ?? ""} onChange={(e) => set(e.target.value || null)}>
        <option value="">{t("add.detect")}</option>
        {Object.keys(LOOKS).map((x) => <option key={x} value={x}>{t.named("type", x)}</option>)}
      </select>
    </Field>
  );
  return (
    <div className="rules">
      <Between value={plan.separator} onChange={onSeparator} />
      {has("type") ? null : type(t("table_in.type"), "table-type", plan.type, (v) => onChange({ ...plan, type: v }))}
      {has("to_value") && !has("to_type") ? type(t("table_in.to_type"), "table-to-type", plan.to_type, (v) => onChange({ ...plan, to_type: v })) : null}
      {has("to_value") && !has("relation") ? <Field label={t("table_in.relation")}><input type="text" name="table-relation" autoComplete="off" maxLength={60} placeholder={t("relation.related_to")} value={plan.relation ?? ""} onChange={(e) => onChange({ ...plan, relation: e.target.value || null })} /></Field> : null}
      {has("confidence") ? null : <Field label={t("table_in.confidence")}><ConfidenceSelect value={plan.confidence} onChange={(confidence) => onChange({ ...plan, confidence })} /></Field>}
      <Field label={t("table_in.tag")}><input type="text" name="table-tag" autoComplete="off" maxLength={60} value={plan.tag ?? ""} onChange={(e) => onChange({ ...plan, tag: e.target.value || null })} /></Field>
      <label className="check"><input type="checkbox" name="table-header" checked={plan.header} onChange={(e) => onChange({ ...plan, header: e.target.checked })} /> {t("table_in.header")}</label>
    </div>
  );
}

function Outlook({ seen, busy }: { seen: TablePreview; busy: boolean }) {
  const t = useT();
  const types = useMemo(() => Object.entries(seen.entities), [seen]);
  return (
    <section aria-busy={busy} className={busy ? "stale" : undefined}>
      <h3>{t("table_in.gives")}</h3>
      <div className="row" aria-live="polite">
        {types.map(([type, count]) => <span className="tag" key={type}><TypeIcon type={type} />{t.named("type", type)} ×{t.number(count)}</span>)}
        {seen.links ? <span>{t("many.links", { count: seen.links })}</span> : null}
        {types.length ? null : <span className="muted">{t("table_in.nothing")}</span>}
      </div>
      {seen.bad ? <Bad seen={seen} t={t} /> : null}
    </section>
  );
}

const Bad = ({ seen, t }: { seen: TablePreview; t: T }) => (
  <details className="badrows" open={seen.bad <= 5}>
    <summary>{t("table_in.bad", { count: seen.bad })}</summary>
    <table className="plain">
      <thead><tr><th scope="col">{t("table_in.line")}</th><th scope="col">{t("table_in.why")}</th><th scope="col">{t("table_in.cell")}</th></tr></thead>
      <tbody>{seen.bad_rows.map((b) => <tr key={b.line}><td className="num">{t.number(b.line)}</td><td>{t(`row.${b.flaw}`)}</td><td className="mono">{b.text}</td></tr>)}</tbody>
    </table>
    {seen.bad > seen.bad_rows.length ? <p className="muted">{t("table_in.more", { count: seen.bad - seen.bad_rows.length })}</p> : null}
  </details>
);
