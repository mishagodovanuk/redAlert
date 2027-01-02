import type { ClaimRow, EntityDetails, LinkRow, Precision, RunRow } from "@osint/client";
import { type ReactNode, useEffect, useMemo, useState } from "react";
import * as act from "../app/actions";
import { set, shownOf, useApp } from "../app/state";
import { type T, useT } from "../app/text";
import { MATCH } from "../sources/record";
import { Icon, LineSample, OutcomeTag, Sure, TypeIcon } from "../parts/parts";
import { Captures } from "./Captures";
import { CommonNames } from "./Common";
import { Findings } from "./Findings";
import { MaybeSame } from "./Same";
import { facts, isNot, MANY_NAMES, namesAt, USED_BY_MANY, verdicts } from "./facts";
import { askedWith } from "./Numbers";
import { isOwning } from "./ownership";
import { isWebPage } from "./Pages";
import { PRECISIONS, said } from "./said";

type Tab = "info" | "evidence" | "links" | "notes";
const TABS: Tab[] = ["info", "evidence", "links", "notes"];

export function Details() {
  const t = useT();
  const selected = useApp((s) => s.selected);
  const line = useApp((s) => s.line);
  const empty = useApp((s) => s.entities.size === 0);
  const finding = useApp((s) => s.finding);
  const open = useApp((s) => s.findingOpen);
  if (finding && open && !line) return <Findings of={finding} />;
  return (
    <>
      {finding ? (
        <button type="button" className="quiet back" onClick={() => act.work(finding)}><Icon name="back" /> {t(finding.is === "ways" ? "ways.back" : finding.is === "insights" ? "insights.back" : finding.is === "same" ? "same.back" : finding.is === "events" ? "events.back" : finding.is === "changes" ? "changes.back" : finding.is === "lookups" ? "lookups.back" : "whole.back")}</button>
      ) : null}
      {line ? <LineDetails ids={line} /> : <Selected ids={selected} empty={empty} />}
    </>
  );
}

function Selected({ ids: selected, empty }: { ids: ReadonlySet<number>; empty: boolean }) {
  const t = useT();
  const only = selected.size === 1 ? [...selected][0] : undefined;
  if (only !== undefined) return <One id={only} key={only} />;
  if (selected.size) return <Many ids={selected} />;
  return (
    <div id="info">
      <p className="muted">{t(empty ? "details.nothing_yet" : "details.select")}</p>
      {empty ? null : <button type="button" className="btn" id="whole" onClick={() => act.work({ is: "whole" })}>{t("command.whole")}</button>}
      {empty ? null : <button type="button" className="btn" id="insights-button" onClick={() => act.work({ is: "insights" })}>{t("command.insights")}</button>}
      {empty ? null : <button type="button" className="btn" id="same-button" onClick={() => act.work({ is: "same" })}>{t("command.same")}</button>}
    </div>
  );
}

function useDetails(id: number): EntityDetails | null {
  const edition = useApp((s) => s.edition);
  const [found, setFound] = useState<EntityDetails | null>(null);
  useEffect(() => {
    let current = true;
    act.call({ op: "entity.get", args: { entity: id } }).then((d) => current && setFound(d), () => current && setFound(null));
    return () => { current = false; };
  }, [id, edition]);
  return found;
}

