// Shared list and editor pages for recipes and rules.
import type { Flaw, LocalText } from "@osint/client";
import { ApiFailure } from "@osint/client";
import { type KeyboardEvent, type ReactNode, useCallback, useEffect, useMemo, useState } from "react";
import * as act from "./app/actions";
import { type Page, set, useApp } from "./app/state";
import { useT } from "./app/text";
import type { Key } from "./i18n";
import { Icon } from "./parts/parts";
import { type Form, FormProvider } from "./sources/form";
import { textIn } from "./sources/record";
import { ShelfExport, ShelfHistory, ShelfImport } from "./shelf-dialogs";

export type Row<T> = { id: string; revision: number; item: T };
export type Version<T> = { revision: number; saved_at: number | null; item: T };
type Words = Record<"title" | "text" | "none" | "create" | "new" | "defaults" | "back" | "deleted" | "saved" | "had_defaults" | "no_defaults" | "trash" | "purge" | "import" | "export", Key>;

export type Shelf<T> = {
  page: Page;
  list: string;
  one: string;
  words: Words;
  rows: () => Row<T>[];
  load: () => Promise<unknown>;
  add: (item: T) => Promise<{ id: string }>;
  update: (row: Row<T>, item: T) => Promise<Row<T>>;
  drop: (id: string, gone: boolean) => Promise<unknown>;
  defaults: () => Promise<number>;
  trash: () => Promise<Row<T>[]>;
  purge: (id: string) => Promise<unknown>;
  history: (id: string) => Promise<Version<T>[]>;
  yaml: (item: T) => Promise<string>;
  /** Checks a record from outside without saving it. */
  parse: (text: string) => Promise<T>;
  blank: () => T;
};
export type Named = { name: LocalText; description: LocalText };

export function ShelfPage<T extends Named>({ of, columns, cells, children }: { of: Shelf<T>; columns: ReactNode; cells: (item: T) => ReactNode; children: (item: T, change: (next: T) => void) => ReactNode }) {
  const editing = useApp((s) => s.editing);
  return editing === null ? <List of={of} columns={columns} cells={cells} /> : <Open key={editing} of={of} id={editing}>{children}</Open>;
}

function List<T extends Named>({ of, columns, cells }: { of: Shelf<T>; columns: ReactNode; cells: (item: T) => ReactNode }) {
  const t = useT();
  const { words, page, load } = of;
  const rows = of.rows();
  const [deleted, setDeleted] = useState<Row<T>[]>([]);
  const [inTrash, setInTrash] = useState(false);
  const [box, setBox] = useState<"import" | "export" | null>(null);
  const refresh = useCallback(() => act.attempt(async () => {
    await load();
    setDeleted(await of.trash());
  }), [load, of]);
  useEffect(() => { void refresh(); }, [refresh]);
  const change = async (what: () => Promise<unknown>) => {
    act.forget();
    const ok = await act.attempt(what);
    await refresh();
    return ok;
  };
  const restore = async ({ id, item }: Row<T>) => {
    if (await change(() => of.drop(id, false))) act.say(words.back, { name: textIn(item.name, t.lang) });
  };
  const purge = (gone: Row<T>[]) => set({
    ask: {
      is: "confirm", title: words.purge, text: "shelf.purge_text", yes: "purge.yes", values: { count: gone.length }, danger: true,
      run: () => change(async () => { for (const r of gone) await of.purge(r.id); })
    }
  });
  const remove = async (row: Row<T>) => {
    const { id, item } = row;
    const undo = () => restore(row);
    if (await change(() => of.drop(id, true))) act.say(words.deleted, { name: textIn(item.name, t.lang) }, { undo });
  };
  const duplicate = ({ item }: Row<T>) => act.attempt(async () => {
    const { id } = await of.add({ ...item, name: t("library.copy_of", { name: textIn(item.name, t.lang) }) });
    await load();
    act.go(page, id);
  });
  const defaults = () => change(async () => {
    const count = await of.defaults();
    act.say(count ? words.had_defaults : words.no_defaults, { count });
  });
  const shown = inTrash ? deleted : rows;
  const button = (r: Row<T>, label: Key, run: () => unknown, danger = false) => (
    <button type="button" className={danger ? "btn danger" : "btn"} aria-label={`${t(label)}: ${textIn(r.item.name, t.lang)}`} onClick={() => void run()}>{t(label)}</button>
  );
  return (
    <div className="pg">
      <main id={of.list}>
        {inTrash ? (
          <div className="head">
            <button type="button" className="quiet" onClick={() => setInTrash(false)}><Icon name="back" /> {t(words.title)}</button>
            <h1>{t(words.trash)}</h1>
            <button type="button" className="btn danger" disabled={!deleted.length} onClick={() => purge(deleted)}>{t("library.empty_trash")}</button>
          </div>
        ) : (
          <div className="head">
            <h1>{t(words.title)}</h1>
            <button type="button" className="btn" id="trash" onClick={() => setInTrash(true)}>{t("library.trash")} <span className="num">{t.number(deleted.length)}</span></button>
            <button type="button" className="btn" onClick={() => setBox("import")}>{t("library.import")}</button>
            <button type="button" className="btn" disabled={!rows.length} onClick={() => setBox("export")}>{t("library.export")}</button>
            <button type="button" className="btn" onClick={() => void defaults()}>{t(words.defaults)}</button>
            <button type="button" className="btn main" id={`new-${of.one}`} onClick={() => act.go(page, "")}>{t(words.new)}</button>
          </div>
        )}
        {inTrash ? null : <p className="note">{t(words.text)}</p>}
        {shown.length ? (
          <table className="plain">
            <thead><tr><th>{t("edit.name")}</th>{columns}<th /></tr></thead>
            <tbody>
              {shown.map((r) => (
                <tr key={r.id}>
                  <td><b>{textIn(r.item.name, t.lang)}</b><div className="small muted">{textIn(r.item.description, t.lang)}</div></td>
                  {cells(r.item)}
                  <td>
                    <div className="row end-row">
                      {inTrash ? (
                        <>
                          {button(r, "library.restore", () => restore(r))}
                          {button(r, "purge.yes", () => purge([r]), true)}
                        </>
                      ) : (
                        <>
                          {button(r, "library.edit", () => act.go(page, r.id))}
                          {button(r, "library.duplicate", () => duplicate(r))}
                          {button(r, "delete", () => remove(r), true)}
                        </>
                      )}
                    </div>
                  </td>
                </tr>
              ))}
            </tbody>
          </table>
        ) : <p className="muted">{t(inTrash ? "library.trash_empty" : words.none)}</p>}
      </main>
      {box === "import" ? <ShelfImport of={of} columns={columns} cells={cells} done={() => void refresh()} close={() => setBox(null)} /> : null}
      {box === "export" ? <ShelfExport of={of} close={() => setBox(null)} /> : null}
    </div>
  );
}

