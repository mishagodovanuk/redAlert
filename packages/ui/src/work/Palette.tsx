import { useMemo, useState } from "react";
import * as act from "../app/actions";
import { inGraph, set, useApp } from "../app/state";
import { useT } from "../app/text";
import { GROUPS, LOOKS, look } from "../graph/types";
import { TypeIcon } from "../parts/parts";

/** Custom MIME type, so other drops are ignored. */
export const TYPE_DRAG = "application/x-osint-type";

/** Types with counts. Click to select, drag to add an entity. */
export function Palette({ readOnly }: { readOnly: boolean }) {
  const t = useT();
  const entities = useApp(inGraph);
  const [find, setFind] = useState("");
  const counts = useMemo(() => {
    const n = new Map<string, number[]>();
    for (const e of entities.values()) {
      const l = n.get(e.type);
      if (l) l.push(e.id);
      else n.set(e.type, [e.id]);
    }
    return n;
  }, [entities]);
  const wanted = find.trim().toLowerCase();
  const types = [...new Set([...Object.keys(LOOKS), ...counts.keys()])].filter((x) => t.named("type", x).toLowerCase().includes(wanted) || x.includes(wanted));
  return (
    <aside id="pal" aria-label={t("palette.label")}>
      <input type="search" name="find-type" autoComplete="off" value={find} aria-label={t("palette.search")} placeholder={t("palette.search")} onChange={(e) => setFind(e.target.value)} />
      <button type="button" className="btn wide" disabled={readOnly} onClick={() => set({ ask: { is: "add" } })}>{t("add.open")}</button>
      {GROUPS.map((g) => {
        const list = types.filter((x) => look(x).group === g);
        return list.length ? (
          <section key={g}>
            <h3>{t(`group.${g}`)}</h3>
            {list.map((x) => {
              const ids = counts.get(x);
              return (
                <button type="button" key={x} data-type={x} className="ptype" draggable={!readOnly} title={t("palette.hint")}
                  onDragStart={(e) => { e.dataTransfer.setData(TYPE_DRAG, x); e.dataTransfer.effectAllowed = "copy"; }}
                  onClick={() => (ids ? act.select(ids) : readOnly ? undefined : set({ ask: { is: "add", type: x } }))}>
                  <TypeIcon type={x} />
                  <span className="clip">{t.named("type", x)}</span>
                  <span className="num muted">{ids ? t.number(ids.length) : ""}</span>
                </button>
              );
            })}
          </section>
        ) : null;
      })}
      {types.length ? null : <p className="muted">{t("palette.none")}</p>}
    </aside>
  );
}