function One({ id }: { id: number }) {
  const t = useT();
  const d = useDetails(id);
  const [tab, setTab] = useState<Tab>("info");
  const pinned = useApp((s) => s.places.get(id)?.pinned ?? false);
  const readOnly = useApp((s) => s.info?.read_only ?? true);
  if (!d) return <div id="info" aria-busy="true" />;
  const { entity: e } = d;
  return (
    <div id="info">
      <header className="who">
        <TypeIcon type={e.type} />
        <div className="grow">
          <h2>{e.display}</h2>
          <p className="muted">{t.named("type", e.type)}</p>
        </div>
      </header>
      <div className="row acts">
        <button type="button" className="btn main" disabled={readOnly} aria-haspopup="menu" onClick={(ev) => {
          const r = ev.currentTarget.getBoundingClientRect();
          set({ menu: { x: r.left, y: r.bottom + 4, ids: [id] } });
        }}>{t("details.look_up")}</button>
        <button type="button" className="btn" disabled={readOnly} onClick={() => void act.pin([id], !pinned)}>{t(pinned ? "details.unpin" : "details.pin")}</button>
        <button type="button" className="btn" disabled={readOnly} onClick={() => void act.deleteSelected()}>{t("delete")}</button>
        {d.looks.some((r) => r.whole) ? <button type="button" className="btn" id="changes-open" onClick={() => act.work({ is: "changes", entity: id })}>{t("changes.title")}</button> : null}
        {d.links.some(isOwning) ? <button type="button" className="btn" id="owners-open" onClick={() => set({ view: "owners", owner: id })}>{t("owners.open")}</button> : null}
      </div>
      <div className="stabs" role="tablist" aria-label={t("details.label")} onKeyDown={(ev) => {
        const by = ev.key === "ArrowRight" ? 1 : ev.key === "ArrowLeft" ? -1 : 0;
        if (!by) return;
        ev.preventDefault();
        const to = TABS[(TABS.indexOf(tab) + by + TABS.length) % TABS.length] as Tab;
        setTab(to);
        document.getElementById(`tab-${to}`)?.focus();
      }}>
        {TABS.map((x) => (
          <button type="button" key={x} role="tab" id={`tab-${x}`} aria-selected={tab === x} tabIndex={tab === x ? 0 : -1} aria-controls="tabpanel" className="quiet" onClick={() => setTab(x)}>
            {t(`details.${x}`)}
            {x === "notes" && d.notes.length ? ` ${t.number(d.notes.length)}` : ""}
          </button>
        ))}
      </div>
      <div role="tabpanel" id="tabpanel" aria-labelledby={`tab-${tab}`}>
        {tab === "info" ? <Info d={d} readOnly={readOnly} /> : tab === "evidence" ? <Evidence claims={d.claims} readOnly={readOnly} extra={<Captures id={id} list={d.captures} readOnly={readOnly} />} />
          : tab === "links" ? <Links id={id} links={d.links} /> : <Notes d={d} readOnly={readOnly} />}
      </div>
    </div>
  );
}

const who = (t: T, c: ClaimRow) => c.source ?? t(`maker.${c.maker}`);
const period = (t: T, c: ClaimRow) => act.periodText(t, c.period);

/** Opens an address given by a source. The engine refuses any other. */
function OpenValue({ claims }: { claims: ClaimRow[] }) {
  const t = useT();
  const c = claims.find((x) => x.maker === "source" && x.page === null && !x.imported && x.value !== null && isWebPage(x.value));
  return c ? <button type="button" className="quiet" data-open={c.property} aria-haspopup="dialog" onClick={() => void act.openClaim(c.id)}>{t("page.open")}</button> : null;
}

/** Verdicts per source, never combined into one score. */
function Verdicts({ claims, looks }: { claims: ClaimRow[]; looks: RunRow[] }) {
  const t = useT();
  const list = useMemo(() => verdicts(claims), [claims]);
  const empty = looks.filter((r) => r.outcome === "nothing_found" || r.outcome === "could_not_check");
  if (!list.length && !empty.length) return null;
  return (
    <section className="fact" id="verdicts">
      {list.length ? <h3>{t("verdict.title")}</h3> : null}
      {list.map((v) => (
        <div className="ev" key={v.source}>
          <div><b>{v.source}</b> <span className="small muted">{t("verdict.asked", { day: t.day(v.at) })}</span></div>
          {[...v.says].map(([property, by]) => (
            <div key={property}>
              {t.named("property", property)}: <b>{[...new Set(by.map((c) => c.value))].join(", ")}</b>
              {[...new Set(by.map((c) => period(t, c)).filter(Boolean))].map((p) => <span className="small muted" key={p}> {p}</span>)}
            </div>
          ))}
        </div>
      ))}
      {empty.length ? <h3>{t("verdict.none")}</h3> : null}
      {empty.map((r) => (
        <div className="ev" key={r.id}>
          <div className="row"><b>{r.source_name}</b><OutcomeTag of={r.outcome} /></div>
          <div className="small muted wrap">{r.page ? t("evidence.page", { page: r.page }) + ", " + t.day(r.started) : t("verdict.asked", { day: t.day(r.started) })}{r.problem ? `. ${t(`problem.${r.problem}`)}` : ""}</div>
        </div>
      ))}
      <p className="small muted">{t("verdict.text")}</p>
    </section>
  );
}

