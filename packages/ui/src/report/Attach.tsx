// Evidence picker.
import { useEffect, useMemo, useState } from "react";
import type { Cited, EntityRow } from "@osint/client";
import * as act from "../app/actions";
import { inSight, useApp } from "../app/state";
import { useT } from "../app/text";
import { best } from "../CommandBar";
import type { Key } from "../i18n";
import { Dialog, TypeIcon } from "../parts/parts";
import { called, type Inside, keyOf } from "./draft";

/** Rows per group. */
const MOST = 30;

export function Attach({ inside, has, onClose, onPick }: { inside: Inside; has: readonly Cited[]; onClose: () => void; onPick: (list: Cited[]) => void }) {
  const t = useT();
  const seen = useApp(inSight);
  const selected = useApp((s) => s.selected);
  const [text, setText] = useState("");
  const [found, setFound] = useState<EntityRow[]>([]);
  const [picked, setPicked] = useState<ReadonlyMap<string, Cited>>(new Map());
  const wanted = text.trim().toLowerCase();
  useEffect(() => {
    if (!wanted) return setFound([]);
    let current = true;
    const timer = setTimeout(() => {
      act.call({ op: "entity.search", args: { text: wanted, limit: 50 } }).then((r) => current && setFound(best(r, wanted)), () => current && setFound([]));
    }, 80);
    return () => { current = false; clearTimeout(timer); };
  }, [wanted]);

  const groups = useMemo(() => {
    const there = new Set(has.map(keyOf));
    const fits = (list: Cited[]) => list.flatMap((cited) => {
      const is = there.has(keyOf(cited)) ? null : called(t, cited, inside);
      return is && (!wanted || `${is.name} ${is.more}`.toLowerCase().includes(wanted)) ? [{ cited, is }] : [];
    });
    const links = [...inside.links.values()].filter((l) => wanted || (selected.has(l.from) && selected.has(l.to)));
    const all: [Key, { cited: Cited; is: NonNullable<ReturnType<typeof called>> }[]][] = [
      ["report.pick_selected", wanted ? [] : fits([...selected].filter((id) => seen.has(id)).map((entity) => ({ entity })))],
      // Already filtered by the engine, which also matches other spellings.
      ["report.pick_entities", wanted ? found.flatMap((e) => (there.has(`entity ${e.id}`) ? [] : [{ cited: { entity: e.id }, is: { type: e.type, name: e.display, more: t.named("type", e.type) } }])) : []],
      ["report.pick_links", fits(links.map((l) => ({ link: l.id })))],
      ["report.pick_captures", fits(inside.citable.captures.map((c) => ({ capture: c.id })))],
      ["report.pick_runs", fits(inside.citable.runs.map((r) => ({ run: r.id })))]
    ];
    return all.filter(([, list]) => list.length);
  }, [inside, has, wanted, found, selected, seen, t]);

  const toggle = (c: Cited) => setPicked((old) => {
    const next = new Map(old);
    if (!next.delete(keyOf(c))) next.set(keyOf(c), c);
    return next;
  });
  return (
    <Dialog title={t("report.pick_title")} wide onClose={onClose} onSubmit={() => { if (picked.size) onPick([...picked.values()]); }} actions={
      <>
        <span className="muted grow" role="status">{picked.size ? t("report.pick_count", { count: picked.size }) : ""}</span>
        <button type="button" className="btn" onClick={onClose}>{t("cancel")}</button>
        <button type="submit" className="btn main" id="attach" disabled={!picked.size}>{t("report.pick_go")}</button>
      </>
    }>
      <input type="search" name="evidence" autoComplete="off" spellCheck={false} autoFocus aria-label={t("report.pick_find")} placeholder={t("report.pick_find")} value={text} onChange={(e) => setText(e.target.value)}
        onKeyDown={(e) => { if (e.key === "Enter") e.preventDefault(); }} />
      <div className="picks">
        {groups.map(([key, list]) => (
          <fieldset key={key}>
            <legend>{t(key)}</legend>
            {list.slice(0, MOST).map(({ cited, is }) => (
              <label className="check" key={keyOf(cited)}>
                <input type="checkbox" checked={picked.has(keyOf(cited))} onChange={() => toggle(cited)} />
                {is.type ? <TypeIcon type={is.type} /> : null}
                <span className="wrap">{is.name} <span className="muted small">{is.more}</span></span>
              </label>
            ))}
            {list.length > MOST ? <p className="muted small">{t("report.pick_more", { count: list.length - MOST })}</p> : null}
          </fieldset>
        ))}
        {groups.length ? null : <p className="muted">{t("report.pick_nothing")}</p>}
      </div>
    </Dialog>
  );
}
