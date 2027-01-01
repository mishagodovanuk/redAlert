import { useDeferredValue, useEffect, useMemo, useRef, useState } from "react";
import type { SourceKind, SourceRow } from "@osint/client";
import * as act from "../app/actions";
import { ALL_SOURCES, get, type Library, set, type SourceStatus, useApp } from "../app/state";
import { useT } from "../app/text";
import { Dialog, Field, Icon, Star, TypeIcon } from "../parts/parts";
import { MenuButton } from "../parts/Menu";
import { useWindowed } from "../parts/windowed";
import * as does from "./do";
import { Editor } from "./Editor";
import { Export, Import } from "./Exchange";
import { meant, nameOf, renamed, topOf, tree, within } from "./categories";
import { KINDS, textIn } from "./record";
import { Updates } from "./Updates";

export function Sources() {
  const editing = useApp((s) => s.editing);
  return editing === null ? <LibraryPage /> : <Editor source={editing} />;
}

const HIGH = 58;
const TONE: Record<SourceStatus, string> = { tested: "ok", untested: "", failing: "bad", needs_key: "warn", off: "" };
const STATUSES: SourceStatus[] = ["tested", "untested", "failing", "needs_key", "off"];
const show = (next: Partial<Library>) => set((s) => ({ library: { ...s.library, ...next } }));

type Box = { is: "import" } | { is: "updates" } | { is: "export"; text: string } | { is: "category"; ids: string[]; from: string | null };

