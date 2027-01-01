// Pages from the browser add-on, waiting to be assigned.
import type { WaitingContent, WaitingPage } from "@osint/client";
import { useEffect, useMemo, useState } from "react";
import * as act from "../app/actions";
import { type Ask, get, set, useApp } from "../app/state";
import { useT } from "../app/text";
import { Dialog, Field, Icon } from "../parts/parts";
import { PastedFields, usePasted } from "./fields";
import { aboutPage } from "./about";

const close = () => set({ ask: null });
/** Maximum number of suggestions. */
const SHOWN = 50;
const short = (page: string) => page.replace(/^https?:\/\//, "");

/** Shown on every screen. */
export function InboxStrip() {
  const t = useT();
  const waiting = useApp((s) => s.waiting);
  const info = useApp((s) => s.info);
  const [first] = waiting;
  if (!first) return null;
  const name = first.title || short(first.page);
  const drop = () => set({ ask: { is: "confirm", title: "inbox.drop_title", text: "inbox.drop_text", values: { name }, yes: "inbox.drop", danger: true, run: () => act.dropPage(first.id) } });
  return (
    <div className="strip visit" id="inbox" role="status">
      <span className="grow clip">{t("inbox.waiting", { count: waiting.length })} <b>{name}</b></span>
      {info && !info.read_only
        ? <button type="button" className="btn main" onClick={() => set({ ask: { is: "inbox", page: first } })}>{t("inbox.open")}</button>
        : <span className="small">{t("inbox.needs_case")}</span>}
      <button type="button" className="quiet" aria-label={t("inbox.drop")} title={t("inbox.drop")} onClick={drop}><Icon name="close" /></button>
    </div>
  );
}

function Pick({ chosen, choose }: { chosen: number | null; choose: (id: number) => void }) {
  const t = useT();
  const entities = useApp((s) => s.entities);
  const [find, setFind] = useState("");
  const said = find.trim().toLocaleLowerCase(t.lang);
  const all = useMemo(() => [...entities.values()].filter((e) => !said || e.display.toLocaleLowerCase(t.lang).includes(said) || e.value.toLocaleLowerCase(t.lang).includes(said)), [entities, said, t.lang]);
  // Always keep the selected entity visible in the list.
  const kept = chosen === null ? undefined : entities.get(chosen);
  const list = kept ? [kept, ...all.filter((e) => e.id !== kept.id)] : all;
  return (
    <>
      <Field label={t("inbox.find")}><input type="search" name="find-entity" autoComplete="off" spellCheck={false} value={find} onChange={(e) => setFind(e.target.value)} /></Field>
      <Field label={t("inbox.about")} hint={list.length > SHOWN ? t("inbox.more", { count: list.length - SHOWN }) : undefined}>
        <select name="entity" size={6} required value={chosen ?? ""} onChange={(e) => choose(Number(e.target.value))}>
          {/* Otherwise the first option looks selected, and choosing it fires no event. */}
          {chosen === null ? <option value="" disabled>{t("inbox.choose")}</option> : null}
          {list.slice(0, SHOWN).map((e) => <option key={e.id} value={e.id}>{e.display} ({t.named("type", e.type)})</option>)}
        </select>
      </Field>
    </>
  );
}

export function SavePage({ page }: Extract<Ask, { is: "inbox" }>) {
  const [content, setContent] = useState<WaitingContent | null>(null);
  useEffect(() => {
    let current = true;
    void act.attempt(async () => {
      const found = await act.call({ op: "inbox.get", args: { page: page.id } });
      if (current) setContent(found);
    }).then((ok) => { if (!ok && current) close(); });
    return () => { current = false; };
  }, [page.id]);
  return content ? <SaveForm row={page} content={content} /> : null;
}

function SaveForm({ row, content }: { row: WaitingPage; content: WaitingContent }) {
  const t = useT();
  const { picture, text, selected } = content;
  const any = useApp((s) => s.entities.size > 0);
  const [guess] = useState(() => { const s = get(); return aboutPage(row.page, s.entities.values(), s.selected, s.visits); });
  const [isNew, setNew] = useState(!any);
  const [entity, setEntity] = useState<number | null>(guess);
  const [busy, setBusy] = useState(false);
  // A short selection is most likely the value itself.
  const words = selected && text && !text.includes("\n") && text.length <= 200 ? text : null;
  const pasted = usePasted("", words ?? row.page);
  const fresh = pasted.entries?.length === 1 ? pasted.entries[0] : undefined;
  const ready = !busy && (isNew ? fresh !== undefined : entity !== null);
  const save = async () => {
    if (!ready) return;
    setBusy(true);
    const ok = await act.keepPage(row.id, isNew && fresh ? fresh : entity ?? 0);
    setBusy(false);
    if (ok) close();
  };
  return (
    <Dialog wide title={t("inbox.title")} onClose={close} onSubmit={() => void save()} actions={
      <>
        <button type="button" className="btn" onClick={close}>{t("inbox.later")}</button>
        <button type="submit" className="btn main" disabled={!ready}>{t("capture.save")}</button>
      </>
    }>
      <p><b>{row.title}</b><br /><span className="mono wrap">{row.page}</span></p>
      <div className="two">
        <div>
          {picture ? <img className="seen small-seen" src={`data:image/${picture.format};base64,${picture.data}`} width={picture.width} height={picture.height} alt={t("capture.picture_of", { page: row.page })} /> : <p className="muted">{t("inbox.no_picture")}</p>}
          <h3>{t(selected ? "inbox.selection" : "capture.text")}</h3>
          {text ? <pre className="seen-text" tabIndex={0}>{text}</pre> : <p className="muted">{t("inbox.no_text")}</p>}
        </div>
        <fieldset className="opts">
          <legend>{t("inbox.what")}</legend>
          <label className="chk"><input type="radio" name="which" checked={!isNew} disabled={!any} onChange={() => setNew(false)} />{t("inbox.known")}</label>
          <label className="chk"><input type="radio" name="which" checked={isNew} onChange={() => setNew(true)} />{t("inbox.new")}</label>
          {isNew ? <PastedFields of={pasted} label={t("add.value")} rows={2} /> : <Pick chosen={entity} choose={setEntity} />}
          {isNew && pasted.lines.length > 1 ? <p className="note warn">{t("inbox.only_one")}</p> : null}
        </fieldset>
      </div>
    </Dialog>
  );
}
