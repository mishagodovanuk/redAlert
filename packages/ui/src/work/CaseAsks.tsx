// Case dialogs: details, password, backups, deletion.
import { useEffect, useState } from "react";
import type { BackupRow, CaseInfo } from "@osint/client";
import * as act from "../app/actions";
import { type Ask, set, useApp } from "../app/state";
import { useT } from "../app/text";
import { NewPassword, PasswordField } from "../parts/Password";
import { Dialog, Field } from "../parts/parts";

const close = () => set({ ask: null });

/** Review date reached. */
export const isDue = (info: CaseInfo, now = Date.now()) => info.details.review !== null && info.details.review <= now;

/** Value for a date input. Stored as the start of the day in UTC. */
export const toField = (ms: number | null) => (ms === null ? "" : new Date(ms).toISOString().slice(0, 10));
export const fromField = (text: string) => (text ? Date.parse(text) : null);

export function CaseDialog() {
  const t = useT();
  const info = useApp((s) => s.info);
  return info ? <OpenCase key={info.name} info={info} t={t} /> : null;
}

function OpenCase({ info, t }: { info: CaseInfo; t: ReturnType<typeof useT> }) {
  const { name, details, protected: locked, read_only } = info;
  const [backups, setBackups] = useState<BackupRow[] | null>(null);
  const [purpose, setPurpose] = useState(details.purpose);
  const [scope, setScope] = useState(details.out_of_scope);
  const [review, setReview] = useState(toField(details.review));
  useEffect(() => {
    void act.attempt(async () => setBackups(await act.call({ op: "case.backups", args: { name } })));
  }, [name]);
  const changed = purpose.trim() !== details.purpose || scope.trim() !== details.out_of_scope || fromField(review) !== details.review;
  const save = async () => !changed || read_only || act.describeCase({ purpose, out_of_scope: scope, review: fromField(review) });
  /** Another dialog replaces this one, so save first. */
  const then = async (ask: Ask) => { if (await save()) set({ ask }); };
  const restore = (backup: string) => act.attempt(async () => {
    if (!await save()) return;
    const copy = await act.call({ op: "case.restore", args: { name, backup } });
    close();
    await act.openCase(copy);
  });
  return (
    <Dialog title={name} onClose={close} onSubmit={() => void save().then((ok) => { if (ok) close(); })} actions={
      <>
        <button type="button" className="btn danger" disabled={read_only} onClick={() => void then({ is: "delete_case", name })}>{t("case.delete")}</button>
        <span className="grow" />
        <button type="button" className="btn" autoFocus onClick={close}>{t(changed ? "cancel" : "close")}</button>
        {read_only ? null : <button type="submit" className="btn main" disabled={!changed}>{t("case.save")}</button>}
      </>
    }>
      <p className="muted">{t("many.entities", { count: info.entities })}, {t("many.links", { count: info.links })}</p>
      <Field label={t("case.purpose")} hint={t("case.purpose_hint")}><textarea name="case-purpose" rows={2} maxLength={4000} readOnly={read_only} value={purpose} onChange={(e) => setPurpose(e.target.value)} /></Field>
      <Field label={t("case.out_of_scope")} hint={t("case.out_of_scope_hint")}><textarea name="case-scope" rows={2} maxLength={4000} readOnly={read_only} value={scope} onChange={(e) => setScope(e.target.value)} /></Field>
      <Field label={t("case.review")} hint={isDue(info) ? t("case.due_hint") : t("case.review_hint")}><input type="date" name="case-review" max="9999-12-31" readOnly={read_only} value={review} onChange={(e) => setReview(e.target.value)} /></Field>
      <h3>{t("case.protection")}</h3>
      <p>{t(locked ? "case.has_password" : "case.no_password")}</p>
      {read_only ? null : (
        <div className="row">
          <button type="button" className="btn" onClick={() => void then({ is: "protect", remove: false })}>{t(locked ? "password.change" : "password.set")}</button>
          {locked ? <button type="button" className="btn" onClick={() => void then({ is: "protect", remove: true })}>{t("password.remove")}</button> : null}
        </div>
      )}
      <h3>{t("case.backups")}</h3>
      <p className="muted">{t("case.backups_text")}</p>
      {backups?.length === 0 ? <p>{t("case.no_backups")}</p> : null}
      {backups?.map((b) => (
        <div className="row" key={b.name}>
          <span className="grow num">{b.name}</span>
          {locked && !b.protected ? <span className="tag bad">{t("case.backup_open")}</span> : null}
          <button type="button" className="btn" aria-label={`${t("case.open_copy")}: ${b.name}`} onClick={() => void restore(b.name)}>{t("case.open_copy")}</button>
        </div>
      ))}
    </Dialog>
  );
}