/** Shared infrastructure notice, or a suggestion to mark it. */
function Shared({ d, readOnly }: { d: EntityDetails; readOnly: boolean }) {
  const t = useT();
  const entities = useApp((s) => s.entities);
  const { shared, id } = d.entity;
  const names = useMemo(() => (shared ? 0 : namesAt(d.entity, d.links, entities)), [d, entities, shared]);
  // Don't ask again after "no".
  const refused = d.claims.some((c) => c.maker === "user" && c.property === USED_BY_MANY && isNot(c));
  if (!shared && (names < MANY_NAMES || refused)) return null;
  return (
    <div className="note warn" id="shared">
      <p>{shared ? t("shared.text") : t("shared.maybe", { count: names })}</p>
      {readOnly ? null : <button type="button" className="btn" onClick={() => void act.setShared(id, d.claims, !shared)}>{t(shared ? "shared.unmark" : "shared.mark")}</button>}
    </div>
  );
}

function Info({ d, readOnly }: { d: EntityDetails; readOnly: boolean }) {
  const t = useT();
  const { support } = d.entity;
  const list = useMemo(() => facts(d.claims), [d]);
  const [tag, setTag] = useState("");
  const id = d.entity.id;
  // Same rule as on the map: the user's value, otherwise the least precise one.
  const levels = d.claims.filter((c) => c.property === "precision");
  const own = levels.findLast((c) => c.maker === "user");
  const level = own ? own.value : PRECISIONS.findLast((l) => levels.some((c) => c.value === l));
  return (
    <>
      <Shared d={d} readOnly={readOnly} />
      <MaybeSame id={id} type={d.entity.type} />
      {d.entity.type === "username" ? <CommonNames names={[d.entity.display]} /> : null}
      {d.claims.some((c) => c.property === MATCH) ? <p className="note warn" id="possible">{t("match.possible")}</p> : null}
      <dl>
        <dt>{t("details.confidence")}</dt><dd><Sure of={support.confidence} /></dd>
        <dt>{t("details.sources")}</dt><dd>{t("details.sources_n", { count: support.sources })}, {t("details.origins_n", { count: support.origins })}</dd>
        <dt>{t("details.links")}</dt><dd className="num">{t.number(d.links.length)}</dd>
        {d.entity.type === "location" && /^-?[\d.]+, -?[\d.]+$/.test(d.entity.value) ? (
          <>
            <dt><label htmlFor="precision">{t("property.precision")}</label></dt>
            <dd>
              <select id="precision" disabled={readOnly} value={level ?? ""} onChange={(e) => void act.setPrecision(id, d.claims, e.target.value as Precision)}>
                <option value="" disabled>{t("map.precision.unknown")}</option>
                {PRECISIONS.map((l) => <option key={l} value={l}>{t(`map.precision.${l}`)}</option>)}
              </select>
            </dd>
          </>
        ) : null}
        <dt>{t("details.tags")}</dt>
        <dd className="row">
          {d.tags.map((x) => (
            <span className="tag" key={x}>{x}
              {readOnly ? null : <button type="button" className="x" aria-label={t("details.untag", { tag: x })} onClick={() => void act.setTag([id], x, false)}><Icon name="close" /></button>}
            </span>
          ))}
          {readOnly ? null : (
            <form className="tagform" onSubmit={(e) => { e.preventDefault(); if (tag.trim()) void act.setTag([id], tag.trim(), true).then((ok) => ok && setTag("")); }}>
              <input type="text" name="tag" list="tags" autoComplete="off" value={tag} aria-label={t("details.add_tag")} placeholder={t("details.add_tag")} onChange={(e) => setTag(e.target.value)} />
              <datalist id="tags"><option value={t("tag.important")} /><option value={t("tag.follow_up")} /></datalist>
            </form>
          )}
        </dd>
      </dl>
      <Verdicts claims={d.claims} looks={d.looks} />
      {list.map((f) => (
        <section key={f.property} className="fact">
          <h3>{t.named("property", f.property)} {f.disagree ? <span className="tag warn">{t("details.disagree")}</span> : null}</h3>
          {f.values.map((v) => (
            <div className="ev" key={v.value}>
              <div className="val">{said(t, f.property, v.value)}</div>
              <OpenValue claims={v.claims} />
              <div className="small muted">{[...new Set(v.claims.map((c) => [who(t, c), t.day(c.fetched_at), period(t, c)].filter(Boolean).join(", ")))].join("; ")}</div>
            </div>
          ))}
        </section>
      ))}
      {d.merges.length ? (
        <section className="fact">
          <h3>{t("details.merged")}</h3>
          {d.merges.map((m) => (
            <div className="ev" key={m.id}>
              <div className="val">{m.display}</div>
              {m.reason ? <div className="small muted">{m.reason}</div> : null}
              <button type="button" className="quiet" disabled={readOnly} onClick={() => void act.unmerge(m.id)}>{t("details.unmerge")}</button>
            </div>
          ))}
        </section>
      ) : null}
      {readOnly ? null : (
        <div className="row acts">
          <button type="button" className="btn" onClick={() => set({ ask: { is: "fact", id } })}>{t("details.add_fact")}</button>
          {d.entity.shared || d.entity.type === "person" ? null : <button type="button" className="btn" onClick={() => void act.setShared(id, d.claims, true)}>{t("shared.mark")}</button>}
        </div>
      )}
    </>
  );
}

