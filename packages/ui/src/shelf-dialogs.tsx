// History, export and import of recipes and rules.
import { ApiFailure } from "@osint/client";
import { type ReactNode, useEffect, useMemo, useState } from "react";
import * as act from "./app/actions";
import { useT } from "./app/text";
import { Dialog } from "./parts/parts";
import type { Named, Row, Shelf, Version } from "./shelf";
import { Export, Yaml } from "./sources/Exchange";
import { Versions } from "./sources/History";
import { differences, documents, nameIn, sameName, textIn } from "./sources/record";

function toggled<K>(all: ReadonlySet<K>, key: K): ReadonlySet<K> {
  const next = new Set(all);
  if (!next.delete(key)) next.add(key);
  return next;
}

export function ShelfHistory<T extends Named>({ of, row, unsaved, restored, close }: { of: Shelf<T>; row: Row<T>; unsaved: boolean; restored: (row: Row<T>) => void; close: () => void }) {
  const t = useT();
  const [all, setAll] = useState<Version<T>[]>([]);
  const [chosen, setChosen] = useState(row.revision);
  useEffect(() => { void act.attempt(async () => setAll(await of.history(row.id))); }, [of, row.id]);
  const old = all.find((v) => v.revision === chosen);
  const changed = useMemo(() => (old && old.revision !== row.revision ? differences(old.item, row.item) : null), [old, row]);
  const back = () => act.attempt(async () => {
    if (!old) return;
    const next = await of.update(row, old.item);
    await of.load();
    act.say("say.rolled_back");
    close();
    restored(next);
  });
  const rows = all.map((v) => ({ revision: v.revision, at: v.saved_at, name: textIn(v.item.name, t.lang) }));
  return <Versions name={textIn(row.item.name, t.lang)} rows={rows} unsaved={unsaved} chosen={chosen} choose={setChosen} differences={changed} back={() => void back()} close={close} />;
}

export function ShelfExport<T extends Named>({ of, close }: { of: Shelf<T>; close: () => void }) {
  const t = useT();
  const [rows] = useState(of.rows);
  const [texts, setTexts] = useState<string[]>([]);
  const [left, setLeft] = useState<ReadonlySet<string>>(new Set());
  useEffect(() => { void act.attempt(async () => setTexts(await Promise.all(rows.map((r) => of.yaml(r.item))))); }, [of, rows]);
  const text = texts.filter((_, i) => !left.has(rows[i]?.id ?? "")).map((x) => `${x.trimEnd()}\n`).join("---\n");
  return (
    <Export text={text} title={of.words.export} file={`${of.list}.yaml`} close={close}>
      <div className="chks">
        {rows.map((r) => (
          <label className="chk" key={r.id}>
            <input type="checkbox" name="export" checked={!left.has(r.id)} onChange={() => setLeft((l) => toggled(l, r.id))} />
            {textIn(r.item.name, t.lang)}
          </label>
        ))}
      </div>
    </Export>
  );
}

type Found<T> = { name: string; item: T | null; failure: ApiFailure | null; twin: boolean };

export function ShelfImport<T extends Named>({ of, columns, cells, done, close }: { of: Shelf<T>; columns: ReactNode; cells: (item: T) => ReactNode; done: () => void; close: () => void }) {
  const t = useT();
  const [text, setText] = useState("");
  const [busy, setBusy] = useState(false);
  const [empty, setEmpty] = useState(false);
  const [found, setFound] = useState<Found<T>[] | null>(null);
  const [picked, setPicked] = useState<ReadonlySet<number>>(new Set());
  const during = async (what: () => Promise<void>) => {
    if (busy) return;
    setBusy(true);
    await act.attempt(what);
    setBusy(false);
  };
  const look = () => during(async () => {
    const all: Found<T>[] = [];
    for (const part of documents(text)) {
      try {
        const item = await of.parse(part);
        const twin = [...of.rows(), ...all].some((x) => x.item && sameName(x.item.name, item.name));
        all.push({ name: textIn(item.name, t.lang), item, failure: null, twin });
      } catch (e) {
        if (!(e instanceof ApiFailure)) throw e;
        all.push({ name: nameIn(part) ?? `#${all.length + 1}`, item: null, failure: e, twin: false });
      }
    }
    setEmpty(!all.length);
    if (!all.length) return;
    setPicked(new Set(all.flatMap((f, i) => (f.item && !f.twin ? [i] : []))));
    setFound(all);
  });
  const add = () => during(async () => {
    let count = 0;
    try {
      for (const [i, f] of (found ?? []).entries()) {
        if (!f.item || !picked.has(i)) continue;
        await of.add(f.item);
        count++;
      }
      act.say("shelf.imported", { count });
      close();
    } finally {
      // Successful ones must not be added again on a retry.
      if (count) done();
    }
  });
  if (!found) {
    return (
      <Dialog wide title={t(of.words.import)} onClose={close} onSubmit={() => void look()} actions={
        <>
          <button type="button" className="btn" onClick={close}>{t("cancel")}</button>
          <button type="submit" className="btn main" disabled={!text.trim() || busy}>{t("shelf.look")}</button>
        </>
      }>
        <p>{t("shelf.import_text")}</p>
        <Yaml text={text} change={(next) => { setEmpty(false); setText(next); }} />
        {empty ? <p className="err" role="alert">{t("import.empty")}</p> : null}
      </Dialog>
    );
  }
  return (
    <Dialog wide title={t(of.words.import)} onClose={close} onSubmit={() => void add()} actions={
      <>
        <button type="button" className="btn" onClick={() => setFound(null)}>{t("shelf.again")}</button>
        <button type="submit" className="btn main" disabled={!picked.size || busy}>{t("shelf.add", { count: picked.size })}</button>
      </>
    }>
      <table className="plain">
        <thead><tr><th /><th>{t("edit.name")}</th>{columns}</tr></thead>
        <tbody>
          {found.map((f, i) => (
            <tr key={i}>
              <td><label className="hit"><input type="checkbox" name="import-pick" aria-label={t("shelf.pick", { name: f.name })} disabled={!f.item} checked={picked.has(i)} onChange={() => setPicked((p) => toggled(p, i))} /></label></td>
              <td>
                <b>{f.name}</b>
                {f.item ? <div className="small muted">{textIn(f.item.description, t.lang)}</div> : null}
                {f.twin ? <div className="small"><span className="tag warn">{t("shelf.twin")}</span> {t("shelf.twin_text")}</div> : null}
              </td>
              {f.item ? cells(f.item) : <td colSpan={2} className="err">{f.failure?.flaws.length ? f.failure.flaws.map((x) => <div key={x.field + x.flaw}><span className="mono">{x.field}</span> {t(`flaw.${x.flaw}`)}</div>) : t(`error.${f.failure?.code ?? "flawed"}`)}</td>}
            </tr>
          ))}
        </tbody>
      </table>
    </Dialog>
  );
}