function LibraryPage() {
  const t = useT();
  const { sources, keys, library: view } = useApp();
  const [trash, setTrash] = useState<SourceRow[]>([]);
  const [picked, setPicked] = useState<ReadonlySet<string>>(new Set());
  const [box, setBox] = useState<Box | null>(null);
  const find = useDeferredValue(view.find.trim().toLowerCase());
  const readTrash = () => act.attempt(async () => setTrash(await act.call({ op: "source.list", args: { deleted: true } })));
  // Refresh the trash together with the list.
  useEffect(() => { void readTrash(); }, [sources]);

  const branches = useMemo(() => tree(sources, t), [sources, t]);
  const [opened, setOpened] = useState<ReadonlySet<string>>(() => new Set(view.category === null ? [] : [topOf(view.category)]));
  const all = view.trash ? trash : sources;
  const inputs = useMemo(() => [...new Set(all.flatMap((s) => s.inputs))].toSorted((a, b) => t.named("type", a).localeCompare(t.named("type", b), t.lang)), [all, t]);
  // Search index, built once per list.
  const texts = useMemo(() => new Map(all.map((s) => [s.id, [s.name, textIn(s.description, t.lang), ...s.tags, ...s.categories, ...s.categories.map((c) => nameOf(t, c))].join("\n").toLowerCase()])), [all, t]);
  const order = useMemo(() => new Intl.Collator(t.lang), [t]);
  const rows = useMemo(() => all
    .filter((s) => (view.trash || !view.favourites || s.favourite) && (view.trash || view.category === null || s.categories.some((c) => within(c, view.category as string)))
      && (!view.kind || s.kind === view.kind) && (!view.input || s.inputs.includes(view.input))
      && (!view.status || (does.statusOf(s, keys) === view.status && !(view.status === "untested" && s.kind === "link")))
      && (!find || texts.get(s.id)?.includes(find)))
    .toSorted((a, b) => order.compare(a.name, b.name)), [all, view, find, keys, texts, order]);
  // Ignore selected rows that are filtered out, so they can't be deleted by accident.
  const chosen = rows.filter((s) => picked.has(s.id)).map((s) => s.id);
  const filtered = view.find !== "" || view.kind !== "" || view.input !== "" || view.status !== "";
  const open = (next: Partial<Library>) => { setPicked(new Set()); show({ trash: false, favourites: false, category: null, ...next }); };
  const share = (ids: string[]) => void does.share(ids, (text) => setBox({ is: "export", text }));
  const after = () => setPicked(new Set());

  const frame = useRef<HTMLDivElement>(null);
  const { from, to } = useWindowed(frame, rows.length, HIGH);
  useEffect(() => { frame.current?.scrollTo(0, 0); }, [view]);

  // Scroll to the source we came from.
  useEffect(() => { document.querySelector("aside .cat[aria-current]")?.scrollIntoView({ block: "center" }); }, []);

  const items = (s: SourceRow) => view.trash
    ? [
        { name: t("library.restore"), run: () => does.restore([s.id]) },
        { name: t("purge.yes"), danger: true, run: () => does.purge([s.id], after) }
      ]
    : [
        { name: t("library.edit"), run: () => act.go("sources", s.id) },
        ...(s.kind === "link" && !s.fills_in ? [{ name: t("library.open_page"), run: () => act.openPage(s.id) }] : []),
        { name: t("library.duplicate"), run: () => does.duplicate(s.id, t("library.copy_of", { name: s.name })) },
        { name: t("library.export"), run: () => share([s.id]) },
        { name: t("library.to_category"), run: () => setBox({ is: "category", ids: [s.id], from: null }) },
        { name: t("delete"), danger: true, run: () => does.remove([s.id]) }
      ];
  const category = view.category;
  return (
    <div className="pg">
      <aside>
        <h2 id="cats">{t("library.categories")}</h2>
        <nav aria-labelledby="cats">
          <button type="button" className="cat" aria-current={!view.trash && !view.favourites && category === null ? "true" : undefined} onClick={() => open({})}>{t("library.all")}<span className="num">{t.number(sources.length)}</span></button>
          <button type="button" className="cat" id="favourites" aria-current={view.favourites ? "true" : undefined} onClick={() => open({ favourites: true })}>{t("menu.favourites")}<span className="num">{t.number(sources.filter((s) => s.favourite).length)}</span></button>
          {branches.map((b) => {
            const inside = category !== null && !view.trash && within(category, b.id);
            const unfolded = opened.has(b.id) || (inside && category !== b.id);
            return (
              <div key={b.id}>
                <div className="branch">
                  {b.parts.length ? (
                    <button type="button" className={unfolded ? "fold open" : "fold"} aria-expanded={unfolded} aria-label={t("library.parts", { name: nameOf(t, b.id) })} onClick={() => {
                      const next = new Set(opened);
                      if (unfolded) next.delete(b.id);
                      else next.add(b.id);
                      setOpened(next);
                      if (unfolded && inside && category !== b.id) open({ category: b.id });
                    }}><Icon name="fold" /></button>
                  ) : null}
                  <Cat id={b.id} count={b.count} current={inside && category === b.id} open={() => { setOpened(new Set(opened).add(b.id)); open({ category: b.id }); }} />
                </div>
                {unfolded ? b.parts.map((p) => <Cat key={p.id} id={p.id} count={p.count} part current={inside && category === p.id} open={() => open({ category: p.id })} />) : null}
              </div>
            );
          })}
          <button type="button" className="cat" id="trash" aria-current={view.trash ? "true" : undefined} onClick={() => open({ trash: true })}>{t("library.trash")}<span className="num">{t.number(trash.length)}</span></button>
        </nav>
      </aside>
      <main id="library">
        <div className="head">
          <h1>{view.trash ? t("library.trash") : view.favourites ? t("menu.favourites") : category === null ? t("nav.sources") : nameOf(t, category)}</h1>
          {category !== null && !view.trash ? (
            <MenuButton label={t("library.actions", { name: nameOf(t, category) })} items={[
              { name: t("library.rename"), run: () => setBox({ is: "category", ids: sources.filter((s) => s.categories.some((c) => within(c, category))).map((s) => s.id), from: category }) },
              { name: t("library.dissolve"), run: async () => { if (await does.recategorise(sources.filter((s) => s.categories.some((c) => within(c, category))).map((s) => s.id), (c) => renamed(c, category, null))) open({}); } }
            ]} />
          ) : null}
          {view.trash
            ? <button type="button" className="btn danger" disabled={!trash.length} onClick={() => does.purge(trash.map((s) => s.id), after)}>{t("library.empty_trash")}</button>
            : <>
                <button type="button" className="btn" id="updates" onClick={() => setBox({ is: "updates" })}>{t("updates.open")}</button>
                <button type="button" className="btn" onClick={() => setBox({ is: "import" })}>{t("library.import")}</button>
                <button type="button" className="btn main" id="new-source" onClick={() => act.go("sources", "")}>{t("command.new_source")}</button>
              </>}
        </div>
        <div className="filters">
          <input type="search" name="find-sources" aria-label={t("library.search")} placeholder={t("library.search")} autoComplete="off" value={view.find} onChange={(e) => show({ find: e.target.value })} />
          <label>{t("source.kind")}<select value={view.kind} onChange={(e) => show({ kind: e.target.value as SourceKind | "" })}><option value="">{t("library.any")}</option>{KINDS.map((k) => <option key={k} value={k}>{t(`kind.${k}`)}</option>)}</select></label>
          <label>{t("library.input")}<select value={view.input} onChange={(e) => show({ input: e.target.value })}><option value="">{t("library.any")}</option>{inputs.map((x) => <option key={x} value={x}>{t.named("type", x)}</option>)}</select></label>
          <label>{t("library.status")}<select value={view.status} onChange={(e) => show({ status: e.target.value as SourceStatus | "" })}><option value="">{t("library.any")}</option>{STATUSES.map((x) => <option key={x} value={x}>{t(`status.${x}`)}</option>)}</select></label>
          {filtered ? <button type="button" className="quiet" onClick={() => show({ ...ALL_SOURCES, category, trash: view.trash, favourites: view.favourites })}>{t("library.clear")}</button> : null}
        </div>
        {chosen.length ? (
          <div className="bulk" role="toolbar" aria-label={t("library.chosen", { count: chosen.length })}>
            <b className="num">{t("library.chosen", { count: chosen.length })}</b>
            {view.trash ? (
              <>
                <button type="button" className="btn" onClick={() => void does.restore(chosen).then(after)}>{t("library.restore")}</button>
                <button type="button" className="btn danger" onClick={() => does.purge(chosen, after)}>{t("purge.yes")}</button>
              </>
            ) : (
              <>
                <button type="button" className="btn" onClick={() => void does.enable(chosen, true)}>{t("library.enable")}</button>
                <button type="button" className="btn" onClick={() => void does.enable(chosen, false)}>{t("library.disable")}</button>
                <button type="button" className="btn" onClick={() => setBox({ is: "category", ids: chosen, from: null })}>{t("library.to_category")}</button>
                <button type="button" className="btn" onClick={() => share(chosen)}>{t("library.export")}</button>
                <button type="button" className="btn danger" onClick={() => void does.remove(chosen).then(after)}>{t("delete")}</button>
              </>
            )}
            <button type="button" className="quiet" onClick={after}>{t("library.choose_none")}</button>
          </div>
        ) : null}
        <div className="scroll stable" ref={frame} role="table" aria-label={t("nav.sources")} aria-rowcount={rows.length + 1}>
          <div className="thead" role="row">
            <div role="columnheader"><label className="hit"><input type="checkbox" aria-label={t("library.choose_all")} checked={rows.length > 0 && chosen.length === rows.length} ref={(el) => { if (el) el.indeterminate = chosen.length > 0 && chosen.length < rows.length; }} onChange={(e) => setPicked(new Set(e.target.checked ? rows.map((s) => s.id) : []))} /></label></div>
            {([t("edit.name"), t("source.kind"), t("library.input"), t("library.status")]).map((n) => <div role="columnheader" key={n}>{n}</div>)}
            <div role="columnheader">{view.trash ? "" : t("library.on")}</div>
            <div role="columnheader" aria-label={t("library.menu")} />
          </div>
          <div role="rowgroup" style={{ position: "relative", height: rows.length * HIGH }}>
            {rows.slice(from, to).map((s, i) => {
              const status = does.statusOf(s, keys);
              return (
                <div className={picked.has(s.id) ? "tr on" : "tr"} role="row" key={s.id} aria-rowindex={from + i + 2} style={{ top: (from + i) * HIGH }}>
                  <div role="cell"><label className="hit"><input type="checkbox" aria-label={t("library.choose", { name: s.name })} checked={picked.has(s.id)} onChange={(e) => {
                    const next = new Set(picked);
                    if (e.target.checked) next.add(s.id);
                    else next.delete(s.id);
                    setPicked(next);
                  }} /></label></div>
                  <div role="cell" className="sname">
                    <TypeIcon type={ICONS[s.icon ?? ""] ?? s.icon ?? s.inputs[0] ?? ""} />
                    <div className="grow">
                      {view.trash ? <b className="clip">{s.name}</b> : <button type="button" className="clip" onClick={() => act.go("sources", s.id)}>{s.name}</button>}
                      <p className="clip" title={textIn(s.description, t.lang)}>{textIn(s.description, t.lang)}</p>
                    </div>
                    {view.trash ? null : <Star name={s.name} on={s.favourite} change={(on) => does.favourite(s.id, on)} />}
                  </div>
                  <div role="cell">{t(`kind.${s.kind}`)}</div>
                  <div role="cell" className="clip" title={s.inputs.map((x) => t.named("type", x)).join(", ")}>{s.inputs.map((x) => t.named("type", x)).join(", ")}</div>
                  <div role="cell">{s.kind === "link" && status === "untested" ? "–" : <span className={`tag ${TONE[status]}`}>{t(`status.${status}`)}</span>}</div>
                  <div role="cell">{view.trash ? null : <label className="hit"><input type="checkbox" aria-label={t("library.turn_on", { name: s.name })} checked={s.enabled} onChange={(e) => void does.enable([s.id], e.target.checked)} /></label>}</div>
                  <div role="cell"><MenuButton label={t("library.actions", { name: s.name })} items={items(s)} /></div>
                </div>
              );
            })}
          </div>
          {rows.length ? null : <p className="muted pad">{t(view.favourites && !sources.some((s) => s.favourite) ? "library.no_favourites" : all.length ? "library.none" : view.trash ? "library.trash_empty" : "library.empty")}</p>}
        </div>
      </main>
      {box?.is === "import" ? <Import close={() => setBox(null)} /> : null}
      {box?.is === "updates" ? <Updates close={() => setBox(null)} /> : null}
      {box?.is === "export" ? <Export text={box.text} close={() => setBox(null)} /> : null}
      {box?.is === "category" ? <Category {...box} known={branches.flatMap((b) => [b.id, ...b.parts.map((p) => p.id)])} close={() => setBox(null)} /> : null}
    </div>
  );
}