/** Claims with source, time, confidence and raw reply. */
function Evidence({ claims, readOnly, extra }: { claims: ClaimRow[]; readOnly: boolean; extra?: ReactNode }) {
  const t = useT();
  const [limit, setLimit] = useState(50);
  const list = claims.toSorted((a, b) => b.fetched_at - a.fetched_at);
  return (
    <>
      {extra}
      {list.slice(0, limit).map((c) => (
        <div className="ev" key={c.id}>
          <div className="row"><b>{who(t, c)}</b><Sure of={c.confidence} /></div>
          <div>{c.property ? `${t.named("property", c.property)}: ${said(t, c.property, c.value)}` : t("evidence.exists")}</div>
          <div className="small muted">
            {t.moment(c.fetched_at)}
            {c.origin ? `, ${t("evidence.origin", { origin: c.origin })}` : ""}
            {period(t, c) ? `, ${period(t, c)}` : ""}
          </div>
          {c.asked_with ? <div className="small muted wrap">{askedWith(t, c.asked_with)}</div> : null}
          {c.imported ? <div><span className="tag warn">{t("evidence.imported")}</span></div> : null}
          {c.page ? <div className="small muted wrap">{t("evidence.page", { page: c.page })}</div> : null}
          <div className="row">
            {c.capture === null ? null : <button type="button" className="quiet" onClick={() => set({ ask: { is: "seen", capture: c.capture as number } })}>{t("capture.show")}</button>}
            {c.has_reply ? <Reply claim={c.id} copied={c.page !== null} /> : null}
            {readOnly ? null : c.maker === "user"
              ? <button type="button" className="quiet" onClick={() => void act.deleteClaim(c.id)}>{t("evidence.remove")}</button>
              : c.run === null ? null : <button type="button" className="quiet" onClick={() => void act.withdraw(c.run as number)}>{t(c.page ? "evidence.withdraw_page" : c.imported ? "evidence.withdraw_import" : "evidence.withdraw")}</button>}
          </div>
        </div>
      ))}
      {list.length > limit ? <button type="button" className="btn" onClick={() => setLimit(limit + 200)}>{t("more", { count: list.length - limit })}</button> : null}
    </>
  );
}

function Reply({ claim, copied }: { claim: number; copied: boolean }) {
  const t = useT();
  const [text, setText] = useState<string | null>(null);
  const [cut, setCut] = useState(false);
  const toggle = () => {
    if (text !== null) return setText(null);
    void act.attempt(async () => {
      const r = await act.call({ op: "claim.reply", args: { claim } });
      let shown = r.text;
      try { shown = JSON.stringify(JSON.parse(r.text), null, 2); } catch { /* not every reply is JSON, and a cut one no longer is */ }
      setText(shown);
      setCut(r.cut);
    });
  };
  return (
    <>
      <button type="button" className="quiet" aria-expanded={text !== null} onClick={toggle}>{t(copied ? (text === null ? "evidence.show_quote" : "evidence.hide_quote") : text === null ? "evidence.show" : "evidence.hide")}</button>
      {text === null ? null : <pre tabIndex={0}>{text}{cut ? `\n… ${t("evidence.cut")}` : ""}</pre>}
    </>
  );
}

