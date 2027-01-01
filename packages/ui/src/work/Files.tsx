// File metadata dialog and drag and drop.
import { useEffect, useRef, useState } from "react";
import type { ErrorCode, FileFact, FileFacts } from "@osint/client";
import * as act from "../app/actions";
import { type Ask, get, set, useApp } from "../app/state";
import { type T, useT } from "../app/text";
import { Dialog, Field, TypeIcon } from "../parts/parts";
import { content, LARGEST, MOST } from "./content";
import { TooMany } from "./TooMany";
import { GraphFile, isGraphFile } from "./GraphFile";

const close = () => set({ ask: null });

/** Needs a writable case and no open dialog. */
const ready = () => {
  const s = get();
  return s.info !== null && !s.info.read_only && !s.loading && !s.ask && !s.commands;
};
export const askFiles = (files: File[]) => set({ page: "case", ask: { is: "files", files: files.slice(0, MOST), more: Math.max(0, files.length - MOST) } });

const holdsFiles = (e: DragEvent) => e.dataTransfer?.types.includes("Files") === true;
/** File inputs handle drops themselves. */
const isField = (e: DragEvent) => e.target instanceof HTMLInputElement && e.target.type === "file";

/** Window-wide drop target. Without it the webview would navigate to the file. */
export function DropFiles() {
  const t = useT();
  const [over, setOver] = useState<"yes" | "no" | null>(null);
  useEffect(() => {
    let timer = 0;
    const move = (e: DragEvent) => {
      if (!holdsFiles(e) || isField(e)) return;
      e.preventDefault();
      const yes = ready();
      if (e.dataTransfer) e.dataTransfer.dropEffect = yes ? "copy" : "none";
      setOver(yes ? "yes" : "no");
      // `dragover` fires repeatedly, while `dragleave` is unreliable, so use a timeout.
      clearTimeout(timer);
      timer = window.setTimeout(() => setOver(null), 400);
    };
    const drop = (e: DragEvent) => {
      if (!holdsFiles(e) || isField(e)) return;
      e.preventDefault();
      clearTimeout(timer);
      setOver(null);
      // Folders have neither size nor type.
      const files = [...(e.dataTransfer?.items ?? [])].filter((i) => i.kind === "file" && !i.webkitGetAsEntry()?.isDirectory).flatMap((i) => i.getAsFile() ?? []);
      if (!ready()) return;
      if (files.length) askFiles(files);
      else act.say("say.no_folder");
    };
    addEventListener("dragover", move);
    addEventListener("drop", drop);
    return () => {
      clearTimeout(timer);
      removeEventListener("dragover", move);
      removeEventListener("drop", drop);
    };
  }, []);
  const open = useApp((s) => s.info !== null);
  if (!over || (over === "no" && open)) return null;
  return <div id="drop" role="status"><p>{t(over === "yes" ? "files.drop" : "files.drop_no_case")}</p></div>;
}

type Trouble = ErrorCode | "unavailable";

/** Processes files one by one. */
export function ReadFiles({ files: given, more }: Extract<Ask, { is: "files" }>) {
  const [files, setFiles] = useState(given);
  const [at, setAt] = useState(0);
  const file = files[at];
  if (!file) return <Pick onPick={setFiles} />;
  const next = () => (at + 1 < files.length ? setAt(at + 1) : close());
  if (isGraphFile(file.name)) return <GraphFile key={at} file={file} at={at} of={files.length} more={more} onNext={next} />;
  return <One key={at} file={file} at={at} of={files.length} more={more} onNext={next} />;
}

function Pick({ onPick }: { onPick: (files: File[]) => void }) {
  const t = useT();
  return (
    <Dialog title={t("files.title")} onClose={close} actions={<button type="button" className="btn" onClick={close}>{t("cancel")}</button>}>
      <p>{t("files.text")}</p>
      <p>{t("graph_in.text")}</p>
      <Field label={t("files.pick")}>
        <input type="file" name="read-file" multiple autoFocus onChange={(e) => {
          const list = [...(e.target.files ?? [])].slice(0, MOST);
          if (list.length) onPick(list);
        }} />
      </Field>
      <p className="note">{t("files.stays")}</p>
    </Dialog>
  );
}

