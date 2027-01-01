import type { Ownership, Tie } from "@osint/client";
import { type KeyboardEvent, useEffect, useLayoutEffect, useMemo, useRef, useState } from "react";
import * as act from "../app/actions";
import { set, useApp } from "../app/state";
import { type T, useT } from "../app/text";
import { TypeIcon } from "../parts/parts";
import { CARD, type Chart, chart, isOwning, kept, nextCard, shareText, sharesOf, surest } from "./ownership";

const DASHES = { confirmed: undefined, likely: "7 5", possible: "2 5" };

/** Ownership tree. */
export function OwnersView() {
  const t = useT();
  const entities = useApp((s) => s.entities);
  const links = useApp((s) => s.links);
  const edition = useApp((s) => s.edition);
  const owner = useApp((s) => s.owner);
  const line = useApp((s) => s.line);
  const confirmedOnly = useApp((s) => s.confirmedOnly);
  const picked = useApp((s) => {
    const [only] = s.selected.size === 1 ? s.selected : [];
    const type = only === undefined ? undefined : s.entities.get(only)?.type;
    return only !== undefined && (type === "company" || type === "person") ? only : null;
  });
  const [past, setPast] = useState(false);
  const [read, setRead] = useState<(Ownership & { all: boolean }) | null>(null);
  const box = useRef<HTMLDivElement>(null);
  const inside = useRef<ReadonlySet<number>>(new Set());

  // Entities with owners or holdings, and a good one to start with.
  const { list, first } = useMemo(() => {
    const ties = new Map<number, number>();
    for (const l of links.values()) if (isOwning(l)) for (const id of [l.from, l.to]) ties.set(id, (ties.get(id) ?? 0) + 1);
    const order = new Intl.Collator(t.lang, { numeric: true });
    const found = [...ties.keys()].flatMap((id) => entities.get(id) ?? []).toSorted((a, b) => order.compare(a.display, b.display));
    let first: number | null = null;
    for (const [id, n] of ties) if (entities.has(id) && (first === null || n > (ties.get(first) ?? 0))) first = id;
    return { list: found, first };
  }, [links, entities, t]);
  const about = owner !== null && entities.has(owner) ? owner : first;

  // Follow the selection, unless it is in the tree already.
  useEffect(() => { if (picked !== null && !inside.current.has(picked)) set({ owner: picked }); }, [picked]);
  useEffect(() => {
    if (about === null) return;
    let current = true;
    act.call({ op: "ownership.show", args: { about, past } }).then((o) => {
      if (!current) return;
      inside.current = new Set(o.entities);
      setRead({ ...o, all: past });
    }, () => current && setRead(null));
    return () => { current = false; };
  }, [about, past, edition]);

  const shown = useMemo(() => (read && confirmedOnly ? kept(read, (x) => x.links.some((l) => links.get(l)?.support.confidence === "confirmed")) : read), [read, confirmedOnly, links]);
  const drawn = useMemo(() => (shown ? chart(shown) : null), [shown]);
  const middle = shown?.about;
  const all = read?.all;
  // Only reset the scroll position for a new centre, not on every update.
  useLayoutEffect(() => {
    const c = middle === undefined ? undefined : drawn?.cards.get(middle);
    const el = box.current;
    if (c && el) el.scrollTo(c.x - el.clientWidth / 2, c.y - el.clientHeight / 2);
    // eslint-disable-next-line react-hooks/exhaustive-deps -- see above
  }, [middle, all]);

  const choose = (id: number) => { set({ owner: id }); act.select([id]); };
  const chosen = about === null ? undefined : entities.get(about);
  if (!chosen) return <div className="v over"><div><h2>{t("owners.none")}</h2><p>{t("owners.none_text")}</p></div></div>;
  const there = picked !== null && picked !== about ? entities.get(picked) : undefined;
  return (
    <div className="owners v">
      <div className="bar">
        <label>{t("owners.about")}
          <select name="owners-about" value={chosen.id} onChange={(e) => choose(Number(e.target.value))}>
            {list.some((e) => e.id === chosen.id) ? null : <option value={chosen.id}>{chosen.display}</option>}
            {list.map((e) => <option key={e.id} value={e.id}>{e.display}</option>)}
          </select>
        </label>
        {there ? <button type="button" className="btn" id="owners-centre" onClick={() => choose(there.id)}>{t("owners.centre", { name: there.display })}</button> : null}
        {past || read?.past ? <label className="chk"><input type="checkbox" name="owners-past" checked={past} onChange={(e) => setPast(e.target.checked)} />{past ? t("owners.past") : t("owners.past_n", { count: read?.past ?? 0 })}</label> : null}
      </div>
      <p className="small muted about">
        {t("owners.stated")}
        {shown?.ties.some((x) => x.circle) ? ` ${t("owners.circles")}` : ""}
        {shown?.ties.some((x) => x.skips) ? ` ${t("owners.skipped")}` : ""}
        {shown?.more ? ` ${t("owners.more", { count: shown.more })}` : ""}
      </p>
      <div className="scroll" ref={box}>
        {shown && drawn ? <Drawn of={shown} chart={drawn} line={line} picked={picked} /> : <div aria-busy="true" />}
        {shown && !shown.ties.length ? <p className="pad muted">{t(confirmedOnly && read?.ties.length ? "owners.nothing_confirmed" : "owners.nobody", { name: chosen.display })}</p> : null}
      </div>
    </div>
  );
}

