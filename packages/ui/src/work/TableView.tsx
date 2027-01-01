import type { Confidence, EntityRow } from "@osint/client";
import { type KeyboardEvent, useMemo, useRef, useState } from "react";
import * as act from "../app/actions";
import { get, inSight, set, sightOf, useApp } from "../app/state";
import { useT } from "../app/text";
import { Icon, Sure, TypeIcon } from "../parts/parts";
import { useWindowed } from "../parts/windowed";

const HEIGHT = 36;
const COLUMNS = ["entity", "type", "confidence", "sources", "links"] as const;
type Column = (typeof COLUMNS)[number];
const RANK: Record<Confidence, number> = { possible: 0, likely: 1, confirmed: 2 };

/** Table view. Shares its selection with the graph. */
export function TableView() {
  const t = useT();
  const entities = useApp(inSight);
  const links = useApp((s) => s.links);
  const gone = useApp((s) => sightOf(s)?.outLinks);
  const undated = useApp((s) => (s.range ? sightOf(s)?.undated : undefined));
  const selected = useApp((s) => s.selected);
  const [sort, setSort] = useState<{ by: Column; up: boolean }>({ by: "entity", up: true });
  const [find, setFind] = useState("");
  const box = useRef<HTMLDivElement>(null);

  const degree = useMemo(() => {
    const d = new Map<number, number>();
    for (const l of links.values()) if (!gone?.has(l.id)) for (const e of new Set([l.from, l.to])) d.set(e, (d.get(e) ?? 0) + 1);
    return d;
  }, [links, gone]);
  const rows = useMemo(() => {
    const order = new Intl.Collator(t.lang, { numeric: true });
    const compare: Record<Column, (a: EntityRow, b: EntityRow) => number> = {
      entity: (a, b) => order.compare(a.display, b.display),
      type: (a, b) => order.compare(t.named("type", a.type), t.named("type", b.type)),
      confidence: (a, b) => RANK[a.support.confidence] - RANK[b.support.confidence],
      sources: (a, b) => a.support.sources - b.support.sources,
      links: (a, b) => (degree.get(a.id) ?? 0) - (degree.get(b.id) ?? 0)
    };
    const wanted = find.trim().toLowerCase();
    const list = [...entities.values()].filter((e) => !wanted || e.display.toLowerCase().includes(wanted) || e.value.includes(wanted));
    return list.sort((a, b) => compare[sort.by](a, b) * (sort.up ? 1 : -1) || a.id - b.id);
  }, [entities, degree, sort, find, t]);
  const { from, to } = useWindowed(box, rows.length, HEIGHT);

  const keys = (e: KeyboardEvent, i: number) => {
    const step = e.key === "ArrowDown" ? 1 : e.key === "ArrowUp" ? -1 : 0;
    if (!step) return;
    e.preventDefault();
    const row = e.currentTarget.parentElement?.querySelector<HTMLElement>(`[data-row="${i + step}"]`);
    row?.focus();
    row?.scrollIntoView({ block: "nearest" });
  };
  return (
    <div className="tablebox v">
      <input type="search" name="find-row" autoComplete="off" value={find} aria-label={t("table.search")} placeholder={t("table.search")} onChange={(e) => setFind(e.target.value)} />
      <div className="scroll" ref={box}>
        <div role="table" aria-label={t("view.table")} aria-rowcount={rows.length + 1} className="rows-table">
          <div role="row" className="thead">
            {COLUMNS.map((c) => (
              <div role="columnheader" key={c} className={`c-${c}`} aria-sort={sort.by === c ? (sort.up ? "ascending" : "descending") : "none"}>
                <button type="button" onClick={() => setSort((s) => ({ by: c, up: s.by === c ? !s.up : c === "entity" || c === "type" }))}>
                  {t(`table.${c}`)} {sort.by === c ? <Icon name={sort.up ? "up" : "down"} /> : null}
                </button>
              </div>
            ))}
          </div>
          <div role="rowgroup" style={{ height: rows.length * HEIGHT, position: "relative" }}>
            {rows.slice(from, to).map((e, n) => {
              const i = from + n;
              return (
                <div role="row" key={e.id} data-row={i} tabIndex={0} aria-rowindex={i + 2} aria-selected={selected.has(e.id)} className={`tr${selected.has(e.id) ? " on" : ""}${undated?.has(e.id) ? " undated" : ""}`}
                  style={{ top: i * HEIGHT, height: HEIGHT }}
                  onClick={(ev) => act.select([e.id], ev.ctrlKey || ev.metaKey || ev.shiftKey)}
                  onContextMenu={(ev) => {
                    ev.preventDefault();
                    if (!selected.has(e.id)) act.select([e.id]);
                    set({ menu: { x: ev.clientX, y: ev.clientY, ids: [...get().selected] } });
                  }}
                  onKeyDown={(ev) => { if (ev.key === "Enter" || ev.key === " ") { ev.preventDefault(); act.select([e.id], ev.ctrlKey); } else keys(ev, i); }}>
                  <div role="cell" className="c-entity"><TypeIcon type={e.type} /><span className="clip">{e.display}</span>
                    {e.notes ? <span className="tag">{t("marks.notes", { count: e.notes })}</span> : null}
                    {e.tags ? <span className="tag">{t("marks.tags", { count: e.tags })}</span> : null}
                    {e.shared ? <span className="tag">{t("shared.tag")}</span> : null}
                    {undated?.has(e.id) ? <span className="tag">{t("time.no_date")}</span> : null}
                  </div>
                  <div role="cell" className="c-type clip">{t.named("type", e.type)}</div>
                  <div role="cell" className="c-confidence"><Sure of={e.support.confidence} /></div>
                  <div role="cell" className="c-sources num">{t.number(e.support.sources)}</div>
                  <div role="cell" className="c-links num">{t.number(degree.get(e.id) ?? 0)}</div>
                </div>
              );
            })}
          </div>
        </div>
        {rows.length || !find ? null : <p className="muted pad">{t("table.none")}</p>}
      </div>
    </div>
  );
}