function One({ file, at, of, more, onNext }: { file: File; at: number; of: number; more: number; onNext: () => void }) {
  const t = useT();
  const [facts, setFacts] = useState<FileFacts | null>(null);
  const [picked, setPicked] = useState<ReadonlySet<number>>(new Set());
  const [code, setCode] = useState<Trouble | null>(file.size > LARGEST ? "too_large" : file.size ? null : "invalid_value");
  const [busy, setBusy] = useState(false);
  const known = (c: Trouble) => {
    setCode(c);
    return true;
  };
  const asked = useRef(false);
  useEffect(() => {
    // Only once: the engine keeps just the last file.
    if (asked.current || code) return;
    asked.current = true;
    void content(file).then(
      (data) => act.attempt(async () => {
        const read = await act.call({ op: "file.read", args: { name: file.name, data } });
        setFacts(read);
        setPicked(new Set(read.details.flatMap((d, i) => (d.usual ? [i] : []))));
      }, known),
      () => known("storage")
    );
  // oxlint-disable-next-line react-hooks/exhaustive-deps -- one file for the whole life of this part
  }, []);
  const go = async () => {
    if (!facts || busy) return;
    setBusy(true);
    if (await act.addFile(facts, [...picked], known)) onNext();
    else setBusy(false);
  };
  const toggle = (i: number) => {
    const next = new Set(picked);
    if (!next.delete(i)) next.add(i);
    setPicked(next);
  };
  const last = at + 1 === of;
  return (
    <Dialog wide title={facts?.name ?? file.name} onClose={close} onSubmit={() => void go()} actions={
      <>
        {of > 1 ? <span className="muted">{t("files.at", { at: at + 1, of })}</span> : null}
        <span className="grow" />
        <button type="button" className="btn" onClick={close}>{t("cancel")}</button>
        {last ? null : <button type="button" className="btn" onClick={onNext}>{t("files.skip")}</button>}
        {code === "too_large" || code === "invalid_value" ? null : <button type="submit" className="btn main" disabled={!facts || busy}>{t("files.add")}</button>}
      </>
    }>
      {at === 0 ? <TooMany more={more} /> : null}
      {code ? <p className="err" role="alert">{t(code === "too_large" ? "files.too_large" : code === "invalid_value" ? "files.empty" : `error.${code}`)}</p> : null}
      {facts ? <Facts facts={facts} picked={picked} onToggle={toggle} onAll={(all) => setPicked(new Set(all ? facts.details.keys() : []))} /> : code ? null : <p role="status">{t("files.reading")}</p>}
    </Dialog>
  );
}

function Facts({ facts, picked, onToggle, onAll }: { facts: FileFacts; picked: ReadonlySet<number>; onToggle: (i: number) => void; onAll: (all: boolean) => void }) {
  const t = useT();
  const { details, parts, notes } = facts;
  const known = facts.media && `media.${facts.media}`;
  return (
    <div id="facts">
      <p className="muted">{known ? t.named("media", facts.media ?? "") : t("files.unknown")}, {size(t, facts.size)}</p>
      {notes.map((n) => <p className="note warn" key={n}>{t(`files.note.${n}`)}</p>)}
      {details.length ? (
        <>
          <p>{t("files.choose")}</p>
          <Group list={details} part={null} picked={picked} onToggle={onToggle} />
          {parts.map((p, i) => (
            <section key={i}>
              <h3 className="clip">{t("files.inside", { name: p.name })}</h3>
              <Group list={details} part={i} picked={picked} onToggle={onToggle} />
            </section>
          ))}
          <p className="row">
            <button type="button" className="btn" onClick={() => onAll(true)}>{t("files.all")}</button>
            <button type="button" className="btn" onClick={() => onAll(false)}>{t("files.none")}</button>
          </p>
          {details.some((d) => d.no_zone) ? <p className="small muted">{t("files.no_zone")}</p> : null}
          <p className="note">{t("files.claims")}</p>
        </>
      ) : <p className="note" id="no-facts">{t(notes.length ? "files.nothing" : "files.normal")}</p>}
      <p className="small muted wrap">{t("files.hash", { hash: facts.sha256 })}</p>
    </div>
  );
}

function Group({ list, part, picked, onToggle }: { list: FileFact[]; part: number | null; picked: ReadonlySet<number>; onToggle: (i: number) => void }) {
  const t = useT();
  return (
    <div className="factlist">
      {list.map((f, i) => (f.part === part ? (
        <label className="opt" key={i}>
          <input type="checkbox" name="fact" checked={picked.has(i)} onChange={() => onToggle(i)} />
          <span className="what">{t(`detail.${f.detail}`)}</span>
          <span className="says">{f.value}{f.no_zone ? "*" : ""}</span>
          <span className="small muted from">{f.becomes ? <><TypeIcon type={f.becomes} /> {t.named("type", f.becomes)}, </> : null}{t(`block.${f.block}`)}</span>
        </label>
      ) : null))}
    </div>
  );
}

const size = (t: T, n: number) =>
  n < 1000 ? t("files.bytes", { count: n }) : n < 1e6 ? t("files.kb", { size: t.number(Math.round(n / 1000)) }) : t("files.mb", { size: t.number(Math.round(n / 1e5) / 10) });
