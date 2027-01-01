import { useEffect, useMemo, useState } from "react";
import type { RevisionRow, SourceEntry, SourceRecord } from "@osint/client";
import * as act from "../app/actions";
import { useT } from "../app/text";
import { Dialog } from "../parts/parts";
import { compare } from "./record";

export function History({ entry, unsaved, close, restored }: { entry: SourceEntry; unsaved: boolean; close: () => void; restored: (e: SourceEntry) => void }) {
  const t = useT();
  const [list, setList] = useState<RevisionRow[]>([]);
  const [chosen, setChosen] = useState(entry.row.revision);
  const [old, setOld] = useState<SourceRecord | null>(null);
  const source = entry.row.id;
  useEffect(() => {
    void act.attempt(async () => setList((await act.call({ op: "source.history", args: { source } })).toSorted((a, b) => b.revision - a.revision)));
  }, [source]);
  useEffect(() => {
    let current = true;
    setOld(null);
    void act.attempt(async () => {
      const r = await act.call({ op: "source.revision", args: { source, revision: chosen } });
      if (current) setOld(r);
    });
    return () => { current = false; };
  }, [source, chosen]);
  const newest = chosen === entry.row.revision;
  const differences = useMemo(() => (old ? compare(old, entry.record) : []), [old, entry]);
  const back = async () => {
    const ok = await act.attempt(async () => {
      restored(await act.call({ op: "source.rollback", args: { source, revision: chosen } }));
      await act.loadSources();
      act.say("say.rolled_back");
    });
    if (ok) close();
  };
  return (
    <Dialog wide title={t("history.title", { name: entry.row.name })} onClose={close} onSubmit={() => { if (!newest) void back(); }} actions={
      <>
        <button type="button" className="btn" onClick={close}>{t("close")}</button>
        <button type="submit" className="btn main" disabled={newest}>{t("history.back")}</button>
      </>
    }>
      {unsaved ? <p className="note warn">{t("history.unsaved")}</p> : null}
      <div className="revs">
        <div className="opts" role="radiogroup" aria-label={t("edit.history")}>
          {list.map((r) => (
            <label className="opt" key={r.revision}>
              <input type="radio" name="revision" checked={r.revision === chosen} onChange={() => setChosen(r.revision)} />
              <span>{t.moment(r.saved_at)}<br /><small className="muted">{r.revision === entry.row.revision ? t("history.now") : r.name}</small></span>
            </label>
          ))}
        </div>
        <div aria-live="polite">
          {newest ? <p className="muted">{t(list.length > 1 ? "history.choose" : "history.only")}</p> : old && !differences.length ? <p>{t("history.same")}</p> : (
            <table className="plain">
              <thead><tr><th>{t("history.field")}</th><th>{t("history.then")}</th><th>{t("history.newest")}</th></tr></thead>
              <tbody>{differences.map((d) => <tr key={d.field}><td className="mono">{d.field}</td><td className="mono">{d.before ?? "–"}</td><td className="mono">{d.after ?? "–"}</td></tr>)}</tbody>
            </table>
          )}
        </div>
      </div>
    </Dialog>
  );
}