/** Reload the record before editing. */
function Open<T extends Named>({ of, id, children }: { of: Shelf<T>; id: string; children: (item: T, change: (next: T) => void) => ReactNode }) {
  const t = useT();
  const [row, setRow] = useState<Row<T> | null>(null);
  useEffect(() => {
    void act.attempt(async () => {
      await of.load();
      const found = of.rows().find((r) => r.id === id);
      if (found) setRow(found);
      else if (id) act.go(of.page);
    });
  // oxlint-disable-next-line react-hooks/exhaustive-deps -- a shelf never changes, only its rows do
  }, [id]);
  return row || !id ? <Editor key={row?.revision} of={of} row={row} restored={setRow}>{children}</Editor> : <p className="pad muted" role="status">{t("edit.opening")}</p>;
}

function Editor<T extends Named>({ of, row, restored, children }: { of: Shelf<T>; row: Row<T> | null; restored: (row: Row<T>) => void; children: (item: T, change: (next: T) => void) => ReactNode }) {
  const t = useT();
  const [base] = useState(() => row?.item ?? of.blank());
  const [item, setItem] = useState(base);
  const [flaws, setFlaws] = useState<Flaw[]>([]);
  const [busy, setBusy] = useState(false);
  const [history, setHistory] = useState(false);
  const [bad, setBad] = useState<ReadonlySet<string>>(new Set());
  const unsaved = bad.size > 0 || JSON.stringify(item) !== JSON.stringify(base);
  useEffect(() => { set({ unsaved }); }, [unsaved]);
  useEffect(() => () => set({ unsaved: false }), []);

  const broken = useCallback((field: string, is: boolean) => setBad((b) => {
    if (b.has(field) === is) return b;
    const next = new Set(b);
    if (is) next.add(field);
    else next.delete(field);
    return next;
  }), []);
  // Reuses the form inputs of the source editor, which address fields by path.
  const form = useMemo(() => ({
    record: item, flaws, broken, found: setFlaws,
    change: (next: (r: T) => T) => { setItem(next); setFlaws([]); }
  }) as unknown as Form, [item, flaws, broken]);

  const save = async () => {
    if (busy) return;
    if (bad.size) return act.say("error.flawed", undefined, { bad: true });
    setBusy(true);
    try {
      await (row ? of.update(row, item) : of.add(item));
      await of.load();
      set({ unsaved: false });
      act.go(of.page);
      act.say(of.words.saved);
    } catch (e) {
      if (e instanceof ApiFailure) setFlaws(e.flaws);
      act.failed(e);
    } finally {
      setBusy(false);
    }
  };
  const keys = (e: KeyboardEvent) => {
    if (!(e.ctrlKey || e.metaKey) || e.code !== "KeyS") return;
    e.preventDefault();
    void save();
  };
  return (
    <FormProvider value={form}>
      <form className="pg" onKeyDown={keys} onSubmit={(e) => { e.preventDefault(); void save(); }}>
        <main id={of.one} className="shelf-item">
          <div className="head">
            <button type="button" className="quiet" onClick={() => act.go(of.page)}><Icon name="back" /> {t(of.words.title)}</button>
            <h1>{textIn(item.name, t.lang) || t(of.words.new)}</h1>
            {unsaved ? <span className="tag warn">{t("edit.unsaved")}</span> : null}
            {row ? <button type="button" className="btn" onClick={() => setHistory(true)}>{t("edit.history")}</button> : null}
            <button type="submit" className="btn main" id="save" title={t("tool.keys", { keys: "Ctrl S" })} disabled={busy || (!unsaved && !!row)}>{t(row ? "edit.save" : of.words.create)}</button>
          </div>
          {children(item, (next) => { setItem(next); setFlaws([]); })}
        </main>
      </form>
      {row && history ? <ShelfHistory of={of} row={row} unsaved={unsaved} restored={restored} close={() => setHistory(false)} /> : null}
    </FormProvider>
  );
}
