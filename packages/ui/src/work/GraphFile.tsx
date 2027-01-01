// Graph file import with a preview.
import { useEffect, useRef, useState } from "react";
import type { ErrorCode, GraphFacts } from "@osint/client";
import * as act from "../app/actions";
import { set } from "../app/state";
import { type T, useT } from "../app/text";
import { Dialog, TypeIcon } from "../parts/parts";
import { content, LARGEST } from "./content";
import { TooMany } from "./TooMany";

const close = () => set({ ask: null });
/** File extensions. The content decides. */
export const isGraphFile = (name: string) => /\.(mtgx|mtgl|graphml)$/i.test(name);

/** One of several dropped files. */
export function GraphFile({ file, at, of, more, onNext }: { file: File; at: number; of: number; more: number; onNext: () => void }) {
  const t = useT();
  const [facts, setFacts] = useState<GraphFacts | null>(null);
  const [arranged, setArranged] = useState(true);
  const [code, setCode] = useState<ErrorCode | "unavailable" | null>(file.size > LARGEST ? "too_large" : file.size ? null : "invalid_value");
  const [busy, setBusy] = useState(false);
  const known = (c: ErrorCode | "unavailable") => {
    setCode(c);
    return true;
  };
  const asked = useRef(false);
  useEffect(() => {
    // Only once: the engine keeps just the last file.
    if (asked.current || code) return;
    asked.current = true;
    void content(file).then(
      (data) => act.attempt(async () => setFacts(await act.call({ op: "graph_file.read", args: { name: file.name, data } })), known),
      () => known("storage")
    );
  // oxlint-disable-next-line react-hooks/exhaustive-deps -- one file for the whole life of this part
  }, []);
  const good = facts !== null && facts.trouble === null;
  const go = async () => {
    if (!good || busy) return;
    setBusy(true);
    if (await act.addGraphFile(facts, facts.arranged && arranged, known)) onNext();
    else setBusy(false);
  };
  return (
    <Dialog wide title={facts?.name ?? file.name} onClose={close} onSubmit={() => void go()} actions={
      <>
        {of > 1 ? <span className="muted">{t("files.at", { at: at + 1, of })}</span> : null}
        <span className="grow" />
        <button type="button" className="btn" onClick={close}>{t("cancel")}</button>
        {at + 1 === of ? null : <button type="button" className="btn" onClick={onNext}>{t("files.skip")}</button>}
        {code === "too_large" || code === "invalid_value" || facts?.trouble ? null : <button type="submit" className="btn main" disabled={!good || busy}>{t("files.add")}</button>}
      </>
    }>
      {at === 0 ? <TooMany more={more} /> : null}
      {code ? <p className="err" role="alert">{t(code === "too_large" ? "files.too_large" : code === "invalid_value" ? "files.empty" : `error.${code}`)}</p> : null}
      {facts?.trouble ? <Trouble t={t} why={facts.trouble} /> : null}
      {good ? <Outlook t={t} facts={facts} /> : null}
      {good && facts.arranged ? <label className="check"><input type="checkbox" name="graph-arranged" checked={arranged} onChange={(e) => setArranged(e.target.checked)} /> {t("graph_in.arranged")}</label> : null}
      {good ? <p className="note">{t("graph_in.claims")}</p> : null}
      {facts || code ? null : <p role="status">{t("files.reading")}</p>}
    </Dialog>
  );
}

function Trouble({ t, why }: { t: T; why: NonNullable<GraphFacts["trouble"]> }) {
  return (
    <div id="graph-trouble">
      <p className="note warn" role="alert">{t(`graph_in.trouble.${why}`)}</p>
      {why === "index" || why === "not_maltego" ? (
        <>
          <p>{t("graph_in.how")}</p>
          <ol className="steps">{([1, 2, 3] as const).map((n) => <li key={n}>{t(`graph_in.step${n}`)}</li>)}</ol>
        </>
      ) : null}
    </div>
  );
}

/** Summary of what will be imported, skipped or changed. */
function Outlook({ t, facts }: { t: T; facts: GraphFacts }) {
  return (
    <section id="graph-facts">
      <h3>{t("table_in.gives")}</h3>
      <div className="row">
        {Object.entries(facts.entities).map(([type, count]) => <span className="tag" key={type}><TypeIcon type={type} />{t.named("type", type)} ×{t.number(count ?? 0)}</span>)}
        <span>{t("many.links", { count: facts.links })}</span>
        {facts.notes ? <span>{t("graph_in.notes", { count: facts.notes })}</span> : null}
      </div>
      {facts.partly ? <p className="note warn">{t("graph_in.partly")}</p> : null}
      {facts.empty ? <p>{t("graph_in.empty", { count: facts.empty })}</p> : null}
      {facts.lost_links ? <p>{t("graph_in.lost", { count: facts.lost_links })}</p> : null}
      {facts.misfits ? (
        <details className="badrows" open={facts.misfits <= 5}>
          <summary>{t("graph_in.misfits", { count: facts.misfits })}</summary>
          <table className="plain">
            <thead><tr><th scope="col">{t("graph_in.value")}</th><th scope="col">{t("graph_in.said")}</th><th scope="col">{t("graph_in.becomes")}</th></tr></thead>
            <tbody>{facts.misfit_rows.map((m, i) => <tr key={i}><td className="mono">{m.value}</td><td>{m.said}</td><td>{t.named("type", m.becomes)}</td></tr>)}</tbody>
          </table>
          {facts.misfits > facts.misfit_rows.length ? <p className="muted">{t("table_in.more", { count: facts.misfits - facts.misfit_rows.length })}</p> : null}
        </details>
      ) : null}
    </section>
  );
}
