import { useEffect, useMemo, useState } from "react";
import type { RevisionRow, SourceEntry, SourceRecord } from "@osint/client";
import * as act from "../app/actions";
import { useT } from "../app/text";
import { Dialog } from "../parts/parts";
import { compare, type Difference } from "./record";

export function History({ entry, unsaved, close, restored }: { entry: SourceEntry; unsaved: boolean; close: () => void; restored: (e: SourceEntry) => void }) {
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
  const rows = list.map((r) => ({ revision: r.revision, at: r.saved_at, name: r.name }));
  return <Versions name={entry.row.name} rows={rows} unsaved={unsaved} chosen={chosen} choose={setChosen} differences={newest || !old ? null : differences} back={() => void back()} close={close} />;
}

/** Dialog with all versions, newest first. `differences` is `null` while loading or for the newest one. */
export function Versions({ name, rows, unsaved, chosen, choose, differences, back, close }: {
  name: string; rows: { revision: number; at: number | null; name: string }[]; unsaved: boolean; chosen: number; choose: (revision: number) => void;
  differences: Difference[] | null; back: () => void; close: () => void;
}) {
  const t = useT();
  const newest = !rows.length || chosen === rows[0]?.revision;
  return (
    <Dialog wide title={t("history.title", { name })} onClose={close} onSubmit={() => { if (!newest) back(); }} actions={
      <>
        <button type="button" className="btn" onClick={close}>{t("close")}</button>
        <button type="submit" className="btn main" disabled={newest}>{t("history.back")}</button>
      </>
    }>
      {unsaved ? <p className="note warn">{t("history.unsaved")}</p> : null}
      <div className="revs">
        <div className="opts" role="radiogroup" aria-label={t("edit.history")}>
          {rows.map((r, i) => (
            <label className="opt" key={r.revision}>
              <input type="radio" name="revision" checked={r.revision === chosen} onChange={() => choose(r.revision)} />
              <span>{r.at === null ? t("history.no_time") : t.moment(r.at)}<br /><small className="muted">{i ? r.name : t("history.now")}</small></span>
            </label>
          ))}
        </div>
        <div aria-live="polite">
          {newest ? <p className="muted">{t(rows.length > 1 ? "history.choose" : "history.only")}</p> : differences && !differences.length ? <p>{t("history.same")}</p> : (
            <table className="plain">
              <thead><tr><th>{t("history.field")}</th><th>{t("history.then")}</th><th>{t("history.newest")}</th></tr></thead>
              <tbody>{differences?.map((d) => <tr key={d.field}><td className="mono">{d.field}</td><td className="mono">{d.before ?? "–"}</td><td className="mono">{d.after ?? "–"}</td></tr>)}</tbody>
            </table>
          )}
        </div>
      </div>
    </Dialog>
  );
}
