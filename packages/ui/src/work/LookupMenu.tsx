import { type KeyboardEvent, useEffect, useLayoutEffect, useMemo, useRef, useState } from "react";
import * as act from "../app/actions";
import { useAnswer } from "./answer";
import { numberText } from "./Numbers";
import { ALL_SOURCES, get, isShared, MAIN, set, useApp } from "../app/state";
import { useT } from "../app/text";
import { Icon, Star } from "../parts/parts";
import { nameOf, topOf } from "../sources/categories";
import { favourite, statusOf } from "../sources/do";
import { textIn } from "../sources/record";

/** Can't clash with a category name. */
const SITES = "\nsites";

/** Context menu with lookups and other actions. */
export function LookupMenu() {
  const menu = useApp((s) => s.menu);
  return menu ? <Menu key={`${menu.x},${menu.y},${menu.ids[0]}`} {...menu} /> : null;
}

function Menu({ x, y, ids }: { x: number; y: number; ids: number[] }) {
  const t = useT();
  const sources = useApp((s) => s.sources);
  const allRecipes = useApp((s) => s.recipes);
  const have = useApp((s) => s.keys);
  const entities = useApp((s) => s.entities);
  const places = useApp((s) => s.places);
  const main = useApp((s) => s.graph === MAIN);
  const readOnly = useApp((s) => s.info?.read_only ?? true);
  const [find, setFind] = useState("");
  const [fresh, setFresh] = useState(false);
  const [group, setGroup] = useState<string | null>(null);
  const ref = useRef<HTMLDivElement>(null);
  const [at, setAt] = useState({ left: x, top: y });
  const back = useRef(document.activeElement);

  const fitting = useMemo(() => act.sourcesFor(ids), [ids, sources]);
  const fittingRecipes = useMemo(() => (readOnly ? [] : act.recipesFor(ids)), [ids, allRecipes, readOnly]);
  // Which number a source uses for a single entity.
  const one = ids.length === 1;
  const known = useAnswer(async () => (one && !readOnly ? act.numbersFor(fitting.filter((s) => s.kind !== "link").map((s) => s.id), ids) : []), ids.join());
  const numbers = new Map((known === "failed" ? [] : known ?? []).map((n) => [n.source, n]));
  const withNumber = (id: string) => {
    const n = numbers.get(id);
    const [first] = n?.numbers ?? [];
    if (!n || !first) return null;
    const text = n.pick ? t("menu.pick_number") : n.numbers.length > 1 ? t("menu.numbers", { count: n.numbers.length }) : numberText(t, first.with.number);
    return <span className="muted small clip with" title={n.numbers.map((x) => numberText(t, x.with.number)).join("\n")}>{text}</span>;
  };
  const wanted = find.trim().toLowerCase();
  const list = fitting.filter((s) => s.name.toLowerCase().includes(wanted));
  const recipes = fittingRecipes.filter((r) => r.recipe.name.toLowerCase().includes(wanted));
  const close = () => {
    set({ menu: null });
    if (back.current instanceof HTMLElement) back.current.focus({ preventScroll: true });
  };

  useLayoutEffect(() => {
    const r = ref.current?.getBoundingClientRect();
    if (r) setAt({ left: Math.max(8, Math.min(x, innerWidth - r.width - 8)), top: Math.max(8, Math.min(y, innerHeight - r.height - 8)) });
  }, [x, y, group, wanted]);
  useEffect(() => { ref.current?.querySelector<HTMLElement>("input, button")?.focus({ preventScroll: true }); }, []);
  useEffect(() => {
    const away = (e: PointerEvent) => { if (!ref.current?.contains(e.target as Node)) set({ menu: null }); };
    addEventListener("pointerdown", away, true);
    return () => removeEventListener("pointerdown", away, true);
  }, []);

  const keys = (e: KeyboardEvent) => {
    if (e.key === "Escape") {
      e.stopPropagation();
      return close();
    }
    const step = e.key === "ArrowDown" ? 1 : e.key === "ArrowUp" ? -1 : 0;
    if (!step) return;
    e.preventDefault();
    const items = [...(ref.current?.querySelectorAll<HTMLElement>("input[type=search], .mi") ?? [])];
    items[(items.indexOf(document.activeElement as HTMLElement) + step + items.length) % items.length]?.focus();
  };
  const run = (id: string, kind: string) => {
    close();
    if (locked.has(id)) return act.go("keys");
    const first = ids[0];
    const e = first === undefined ? undefined : entities.get(first);
    if (kind !== "link") return void act.lookUp([id], ids, fresh);
    if (e) void act.openPage(id, { type: e.type, value: e.value }, "link", e.id);
  };
  const types = act.typesOf(ids);
  const locked = new Set(fitting.filter((s) => statusOf(s, have) === "needs_key").map((s) => s.id));
  // Unavailable ones last.
  const runnable = list.filter((s) => s.kind !== "link").toSorted((a, b) => Number(locked.has(a.id)) - Number(locked.has(b.id)));
  // Hundreds of site checks are grouped. Searching lists them individually.
  const isSite = (s: (typeof list)[number]) => s.kind === "site";
  const sites = runnable.filter((s) => isSite(s) && !locked.has(s.id));
  const single = runnable.filter((s) => !s.favourite && (wanted || !isSite(s)));
  const unmarked = runnable.filter((s) => !isSite(s) && s.contact === "passive" && !locked.has(s.id) && !isShared(s, types));
  const allPages = ids.length === 1 ? list.filter((s) => s.kind === "link") : [];
  const pagesFor = allPages.filter((s) => !s.favourite);
  // List each source only once.
  const favourites = [...(readOnly ? [] : runnable), ...allPages].filter((s) => s.favourite);
  // Pages that take the value first.
  const groups = useMemo(() => {
    const order = new Intl.Collator(t.lang);
    return [...Map.groupBy(pagesFor.toSorted((a, b) => Number(b.fills_in) - Number(a.fills_in)), (s) => topOf(s.categories[0] ?? ""))]
      .map(([id, pages]) => ({ id, pages, name: id ? nameOf(t, id) : t("menu.no_category") }))
      .toSorted((a, b) => Number(!a.id) - Number(!b.id) || order.compare(a.name, b.name));
  }, [fitting, wanted, t]);
  const siteGroups = useMemo(() => {
    const order = new Intl.Collator(t.lang);
    return [...Map.groupBy(sites, (s) => s.categories[0] ?? "")]
      .map(([id, all]) => ({ id, ids: all.map((s) => s.id), name: id ? nameOf(t, id, true) : t("menu.no_category") }))
      .toSorted((a, b) => order.compare(a.name, b.name));
  }, [fitting, wanted, t]);
  const pinned = ids.every((i) => places.get(i)?.pinned);
  // Keep the focus on the source when it moves to another group.
  const mark = async (id: string, on: boolean) => {
    await favourite(id, on);
    requestAnimationFrame(() => (ref.current?.querySelector<HTMLElement>(`[data-source="${CSS.escape(id)}"] .star`) ?? ref.current?.querySelector<HTMLElement>("input, button"))?.focus());
  };
  const item = (s: (typeof list)[number]) => (
    <div className="mrow" key={s.id} data-source={s.id}>
    <button type="button" className="mi" onClick={() => run(s.id, s.kind)}>
      <span className="grow clip">{s.name}</span>
      {withNumber(s.id)}
      {s.kind === "link" && !s.fills_in ? <span className="muted small">{t("menu.paste")}</span> : null}
      {isShared(s, types) && !locked.has(s.id) ? <span className="tag warn" title={t("source.shared_hint")}>{t("source.shared")}</span> : null}
      {locked.has(s.id) ? <span className="tag" title={t("menu.needs_key_hint")}>{t("menu.needs_key")}</span> : null}
      {s.contact === "active" ? <span className="tag warn">{t("source.active")}</span> : null}
    </button>
    <Star name={s.name} on={s.favourite} change={(on) => mark(s.id, on)} />
    </div>
  );
  const does = (what: () => unknown) => () => {
    close();
    what();
  };
  return (
    <div id="menu" className="menu" ref={ref} role="dialog" aria-label={t("menu.label")} style={at} onKeyDown={keys}>
      {fitting.length + fittingRecipes.length > 7 ? <input type="search" name="find-source" autoComplete="off" value={find} aria-label={t("menu.search")} placeholder={t("menu.search")} onChange={(e) => setFind(e.target.value)} /> : null}
      {favourites.length ? <><h3>{t("menu.favourites")}</h3>{favourites.map(item)}</> : null}
      {recipes.length ? (
        <>
          <h3>{t("menu.recipes")}</h3>
          {recipes.map((r) => <button type="button" className="mi" key={r.id} title={textIn(r.recipe.description, t.lang)} onClick={does(() => act.askRecipe(r.id, ids, fresh))}><span className="grow clip">{r.recipe.name}</span></button>)}
        </>
      ) : null}
      {(recipes.length || favourites.length) && single.length && !readOnly ? <h3>{t("menu.sources")}</h3> : null}
      {readOnly ? null : single.map(item)}
      {readOnly || unmarked.length < 2 || wanted ? null : (
        <button type="button" className="mi strong" onClick={does(() => act.lookUp(unmarked.map((s) => s.id), ids, fresh))}>{t(unmarked.length === runnable.length ? "menu.all" : "menu.all_unmarked")}</button>
      )}
      {readOnly || wanted || !fitting.some(isSite) ? null : (
        <>
          <h3>{t("menu.sites")}</h3>
          <button type="button" className="mi strong" id="sites" onClick={does(() => act.lookUp(sites.map((s) => s.id), ids, fresh))}>{t("menu.sites_all", { count: sites.length })}</button>
          {siteGroups.length > 1 ? (
            <button type="button" className="mi" aria-expanded={group === SITES} onClick={() => setGroup(group === SITES ? null : SITES)}>
              <span className={group === SITES ? "fold open" : "fold"}><Icon name="fold" /></span><span className="grow clip">{t("menu.sites_some")}</span>
            </button>
          ) : null}
          {group === SITES ? (
            <div className="sub">
              {siteGroups.map((g) => (
                <button type="button" className="mi" key={g.id} data-group={g.id} onClick={does(() => act.lookUp(g.ids, ids, fresh))}>
                  <span className="grow clip">{g.name}</span><span className="num muted">{t.number(g.ids.length)}</span>
                </button>
              ))}
            </div>
          ) : null}
          <button type="button" className="mi" onClick={does(() => { set({ library: { ...ALL_SOURCES, kind: "site", category: topOf(sites[0]?.categories[0] ?? "") || null } }); act.go("sources"); })}>{t("menu.sites_more")}</button>
        </>
      )}
      {readOnly || !(runnable.length || recipes.length) ? null : <label className="mi"><input type="checkbox" checked={fresh} onChange={(e) => setFresh(e.target.checked)} />{t("menu.fresh")}</label>}
      {list.length || recipes.length ? null : <p className="muted pad">{t(fitting.length ? "menu.none_found" : "menu.none")}</p>}
      {pagesFor.length ? <><hr /><h3>{t("menu.pages")}</h3></> : null}
      {wanted || pagesFor.length < 8 ? pagesFor.map(item) : groups.map((g) => (
        <div key={g.id}>
          <button type="button" className="mi" aria-expanded={group === g.id} onClick={() => setGroup(group === g.id ? null : g.id)}>
            <span className={group === g.id ? "fold open" : "fold"}><Icon name="fold" /></span><span className="grow clip">{g.name}</span><span className="num muted">{t.number(g.pages.length)}</span>
          </button>
          {group === g.id ? <div className="sub">{g.pages.map(item)}</div> : null}
        </div>
      ))}
      {readOnly ? null : (
        <>
          <hr />
          <button type="button" className="mi" onClick={does(() => act.pin(ids, !pinned))}>{t(pinned ? "details.unpin" : "details.pin")}</button>
          <button type="button" className="mi" onClick={does(() => navigator.clipboard.writeText(ids.flatMap((i) => get().entities.get(i)?.display ?? []).join("\n")).then(() => act.say("say.copied")))}>{t("menu.copy")}</button>
          <button type="button" className="mi" onClick={does(() => set({ ask: { is: "put", ids } }))}>{t("graphs.put")}</button>
          {main ? null : <button type="button" className="mi" onClick={does(() => act.takeFromGraph(ids))}>{t("graphs.take")}</button>}
          <button type="button" className="mi" onClick={does(() => { act.select(ids); return act.deleteSelected(); })}>{t(main ? "delete" : "graphs.delete_everywhere")}</button>
        </>
      )}
    </div>
  );
}