function Drawn({ of, chart: { width, height, cards, lines, own }, line, picked }: { of: Ownership; chart: Chart; line: number[] | null; picked: number | null }) {
  const t = useT();
  const entities = useApp((s) => s.entities);
  const name = (id: number) => entities.get(id)?.display ?? "…";
  // Statements can come from several parallel links.
  const lit = (tie: Tie) => line !== null && tie.links.some((l) => line.includes(l));
  const keys = (e: KeyboardEvent<HTMLElement>, id: number) => {
    const next = nextCard(cards, id, e.key);
    if (next === null) return;
    e.preventDefault();
    e.currentTarget.closest(".chain")?.querySelector<HTMLElement>(`[data-card="${next}"]`)?.focus();
  };
  const word = (tie: Tie, x: number, y: number) => {
    const text = tieText(t, tie);
    const full = [t(tie.past ? "owners.held" : "owners.holds", { owner: name(tie.owner), owned: name(tie.owned), share: text.share }), ...text.said].join("\n");
    return (
      <button type="button" key={`${tie.owner} ${tie.owned} ${tie.skips}`} className={`share${tie.past ? " past" : ""}`} aria-pressed={lit(tie)} aria-label={full} title={full} style={{ left: x, top: y }}
        onClick={() => set({ line: tie.links })}>{tie.circle ? <span aria-hidden="true">↻ </span> : null}{text.short}</button>
    );
  };
  return (
    <div className="chain" role="group" aria-label={t("owners.chart", { name: name(of.about) })} style={{ width, height }}>
      <svg width={width} height={height} aria-hidden="true">
        <defs><marker id="owned" viewBox="0 0 8 8" refX="7" refY="4" markerWidth="8" markerHeight="8" markerUnits="userSpaceOnUse" orient="auto"><path d="M0 0L8 4L0 8z" /></marker></defs>
        {lines.map(({ tie, path }) => (
          <path key={`${tie.owner} ${tie.owned} ${tie.skips}`} d={path} className={`${tie.past ? "past" : ""}${lit(tie) ? " lit" : ""}`} strokeDasharray={DASHES[surest(tie)]} markerEnd="url(#owned)" />
        ))}
      </svg>
      {of.entities.map((id) => {
        const [c, e] = [cards.get(id), entities.get(id)];
        const self = own.get(id);
        return c && e ? (
          <div key={id} className="holder" style={{ left: c.x - CARD.width / 2, top: c.y - CARD.height / 2, width: CARD.width, height: CARD.height }}>
            <button type="button" className={`card${id === of.about ? " middle" : ""}`} data-card={id} aria-pressed={picked === id} title={e.display} onClick={() => act.select([id])} onKeyDown={(ev) => keys(ev, id)}>
              <TypeIcon type={e.type} /><span className="name">{e.display}</span>
            </button>
            {self ? word(self, CARD.width - 12, 0) : null}
          </div>
        ) : null;
      })}
      {lines.map(({ tie, x, y }) => word(tie, x, y))}
    </div>
  );
}

/** Label of a line with its statements. */
function tieText(t: T, tie: Tie): { short: string; share: string; said: string[] } {
  const shares = sharesOf(tie, Date.now()).map((s) => shareText(t, s)).join(" / ");
  const short = shares || t(tie.skips ? "owners.in_the_end" : "owners.unknown");
  const said = tie.said.map((h) => [h.source ?? t("maker.user"), t.named("relation", h.relation), h.share && shareText(t, h.share), act.periodText(t, h.period), t(`confidence.${h.confidence}`)].filter(Boolean).join(", "));
  return { short: tie.past ? t("owners.over", { share: short }) : short, share: shares || t("owners.unstated"), said };
}
