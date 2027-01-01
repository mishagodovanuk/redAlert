// Source pages opened in the browser, and adding findings from them.
import type { Confidence } from "@osint/client";
import { useState } from "react";
import * as act from "../app/actions";
import { type Ask, isShared, set, useApp, type Visit } from "../app/state";
import { useT } from "../app/text";
import { ConfidenceSelect, Dialog, Field, Icon } from "../parts/parts";
import { PictureField, usePicture } from "./Captures";
import { content } from "./content";
import { HOLDS } from "./ownership";
import { PastedFields, RelationFields, usePasted, useRelation } from "./fields";

const close = () => set({ ask: null });

export function OpenPage({ url, source, input, page, entity }: Extract<Ask, { is: "page" }>) {
  const t = useT();
  const row = useApp((s) => s.sources.find((x) => x.id === source));
  const looksUp = page === "link";
  const paste = looksUp && input !== null && row?.fills_in === false;
  const note = () => { if (looksUp && row && entity !== null) act.noteVisit({ source, name: row.name, entity, page: url }); };
  // Copying the address counts as opening the page.
  const copy = async () => {
    note();
    await navigator.clipboard.writeText(url);
    act.say("say.copied");
  };
  const go = async () => {
    close();
    if (paste) {
      await navigator.clipboard.writeText(input.value);
      act.say("say.paste_there");
    }
    if (await act.showPage(source, input, page)) note();
  };
  return (
    <Dialog title={t("page.title")} onClose={close} onSubmit={() => void act.attempt(go)}
      actions={
        <>
          <button type="button" className="btn" onClick={() => void copy()}>{t("page.copy")}</button>
          <button type="button" className="btn" onClick={close}>{t("cancel")}</button>
          <button type="submit" className="btn main" autoFocus>{t(paste ? "page.copy_open" : "page.open")}</button>
        </>
      }>
      <p className="mono wrap">{url}</p>
      {paste ? <p>{t("page.paste", { value: input.value })}</p> : null}
      <p>{t("page.text")}</p>
      {looksUp && row && input && isShared(row, [input.type]) ? <p className="note warn">{t("run.shared", { name: row.name })}</p> : null}
      {looksUp && row?.contact === "active" ? <p><span className="tag warn">{t("source.active")}</span> {t("page.active")}</p> : null}
    </Dialog>
  );
}

/** Last opened page without notes. */
export function LastVisit() {
  const t = useT();
  const visit = useApp((s) => s.visits.find((v) => s.entities.has(v.entity)));
  const name = useApp((s) => (visit ? s.entities.get(visit.entity)?.display : undefined));
  if (!visit) return null;
  return (
    <div className="strip visit" id="visit" role="status">
      <span className="grow clip">{t("visit.opened", { source: visit.name, name: name ?? "" })}</span>
      <button type="button" className="btn" onClick={() => set({ ask: { is: "result", visit } })}>{t("visit.add")}</button>
      <button type="button" className="quiet" aria-label={t("visit.leave")} title={t("visit.leave")} onClick={() => act.leaveVisit(visit)}><Icon name="close" /></button>
    </div>
  );
}

export const isWebPage = (text: string) => /^https?:\/\/\S/i.test(text.trim()) && URL.canParse(text.trim());

export function AddResult({ visit }: { visit: Visit }) {
  const t = useT();
  const name = useApp((s) => s.entities.get(visit.entity)?.display ?? "");
  const pasted = usePasted();
  const relation = useRelation();
  const picture = usePicture();
  const [page, setPage] = useState(visit.page);
  const [property, setProperty] = useState("");
  const [value, setValue] = useState("");
  const [quote, setQuote] = useState("");
  const [sure, setSure] = useState<Confidence>("likely");
  const [share, setShare] = useState("");
  const held = pasted.lines.length > 0 && HOLDS.includes(relation.said);
  const [busy, setBusy] = useState(false);
  const [refused, setRefused] = useState(false);
  const goodPage = isWebPage(page);
  const fact = property.trim() && value.trim() ? [property.trim(), value.trim()] as [string, string] : null;
  const half = !fact && (property.trim() !== "" || value.trim() !== "");
  const something = pasted.lines.length > 0 || property.trim() !== "" || value.trim() !== "";
  const ready = goodPage && !busy && !half && pasted.entries !== null && (pasted.lines.length === 0 || relation.said !== "") && (pasted.lines.length > 0 || fact !== null);
  const save = async () => {
    setBusy(true);
    setRefused(false);
    const ok = await act.addPage(visit, { page: page.trim(), found: pasted.entries ?? [], relation: relation.said || "related_to", share: held && share.trim() ? share.trim() : null, fact, quote: quote.trim() ? quote : null, picture: picture.file ? await content(picture.file) : null, confidence: sure },
      (code) => { if (code === "invalid_value") setRefused(true); return code === "invalid_value"; });
    setBusy(false);
    if (ok) close();
  };
  return (
    <Dialog title={t("result.title", { name })} onClose={close} onSubmit={() => { if (ready) void save(); }} actions={
      <>
        <button type="button" className="btn" id="nothing" disabled={something || !goodPage || busy} onClick={() => void save()}>{t("outcome.nothing_found")}</button>
        <span className="grow" />
        <button type="button" className="btn" onClick={close}>{t("cancel")}</button>
        <button type="submit" className="btn main" disabled={!ready}>{t("result.save")}</button>
      </>
    }>
      <Field label={t("result.page", { source: visit.name })} hint={t("result.page_hint")} error={goodPage ? undefined : t("result.page_bad")}>
        <input type="url" name="page" autoComplete="off" spellCheck={false} value={page} onChange={(e) => setPage(e.target.value)} />
      </Field>
      <PastedFields of={pasted} label={t("result.found")} rows={3} />
      <div className="two">
        {pasted.lines.length ? <RelationFields of={relation} hint={`${name}: ${relation.said ? t.named("relation", relation.said) : "…"} …`} /> : null}
        {held ? <Field label={t("relate.share")} hint={t("relate.share_hint")}><input type="text" name="share" autoComplete="off" value={share} onChange={(e) => setShare(e.target.value)} /></Field> : null}
        <Field label={t("details.confidence")}><ConfidenceSelect value={sure} onChange={setSure} /></Field>
      </div>
      <div className="two">
        <Field label={t("result.fact", { name })} hint={t("result.fact_hint")}><input type="text" name="property" autoComplete="off" value={property} onChange={(e) => setProperty(e.target.value)} /></Field>
        <Field label={t("fact.value")}><input type="text" name="value" autoComplete="off" value={value} onChange={(e) => setValue(e.target.value)} /></Field>
      </div>
      <Field label={t("result.quote")} hint={t("result.quote_hint")}><textarea name="quote" rows={2} value={quote} onChange={(e) => setQuote(e.target.value)} /></Field>
      <PictureField of={picture} />
      {refused ? <p className="note warn" role="alert">{t("result.refused")}</p> : null}
    </Dialog>
  );
}
