// Page captures: create, list, view.
import { useEffect, useState } from "react";
import type { CaptureContent, CaptureRow, ErrorCode } from "@osint/client";
import * as act from "../app/actions";
import { type Ask, set, useApp } from "../app/state";
import { useT } from "../app/text";
import { Dialog, Field } from "../parts/parts";
import { download } from "../sources/do";
import { isWebPage } from "./Pages";

const close = () => set({ ask: null });
/** Same limits as in the engine. */
const LARGEST = 20 * 1024 * 1024;
const FORMATS = ["image/png", "image/jpeg"];

/** Image from the clipboard or a file. */
export function usePicture() {
  const [file, setFile] = useState<File | null>(null);
  const [url, setUrl] = useState("");
  const [wrong, setWrong] = useState<"capture.bad_picture" | "capture.large_picture" | null>(null);
  useEffect(() => {
    if (!file) return setUrl("");
    const made = URL.createObjectURL(file);
    setUrl(made);
    return () => URL.revokeObjectURL(made);
  }, [file]);
  const take = (f: File) => {
    const bad = !FORMATS.includes(f.type) ? "capture.bad_picture" : f.size > LARGEST ? "capture.large_picture" : null;
    setWrong(bad);
    if (!bad) setFile(f);
  };
  useEffect(() => {
    const paste = (e: ClipboardEvent) => {
      // Spreadsheets put text and an image on the clipboard. Prefer the text here.
      if (e.clipboardData?.types.includes("text/plain")) return;
      const picture = [...(e.clipboardData?.files ?? [])].find((f) => f.type.startsWith("image/"));
      if (!picture) return;
      e.preventDefault();
      take(picture);
    };
    addEventListener("paste", paste);
    return () => removeEventListener("paste", paste);
  }, []);
  return { file, url, wrong, take, drop: () => { setFile(null); setWrong(null); } };
}

export function PictureField({ of: p }: { of: ReturnType<typeof usePicture> }) {
  const t = useT();
  return p.file && p.url ? (
    <div className="f">
      <span>{t("capture.picture")}</span>
      <img className="seen small-seen" src={p.url} alt={t("capture.picture")} />
      <div><button type="button" className="btn" onClick={p.drop}>{t("capture.drop_picture")}</button></div>
    </div>
  ) : (
    <Field label={t("capture.picture")} hint={t("capture.picture_hint")} error={p.wrong ? t(p.wrong) : undefined}>
      <input type="file" name="picture" accept={FORMATS.join(",")} onChange={(e) => { const f = e.target.files?.[0]; if (f) p.take(f); }} />
    </Field>
  );
}

/** Capture of a page that is open in the browser. The app doesn't load it. */
export function AddCapture({ id }: Extract<Ask, { is: "capture" }>) {
  const t = useT();
  const name = useApp((s) => s.entities.get(id)?.display ?? "");
  const opened = useApp((s) => s.visits.find((v) => v.entity === id)?.page ?? "");
  const [page, setPage] = useState(opened);
  const [title, setTitle] = useState("");
  const [text, setText] = useState("");
  const [busy, setBusy] = useState(false);
  const [code, setCode] = useState<ErrorCode | "unavailable" | null>(null);
  const picture = usePicture();
  const ready = isWebPage(page) && (picture.file !== null || text.trim() !== "") && !busy;
  const save = async () => {
    if (!ready) return;
    setBusy(true);
    setCode(null);
    const ok = await act.addCapture(id, { page: page.trim(), title, text: text.trim() ? text : null, file: picture.file },
      (c) => { setCode(c); return c === "invalid_value" || c === "too_large"; });
    setBusy(false);
    if (ok) close();
  };
  return (
    <Dialog title={t("capture.new", { name })} onClose={close} onSubmit={() => void save()} actions={
      <>
        <button type="button" className="btn" onClick={close}>{t("cancel")}</button>
        <button type="submit" className="btn main" disabled={!ready}>{t("capture.save")}</button>
      </>
    }>
      <p>{t("capture.about")}</p>
      <Field label={t("capture.page")} error={page && !isWebPage(page) ? t("result.page_bad") : undefined}>
        <input type="url" name="page" autoFocus autoComplete="off" spellCheck={false} value={page} onChange={(e) => setPage(e.target.value)} />
      </Field>
      <Field label={t("capture.name")}><input type="text" name="title" autoComplete="off" maxLength={1000} value={title} onChange={(e) => setTitle(e.target.value)} /></Field>
      <PictureField of={picture} />
      <Field label={t("capture.text")} hint={t("capture.text_hint")}><textarea name="text" rows={4} value={text} onChange={(e) => setText(e.target.value)} /></Field>
      {code ? <p className="note warn" role="alert">{t(code === "invalid_value" ? "capture.refused" : `error.${code}`)}</p> : null}
    </Dialog>
  );
}