function Links({ id, links }: { id: number; links: LinkRow[] }) {
  const t = useT();
  const entities = useApp((s) => s.entities);
  const [limit, setLimit] = useState(100);
  if (!links.length) return <p className="muted">{t("links.none")}</p>;
  const groups = Map.groupBy(links.slice(0, limit), (l) => `${l.from === id ? ">" : "<"}${l.relation}`);
  return (
    <>
      {[...groups].map(([key, list]) => (
        <section className="fact" key={key}>
          <h3>{key[0] === ">" ? `${t.named("relation", key.slice(1))} …` : `… ${t.named("relation", key.slice(1))}`}</h3>
          {list.map((l) => {
            const other = entities.get(l.from === id ? l.to : l.from);
            return other ? (
              <div className="lrow" key={l.id}>
                <button type="button" className="grow clip" onClick={() => void act.visit(other.id)}><TypeIcon type={other.type} /> {other.display}</button>
                {other.shared ? <span className="tag warn">{t("shared.tag")}</span> : null}
                <button type="button" className="quiet" title={t(`confidence.${l.support.confidence}`)} aria-label={t("links.evidence", { name: other.display })} onClick={() => set({ line: [l.id] })}><LineSample of={l.support.confidence} /></button>
              </div>
            ) : null;
          })}
        </section>
      ))}
      {links.length > limit ? <button type="button" className="btn" onClick={() => setLimit(limit + 500)}>{t("more", { count: links.length - limit })}</button> : null}
    </>
  );
}

function Notes({ d, readOnly }: { d: EntityDetails; readOnly: boolean }) {
  const t = useT();
  const [text, setText] = useState("");
  return (
    <>
      {d.notes.map((n) => (
        <div className="ev" key={n.id}>
          <div className="val prose">{n.text}</div>
          <div className="small muted">{t.moment(n.at)} {readOnly ? null : <button type="button" className="quiet" onClick={() => void act.deleteNote(n.id)}>{t("delete")}</button>}</div>
        </div>
      ))}
      {readOnly ? (d.notes.length ? null : <p className="muted">{t("notes.none")}</p>) : (
        <form onSubmit={(e) => { e.preventDefault(); if (text.trim()) void act.addNote(d.entity.id, text.trim()).then((ok) => ok && setText("")); }}>
          <textarea name="note" rows={4} value={text} aria-label={t("notes.new")} placeholder={t("notes.placeholder")} onChange={(e) => setText(e.target.value)} />
          <button type="submit" className="btn" disabled={!text.trim()}>{t("notes.add")}</button>
        </form>
      )}
    </>
  );
}

function LineDetails({ ids }: { ids: number[] }) {
  const t = useT();
  const links = useApp((s) => s.links);
  const entities = useApp((s) => s.entities);
  const readOnly = useApp((s) => s.info?.read_only ?? true);
  const [at, setAt] = useState(0);
  const link = links.get(ids[Math.min(at, ids.length - 1)] ?? -1);
  const [claims, setClaims] = useState<ClaimRow[]>([]);
  const edition = useApp((s) => s.edition);
  useEffect(() => {
    if (!link) return;
    let current = true;
    act.call({ op: "link.claims", args: { link: link.id } }).then((c) => current && setClaims(c), () => current && setClaims([]));
    return () => { current = false; };
  }, [link, edition]);
  const from = link && entities.get(link.from);
  const to = link && entities.get(link.to);
  if (!link || !from || !to) return <div id="info"><p className="muted">{t("details.select")}</p></div>;
  return (
    <div id="info">
      {ids.length > 1 ? (
        <Pager at={at} of={ids.length} onGo={setAt} />
      ) : null}
      <h2>{t.named("relation", link.relation)}</h2>
      {[from, to].map((e, i) => (
        <button type="button" key={i === 0 ? "from" : "to"} className="lrow" onClick={() => void act.visit(e.id)}><span className="muted end-of">{t(i === 0 ? "links.from" : "links.to")}</span><TypeIcon type={e.type} /><span className="clip">{e.display}</span></button>
      ))}
      {from.shared || to.shared ? <p className="note warn">{t("shared.link", { name: (from.shared ? from : to).display })}</p> : null}
      {link.relation === "possible_match" ? <p className="note warn" id="possible">{t("match.possible")}</p> : null}
      <Evidence claims={claims} readOnly={readOnly} extra={
        <div className="row acts">
          <Sure of={link.support.confidence} />
          {readOnly ? null : (
            <>
              {link.support.confidence === "confirmed" ? null : <button type="button" className="btn" onClick={() => void act.relate(link.from, link.to, link.relation, "confirmed")}>{t("links.confirm")}</button>}
              <button type="button" className="btn" onClick={() => void act.deleteLink(link.id)}>{t("links.delete")}</button>
            </>
          )}
        </div>
      } />
    </div>
  );
}

