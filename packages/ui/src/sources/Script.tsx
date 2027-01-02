// Script settings and approval.
import { useCallback, useEffect, useRef, useState } from "react";
import type { ScriptLook, ScriptTemplate, SourceEntry, TemplateAnswer } from "@osint/client";
import * as act from "../app/actions";
import { useT } from "../app/text";
import { Dialog } from "../parts/parts";
import { Flaws, Text, useForm } from "./form";
import { linesOf, whole, write } from "./record";

export function ScriptFields() {
  const t = useT();
  return (
    <>
      <p className="note">{t("script.text")}</p>
      <Template />
      <Text at="script.folder" label={t("script.folder")} hint={t("script.folder_hint")} optional mono />
      <Text at="script.program" label={t("script.program")} hint={t("script.program_hint")} mono placeholder="python" />
      <Arguments />
    </>
  );
}

const TEMPLATES: readonly ScriptTemplate[] = ["empty", "own_table", "page_title"];

/** Writes a template to a folder and fills in the form. The folder is picked in a native dialog. */
function Template() {
  const t = useT();
  const { change } = useForm();
  const [open, setOpen] = useState(false);
  const [which, setWhich] = useState<ScriptTemplate>("empty");
  const [busy, setBusy] = useState(false);
  const [answer, setAnswer] = useState<Exclude<TemplateAnswer, { outcome: "cancelled" }> | null>(null);
  const start = async () => {
    if (busy) return;
    setBusy(true);
    await act.attempt(async () => {
      const got = await act.call({ op: "script.template", args: { template: which, language: t.lang } });
      if (got.outcome === "cancelled") return;
      setAnswer(got);
      setOpen(false);
      if (got.outcome === "saved") change((r) => ({ ...whole(got.record), name: r.name.trim() || got.record.name, auth: r.auth ?? null }));
    });
    setBusy(false);
  };
  return (
    <>
      <div className="row"><button type="button" className="btn" id="script-template" onClick={() => setOpen(true)}>{t("script.template")}</button></div>
      <div role="status" id="template-state">
        {!answer ? null : answer.outcome === "saved" ? (
          <>
            <p className="wrap">{t("script.template_saved", { folder: answer.folder, list: answer.files.join(", ") })}</p>
            {answer.interpreter_found ? null : <p className="err">{t("script.no_python")}</p>}
          </>
        ) : answer.outcome === "taken" ? <p className="err wrap">{t("script.template_taken", { folder: answer.folder, list: answer.files.join(", ") })}</p>
          : <p className="err wrap">{t("script.template_unwritable", { folder: answer.folder })}</p>}
      </div>
      {open ? (
        <Dialog title={t("script.template_title")} onClose={() => { if (!busy) setOpen(false); }} onSubmit={() => void start()} actions={
          <>
            <button type="button" className="btn" disabled={busy} onClick={() => setOpen(false)}>{t("cancel")}</button>
            <button type="submit" className="btn main" disabled={busy}>{t("script.template_folder")}</button>
          </>
        }>
          <fieldset className="opts">
            <legend>{t("script.template_which")}</legend>
            {TEMPLATES.map((x) => (
              <label className="opt" key={x}><input type="radio" name="template" value={x} checked={which === x} onChange={() => setWhich(x)} /><span>{t(`script.template_${x}`)}<br /><small className="muted">{t(`script.template_${x}_hint`)}</small></span></label>
            ))}
          </fieldset>
          <p className="muted">{t("script.template_hint")}</p>
        </Dialog>
      ) : null}
    </>
  );
}