export function Captures({ id, list, readOnly }: { id: number; list: CaptureRow[]; readOnly: boolean }) {
  const t = useT();
  const [limit, setLimit] = useState(10);
  if (readOnly && !list.length) return null;
  return (
    <section className="fact" id="captures">
      <h3>{t("capture.title")}</h3>
      {list.slice(0, limit).map((c) => (
        <div className="lrow" key={c.id}>
          <button type="button" className="grow clip" onClick={() => set({ ask: { is: "seen", capture: c.id } })}>{c.title || c.page.replace(/^https?:\/\//, "")}</button>
          <span className="small muted">{t.day(c.at)}</span>
        </div>
      ))}
      {list.length > limit ? <button type="button" className="btn" onClick={() => setLimit(limit + 100)}>{t("more", { count: list.length - limit })}</button> : null}
      {readOnly ? null : <button type="button" className="btn" id="capture-add" onClick={() => set({ ask: { is: "capture", id } })}>{t("capture.add")}</button>}
    </section>
  );
}

const bytes = (base64: string) => Uint8Array.from(atob(base64), (c) => c.charCodeAt(0));

/** Untrusted content: only the image and plain text are rendered. */
export function ShowCapture({ capture }: Extract<Ask, { is: "seen" }>) {
  const t = useT();
  const readOnly = useApp((s) => s.info?.read_only ?? true);
  const [c, setC] = useState<CaptureContent | null>(null);
  useEffect(() => {
    let current = true;
    void act.attempt(async () => {
      const found = await act.call({ op: "capture.get", args: { capture } });
      if (current) setC(found);
    }).then((ok) => { if (!ok && current) close(); });
    return () => { current = false; };
  }, [capture]);
  if (!c) return null;
  const { row, picture } = c;
  const type = picture ? `image/${picture.format}` : "";
  const file = `${URL.parse(row.page)?.hostname ?? "page"} ${new Date(row.at).toISOString().slice(0, 10)}`;
  const remove = async () => { if (await act.deleteCapture(row.id)) close(); };
  return (
    <Dialog wide title={row.title || t("capture.one")} onClose={close} onSubmit={close} actions={
      <>
        {readOnly ? null : <button type="button" className="btn" id="capture-delete" onClick={() => void remove()}>{t("delete")}</button>}
        <span className="grow" />
        {picture ? <button type="button" className="btn" onClick={() => download(`${file}.${picture.format === "png" ? "png" : "jpg"}`, new Blob([bytes(picture.data)]), type)}>{t("capture.save_picture")}</button> : null}
        <button type="button" className="btn" onClick={() => download(`${file}.txt`, c.proof, "text/plain")}>{t("capture.save_proof")}</button>
        <button type="submit" className="btn main" autoFocus>{t("close")}</button>
      </>
    }>
      <p className={c.unchanged ? "note" : "note bad"} id="capture-state" role={c.unchanged ? undefined : "alert"}>{t(c.unchanged ? "capture.unchanged" : "capture.altered")}</p>
      <dl>
        <dt>{t("capture.page")}</dt><dd className="mono wrap">{row.page}</dd>
        <dt>{t("capture.saved")}</dt><dd>{t.moment(row.at)}, {t(`capture.way.${row.way}`)}</dd>
        <dt>SHA-256</dt><dd className="mono wrap">{row.hash}</dd>
      </dl>
      {row.has_picture ? (
        picture ? <div className="scroll-seen" tabIndex={0} role="group" aria-label={t("capture.picture")}><img className="seen" src={`data:${type};base64,${picture.data}`} width={picture.width} height={picture.height} alt={t("capture.picture_of", { page: row.page })} /></div>
          : <p className="note warn">{t("capture.no_picture")}</p>
      ) : null}
      {row.has_text ? (c.text === null ? <p className="note warn">{t("capture.no_text")}</p> : <pre className="seen-text" tabIndex={0}>{c.text}</pre>) : null}
      <p className="small muted">{t("capture.meaning")}</p>
    </Dialog>
  );
}
