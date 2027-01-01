// YAML import and export of sources.
import { useState } from "react";
import * as act from "../app/actions";
import { useT } from "../app/text";
import { Dialog, Field } from "../parts/parts";
import { download, type Imported, take } from "./do";

export function Import({ close }: { close: () => void }) {
  const t = useT();
  const [text, setText] = useState("");
  const [busy, setBusy] = useState(false);
  const [done, setDone] = useState<Imported[] | null>(null);
  const go = async () => {
    if (!text.trim() || busy) return;
    setBusy(true);
    await act.attempt(async () => setDone(await take(text)));
    setBusy(false);
  };
  if (done) {
    const good = done.filter((d) => d.id);
    return (
      <Dialog wide title={t("import.done", { count: good.length })} onClose={close} onSubmit={close} actions={<button type="submit" className="btn main" autoFocus>{t("close")}</button>}>
        {good.length ? <p>{t("import.off")}</p> : null}
        <table className="plain">
          <thead><tr><th>{t("ask.source")}</th><th>{t("run.contacts")}</th><th>{t("run.keys")}</th></tr></thead>
          <tbody>
            {done.map((d, i) => (
              <tr key={i}>
                <td>{d.id ? <button type="button" className="quiet" onClick={() => { close(); act.go("sources", d.id); }}>{d.name}</button> : d.name}</td>
                {d.failure
                  ? <td colSpan={2} className="err">{t(`error.${d.failure.code}`)} {d.failure.flaws.map((f) => <div key={f.field + f.flaw}><span className="mono">{f.field}</span> {t(`flaw.${f.flaw}`)}</div>)}</td>
                  : <><td className="mono">{d.hosts.join(", ") || "–"}</td><td>{d.credential ?? "–"}</td></>}
              </tr>
            ))}
          </tbody>
        </table>
      </Dialog>
    );
  }
  return (
    <Dialog wide title={t("import.title")} onClose={close} onSubmit={() => void go()} actions={
      <>
        <button type="button" className="btn" onClick={close}>{t("cancel")}</button>
        <button type="submit" className="btn main" disabled={!text.trim() || busy}>{t("library.import")}</button>
      </>
    }>
      <p>{t("import.text")}</p>
      <Field label={t("import.file")}>
        <input type="file" accept=".yaml,.yml,.txt" multiple onChange={(e) => {
          const files = [...(e.target.files ?? [])];
          // File size limit.
          if (files.reduce((n, f) => n + f.size, 0) > 20_000_000) return act.say("import.too_large", undefined, { bad: true });
          void Promise.all(files.map((f) => f.text())).then((all) => setText(all.join("\n---\n")));
        }} />
      </Field>
      <Field label={t("import.paste")}><textarea className="mono" name="import" rows={12} spellCheck={false} value={text} onChange={(e) => setText(e.target.value)} /></Field>
    </Dialog>
  );
}

export function Export({ text, close }: { text: string; close: () => void }) {
  const t = useT();
  return (
    <Dialog wide title={t("export.title")} onClose={close} actions={
      <>
        <button type="button" className="btn" onClick={() => download("sources.yaml", text)}>{t("export.file")}</button>
        <button type="button" className="btn" onClick={() => void navigator.clipboard.writeText(text).then(() => act.say("say.copied"))}>{t("menu.copy")}</button>
        <button type="button" className="btn main" autoFocus onClick={close}>{t("close")}</button>
      </>
    }>
      <p>{t("export.text")}</p>
      <textarea className="mono" aria-label="YAML" rows={16} readOnly value={text} />
    </Dialog>
  );
}