/** One argument per line. Order and duplicates matter. */
function Arguments() {
  const t = useT();
  const { record, change } = useForm();
  const at = "script.arguments";
  const value = record.script?.arguments ?? [];
  const [text, setText] = useState(value.join("\n"));
  useEffect(() => { if (linesOf(text).join("\n") !== value.join("\n")) setText(value.join("\n")); }, [value]);
  return (
    <label className="f" data-field={at}>
      <span>{t("script.arguments")}</span>
      <textarea name={at} rows={3} className="mono" autoComplete="off" spellCheck={false} placeholder="main.py" value={text} onChange={(e) => {
        setText(e.target.value);
        change((r) => write(r, at, linesOf(e.target.value)));
      }} />
      <Flaws at={at} />
      <small>{t("script.arguments_hint")}</small>
    </label>
  );
}

/** Approval state of the saved script. The prompt itself is a native dialog. */
export function Permission({ entry, unsaved }: { entry: SourceEntry | null; unsaved: boolean }) {
  const t = useT();
  const id = entry?.row.id;
  const revision = entry?.row.revision;
  const [look, setLook] = useState<ScriptLook | null>(null);
  const [busy, setBusy] = useState(false);
  const latest = useRef(0);
  const waiting = useRef(false);
  const ask = useCallback(async (what: () => Promise<ScriptLook>) => {
    const mine = ++latest.current;
    waiting.current = true;
    setBusy(true);
    await act.attempt(async () => {
      const got = await what();
      if (mine === latest.current) setLook(got);
    });
    if (mine !== latest.current) return;
    waiting.current = false;
    setBusy(false);
  }, []);
  const check = useCallback(() => {
    if (id) void ask(() => act.call({ op: "script.look", args: { source: id } }));
  }, [id, ask]);
  useEffect(() => {
    setLook(null);
    check();
    return () => { latest.current++; };
  }, [check, revision]);
  // Files may change outside the app, so refresh on focus. Not while the native prompt is open: its pending
  // answer must not be overwritten by an older state.
  useEffect(() => {
    const back = () => { if (!waiting.current) check(); };
    addEventListener("focus", back);
    return () => removeEventListener("focus", back);
  }, [check]);

  const allow = (mark: string) => ask(async () => {
    try {
      return await act.call({ op: "script.allow", args: { source: id as string, mark, language: t.lang } });
    } catch (e) {
      // Changed since it was displayed. Show the new state before asking again.
      act.failed(e);
      return act.call({ op: "script.look", args: { source: id as string } });
    }
  });
  return (
    <section className="permission" data-field="script.permission" tabIndex={-1} aria-labelledby="permission">
      <h3 id="permission">{t("script.permission")}</h3>
      <p className="note warn">{t("script.warning")}</p>
      {!id || unsaved ? <p>{t("script.save_first")}</p> : !look ? <p className="muted" role="status">{t("script.looking")}</p> : (
        <>
          <p role="status" id="script-state"><b>{t(look.trouble ? "script.cannot" : look.allowed ? "script.allowed" : look.changed ? "script.changed" : "script.not_allowed")}</b></p>
          {look.trouble ? <p className="err">{t(`script.${look.trouble}`)}</p> : (
            <>
              <p className="mono wrap">{look.program}</p>
              <details className="more"><summary>{t("script.files", { count: look.file_count })}</summary>
                <ul className="mono">{look.files.map((f) => <li key={f} className="wrap">{f}</li>)}</ul>
                {look.file_count > look.files.length ? <small className="muted">{t("script.more_files", { count: look.file_count - look.files.length })}</small> : null}
              </details>
            </>
          )}
          <div className="row">
            {look.mark && !look.allowed ? <button type="button" className="btn" id="script-allow" disabled={busy} onClick={() => void allow(look.mark as string)}>{t("script.allow")}</button> : null}
            {look.allowed || look.changed ? <button type="button" className="btn" id="script-forbid" disabled={busy} onClick={() => void ask(() => act.call({ op: "script.forbid", args: { source: id } }))}>{t("script.forbid")}</button> : null}
            <button type="button" className="quiet" disabled={busy} onClick={check}>{t("script.look_again")}</button>
          </div>
        </>
      )}
    </section>
  );
}