function Cat({ id, count, current, part = false, open }: { id: string; count: number; current: boolean; part?: boolean; open: () => void }) {
  const t = useT();
  return (
    <button type="button" className={part ? "cat part" : "cat"} aria-current={current ? "true" : undefined} onClick={open}>
      <span className="clip" title={nameOf(t, id)}>{nameOf(t, id, true)}</span><span className="num">{t.number(count)}</span>
    </button>
  );
}

/** Maps the icon names of sources to ours. */
const ICONS: Record<string, string> = { globe: "domain", "id-card": "account" };

function Category({ ids, from, known, close }: { ids: string[]; from: string | null; known: string[]; close: () => void }) {
  const t = useT();
  const [name, setName] = useState(from === null ? "" : nameOf(t, from));
  // Accepts translated category names: "Домени" is stored as "Domains".
  const wanted = meant(t, name, known);
  const go = async () => {
    if (!wanted || wanted.includes(",")) return;
    const ok = await does.recategorise(ids, (c) => (from === null ? [...c, wanted] : renamed(c, from, wanted)));
    if (!ok) return;
    if (from !== null && get().library.category === from) show({ category: wanted });
    close();
  };
  return (
    <Dialog title={t(from === null ? "library.to_category" : "library.rename")} onClose={close} onSubmit={() => void go()} actions={
      <>
        <button type="button" className="btn" onClick={close}>{t("cancel")}</button>
        <button type="submit" className="btn main" disabled={!wanted || wanted.includes(",")}>{t(from === null ? "edit.add" : "library.rename")}</button>
      </>
    }>
      <Field label={t("library.category")} hint={from === null ? t("library.category_hint") : undefined}>
        <input type="text" name="category" autoFocus autoComplete="off" list="categories" value={name} onChange={(e) => setName(e.target.value)} />
      </Field>
      <datalist id="categories">{known.map((c) => <option key={c} value={nameOf(t, c)} />)}</datalist>
    </Dialog>
  );
}