function Pager({ at, of, onGo }: { at: number; of: number; onGo: (n: number) => void }) {
  const t = useT();
  return (
    <div className="row">
      <button type="button" className="quiet" disabled={at === 0} onClick={() => onGo(at - 1)}>{t("links.previous")}</button>
      <span className="num">{t("links.at", { at: at + 1, of })}</span>
      <button type="button" className="quiet" disabled={at >= of - 1} onClick={() => onGo(at + 1)}>{t("links.next")}</button>
    </div>
  );
}

function Many({ ids }: { ids: ReadonlySet<number> }) {
  const t = useT();
  const s = useApp();
  const [find, setFind] = useState("");
  const list = useMemo(() => [...ids].flatMap((id) => s.entities.get(id) ?? []), [ids, s.entities]);
  const counts = Map.groupBy(list, (e) => e.type);
  const first = list[0];
  const key = first && shownOf(s).keyOf.get(first.id);
  const collection = key?.startsWith("c") && shownOf(s).nodes.find((n) => n.key === key)?.members.length === ids.size ? key : null;
  const wanted = find.trim().toLowerCase();
  const found = wanted ? list.filter((e) => e.display.toLowerCase().includes(wanted) || e.value.includes(wanted)) : list;
  const readOnly = s.info?.read_only ?? true;
  const all = [...ids];
  return (
    <div id="info">
      <h2>{collection && first ? t("many.collection", { type: t.named("type", first.type), count: ids.size }) : t("many.selected", { count: ids.size })}</h2>
      {collection ? null : <p className="muted">{[...counts].map(([type, e]) => `${t.named("type", type)}: ${t.number(e.length)}`).join(", ")}</p>}
      <div className="row acts">
        <button type="button" className="btn main" disabled={readOnly} aria-haspopup="menu" onClick={(ev) => {
          const r = ev.currentTarget.getBoundingClientRect();
          set({ menu: { x: r.left, y: r.bottom + 4, ids: all } });
        }}>{t("details.look_up")}</button>
        {collection ? <button type="button" className="btn" onClick={() => act.openCollection(collection)}>{t("many.open")}</button> : null}
        {ids.size === 2 ? <button type="button" className="btn" onClick={act.connectSelected}>{t("command.ways")}</button> : null}
        {ids.size === 2 && !readOnly ? (
          <>
            <button type="button" className="btn" onClick={() => set({ ask: { is: "relate", ids: [all[0] as number, all[1] as number] } })}>{t("many.link")}</button>
            {counts.size === 1 ? <button type="button" className="btn" onClick={() => set({ ask: { is: "merge", ids: [all[0] as number, all[1] as number] } })}>{t("many.merge")}</button> : null}
          </>
        ) : null}
        <button type="button" className="btn" disabled={readOnly} onClick={() => void act.deleteSelected()}>{t("delete")}</button>
      </div>
      <input type="search" name="find-inside" autoComplete="off" value={find} aria-label={t("many.search")} placeholder={t("many.search")} onChange={(e) => setFind(e.target.value)} />
      {found.slice(0, 200).map((e) => (
        <div className="lrow" key={e.id}>
          <button type="button" className="grow clip" onClick={() => act.select([e.id])}><TypeIcon type={e.type} /> {e.display}</button>
          {collection ? <button type="button" className="quiet" onClick={() => act.takeOut([e.id])}>{t("many.take_out")}</button> : null}
        </div>
      ))}
      {found.length > 200 ? <p className="muted">{t("many.rest", { count: found.length - 200 })}</p> : null}
    </div>
  );
}