export function Password({ name }: { name: string }) {
  const t = useT();
  const [password, setPassword] = useState("");
  const [wrong, setWrong] = useState(false);
  const [busy, setBusy] = useState(false);
  const open = async () => {
    if (!password || busy) return;
    setBusy(true);
    const ok = await act.unlockCase(name, password, (code) => {
      if (code === "wrong_password") setWrong(true);
      return code === "wrong_password";
    });
    setBusy(false);
    if (ok) close();
  };
  return (
    <Dialog title={t("password.open", { name })} onClose={close} onSubmit={() => void open()} actions={
      <>
        <button type="button" className="btn" onClick={close}>{t("cancel")}</button>
        <button type="submit" className="btn main" disabled={!password || busy}>{t("password.open_yes")}</button>
      </>
    }>
      <PasswordField label={t("case.protection")} name="password" focus value={password} error={wrong ? t("error.wrong_password") : undefined} onChange={(v) => { setPassword(v); setWrong(false); }} />
    </Dialog>
  );
}

export function Protect({ remove }: { remove: boolean }) {
  const t = useT();
  const locked = useApp((s) => s.info?.protected ?? false);
  const running = useApp((s) => s.jobs.some((j) => j.state !== "done"));
  const [old, setOld] = useState("");
  const [next, setNext] = useState("");
  const [wrong, setWrong] = useState(false);
  const [busy, setBusy] = useState(false);
  const ready = (!locked || old !== "") && (remove || next !== "");
  const title = t(remove ? "password.remove" : locked ? "password.change" : "password.set");
  const go = async () => {
    if (!ready || busy) return;
    setBusy(true);
    const ok = await act.protectCase(locked ? old : null, remove ? null : next, (code) => {
      if (code === "wrong_password") setWrong(true);
      return code === "wrong_password";
    });
    setBusy(false);
    if (ok) close();
  };
  return (
    <Dialog title={title} onClose={() => { if (!busy) close(); }} onSubmit={() => void go()} actions={
      <>
        <button type="button" className="btn" disabled={busy} onClick={close}>{t("cancel")}</button>
        <button type="submit" className={remove ? "btn danger" : "btn main"} disabled={!ready || busy}>{title}</button>
      </>
    }>
      {locked ? <PasswordField label={t("password.now")} name="old-password" focus value={old} error={wrong ? t("error.wrong_password") : undefined} onChange={(v) => { setOld(v); setWrong(false); }} /> : null}
      {remove ? <p>{t("password.remove_text")}</p> : <NewPassword focus={!locked} onChange={setNext} />}
      {remove ? null : <p className="muted">{t("password.covers")}</p>}
      {running ? <p className="note warn">{t("password.stops")}</p> : null}
    </Dialog>
  );
}

/** Irreversible, so the name has to be typed. */
export function DeleteCase({ name }: { name: string }) {
  const t = useT();
  const [typed, setTyped] = useState("");
  const same = typed.trim().toLowerCase() === name.toLowerCase();
  const go = () => {
    if (!same) return;
    close();
    void act.deleteCase(name);
  };
  return (
    <Dialog title={t("delete_case.title", { name })} onClose={close} onSubmit={go} actions={
      <>
        <button type="button" className="btn" onClick={close}>{t("cancel")}</button>
        <button type="submit" className="btn danger" disabled={!same}>{t("delete_case.yes")}</button>
      </>
    }>
      <p>{t("delete_case.text")}</p>
      <p className="note warn">{t("delete_case.traces")}</p>
      <Field label={t("delete_case.type", { name })}><input type="text" name="case-to-delete" autoFocus autoComplete="off" spellCheck={false} value={typed} onChange={(e) => setTyped(e.target.value)} /></Field>
    </Dialog>
  );
}
