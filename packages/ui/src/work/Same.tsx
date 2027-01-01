import type { AccountPair, Apart, SamePair, SamePairs, Tied, Why } from "@osint/client";
import { useState } from "react";
import * as act from "../app/actions";
import { get, set, useApp } from "../app/state";
import { type T, useT } from "../app/text";
import type { Key } from "../i18n";
import { Dialog, Field, Sure } from "../parts/parts";
import { Entity, Line, useAnswer } from "./answer";
import { compare, isSame, type Line as Row } from "./compare";
import { sentence } from "./rule";

/** Reasons against a match. */
const AGAINST: ReadonlySet<Why> = new Set<Why>(["born_differs", "country_differs", "other_number", "common_name", "one_word", "part_missing", "initial"]);
/** Shown separately or not at all. */
const OWN: ReadonlySet<Why> = new Set<Why>(["alias", "weak_alias", "same_number", "like_number", "other_number", "same_neighbour"]);
const word = (t: T, w: Why) => t((OWN.has(w) ? `same.${w}` : `match.${w}`) as Key);
const words = (t: T, why: Why[]) => why.map((w) => word(t, w)).join(", ");
/** Reasons for and against a pair. */
const sides = (why: Why[]) => [why.filter((w) => !AGAINST.has(w)), why.filter((w) => AGAINST.has(w))] as const;

const ties = (t: T, why: Tied[]) => why.map((w) => t(`owner.${w}`)).join(", ");
/** Confirming adds a link and doesn't merge the accounts. */
const sameOwner = (p: AccountPair) => act.relate(p.one, p.other, "same_owner", "confirmed");

/** Other types are identical by value. */
const isNamed = (type: string | undefined) => type === "person" || type === "company";

// Shared by several components, cached per edition of the case.
let last: { edition: number; answer: Promise<SamePairs> } | null = null;
function pairs(): Promise<SamePairs> {
  const { edition } = get();
  if (last?.edition === edition) return last.answer;
  const answer = act.call({ op: "same.list" });
  last = { edition, answer };
  answer.catch(() => { last = null; });
  return answer;
}

export const ask = (ids: [number, number], why: Why[] = []) => set({ ask: { is: "merge", ids, why } });

/** Possible duplicates. */
export function Same() {
  const t = useT();
  const entities = useApp((s) => s.entities);
  const readOnly = useApp((s) => s.info?.read_only ?? true);
  const answer = useAnswer(pairs, "");
  if (answer === "failed") return <div id="info"><p className="muted">{t("insights.failed")}</p></div>;
  const there = (p: { one: number; other: number }) => entities.has(p.one) && entities.has(p.other);
  const items = answer?.items.filter(there) ?? [];
  const accounts = answer?.accounts.filter(there) ?? [];
  const apart = answer?.apart.filter(there) ?? [];
  return (
    <div id="info" className="ways insights same" aria-busy={!answer}>
      <h2>{t("same.title")}</h2>
      {accounts.length && !items.length ? null : <p className="note">{t("same.caution")}</p>}
      {answer ? (
        <>
          {items.length ? items.map((p) => <Pair key={`${p.one} ${p.other}`} of={p} readOnly={readOnly} />) : accounts.length ? null : <p className="muted" id="no-same">{t("same.none")}</p>}
          {answer.more ? <p className="small muted">{t("same.more", { count: answer.more })}</p> : null}
          {accounts.length ? (
            <section id="owners-of-accounts">
              <h3>{t("owner.title")}</h3>
              <p className="note">{t("owner.caution")}</p>
              {accounts.map((p) => <Accounts key={`${p.one} ${p.other}`} of={p} readOnly={readOnly} />)}
              {answer.more_accounts ? <p className="small muted">{t("owner.more", { count: answer.more_accounts })}</p> : null}
            </section>
          ) : null}
          {apart.length ? (
            <details id="apart">
              <summary>{t("same.apart", { count: apart.length })}</summary>
              {apart.map((a) => <NotSame key={`${a.one} ${a.other}`} of={a} readOnly={readOnly} />)}
            </details>
          ) : null}
        </>
      ) : null}
    </div>
  );
}

function Pair({ of, readOnly }: { of: SamePair; readOnly: boolean }) {
  const t = useT();
  const entities = useApp((s) => s.entities);
  const [asks, setAsks] = useState(false);
  const [a, b] = [entities.get(of.one), entities.get(of.other)];
  if (!a || !b) return null;
  const [pro, contra] = sides(of.why);
  // Matching name, if it isn't shown above.
  const by = [...new Set([[a, of.one_name], [b, of.other_name]].flatMap(([e, name]) => (typeof e === "object" && e.display !== name ? [name as string] : [])))];
  return (
    <section className="way">
      <Entity of={a} />
      <Entity of={b} />
      <p className="small"><b>{t("same.score", { score: of.score })}</b>{pro.length ? `: ${words(t, pro)}` : ""}</p>
      {by.length ? <p className="small muted wrap">{t("same.by", { name: by.join(", ") })}</p> : null}
      {contra.length ? <p className="small muted">{t("same.but", { why: words(t, contra) })}</p> : null}
      <div className="row acts">
        <button type="button" className="btn" onClick={() => ask([of.one, of.other], of.why)}>{t("same.compare")}</button>
        {readOnly ? null : <button type="button" className="btn" aria-expanded={asks} onClick={() => setAsks(!asks)}>{t("same.reject")}</button>}
      </div>
      {asks ? <Line label={t("same.reason")} yes={t("same.reject_yes")} optional onDone={(reason) => void act.setApart(of.one, of.other, reason).then((ok) => { if (ok) setAsks(false); })} /> : null}
    </section>
  );
}

function Accounts({ of, readOnly }: { of: AccountPair; readOnly: boolean }) {
  const t = useT();
  const entities = useApp((s) => s.entities);
  const [a, b] = [entities.get(of.one), entities.get(of.other)];
  if (!a || !b) return null;
  return (
    <section className="way">
      <Entity of={a} />
      <Entity of={b} />
      <p className="small"><Sure of={of.confidence} /> {ties(t, of.why)}</p>
      {readOnly ? null : <OwnerButtons of={of} />}
    </section>
  );
}

function OwnerButtons({ of }: { of: AccountPair }) {
  const t = useT();
  const [asks, setAsks] = useState(false);
  return (
    <>
      <div className="row acts">
        <button type="button" className="btn" onClick={() => void sameOwner(of)}>{t("owner.accept")}</button>
        <button type="button" className="btn" aria-expanded={asks} onClick={() => setAsks(!asks)}>{t("owner.reject")}</button>
      </div>
      {asks ? <Line label={t("same.reason")} yes={t("same.reject_yes")} optional onDone={(reason) => void act.setApart(of.one, of.other, reason).then((ok) => { if (ok) setAsks(false); })} /> : null}
    </>
  );
}

function NotSame({ of, readOnly }: { of: Apart; readOnly: boolean }) {
  const t = useT();
  const entities = useApp((s) => s.entities);
  const both = [entities.get(of.one), entities.get(of.other)];
  return (
    <section className="way">
      {both.map((e) => (e ? <Entity key={e.id} of={e} /> : null))}
      <p className="small wrap">{of.reason ? t("insights.because", { day: t.day(of.at), reason: of.reason }) : t("same.since", { day: t.day(of.at) })}</p>
      {readOnly ? null : <div className="row acts"><button type="button" className="btn" onClick={() => void act.unsetApart(of.one, of.other)}>{t("same.restore")}</button></div>}
    </section>
  );
}

/** Duplicate hint in the details of an entity. */
export function MaybeSame({ id, type }: { id: number; type: string }) {
  return isNamed(type) ? <Hint id={id} /> : type === "account" ? <OwnerHint id={id} /> : null;
}

function OwnerHint({ id }: { id: number }) {
  const t = useT();
  const entities = useApp((s) => s.entities);
  const readOnly = useApp((s) => s.info?.read_only ?? true);
  const answer = useAnswer(pairs, "");
  const mine = answer && answer !== "failed" ? answer.accounts.filter((p) => p.one === id || p.other === id) : [];
  const best = mine[0];
  const other = best && entities.get(best.one === id ? best.other : best.one);
  if (!other) return null;
  return (
    <div className="note" id="maybe-owner">
      <p className="wrap">{t("owner.maybe", { name: other.display })} <span className="muted">{t(`confidence.${best.confidence}`)}: {ties(t, best.why)}.</span></p>
      {readOnly ? null : <OwnerButtons key={`${best.one} ${best.other}`} of={best} />}
      {mine.length > 1 ? <button type="button" className="quiet" onClick={() => act.work({ is: "same" })}>{t("same.all", { count: mine.length })}</button> : null}
    </div>
  );
}

function Hint({ id }: { id: number }) {
  const t = useT();
  const entities = useApp((s) => s.entities);
  const answer = useAnswer(pairs, "");
  const mine = answer && answer !== "failed" ? answer.items.filter((p) => p.one === id || p.other === id) : [];
  const best = mine[0];
  const other = best && entities.get(best.one === id ? best.other : best.one);
  if (!other) return null;
  return (
    <div className="note" id="maybe-same">
      <p>{t("same.maybe", { name: other.display })} <span className="muted">{t("same.score", { score: best.score })}: {words(t, best.why)}.</span></p>
      <div className="row">
        <button type="button" className="btn" onClick={() => ask([best.one, best.other], best.why)}>{t("same.compare")}</button>
        {mine.length > 1 ? <button type="button" className="quiet" onClick={() => act.work({ is: "same" })}>{t("same.all", { count: mine.length })}</button> : null}
      </div>
    </div>
  );
}

const SHOWN = 6;

/** Side by side comparison. */
export function Merge({ ids, why }: { ids: [number, number]; why: Why[] }) {
  const t = useT();
  const entities = useApp((s) => s.entities);
  const readOnly = useApp((s) => s.info?.read_only ?? true);
  const [keep, setKeep] = useState(ids[0]);
  const reasons = sentence(words(t, sides(why)[0]));
  const [reason, setReason] = useState(reasons);
  const answer = useAnswer(() => Promise.all(ids.map((entity) => act.call({ op: "entity.get", args: { entity } }))), ids.join());
  const both = answer && answer !== "failed" ? answer : null;
  const lines = both?.[0] && both[1] ? compare(both[0], both[1], entities) : [];
  const other = ids.find((i) => i !== keep) as number;
  const close = () => set({ ask: null });
  const merge = async () => {
    if (readOnly || !await act.merge(keep, other, reason.trim())) return;
    close();
    // Continue with the next suggestion.
    const { finding, findingOpen } = get();
    if (!(finding?.is === "same" && findingOpen)) act.select([keep]);
  };
  // The prefilled reason is for a match, so don't use it for the opposite.
  const reject = async () => { if (await act.setApart(ids[0], ids[1], reason === reasons ? "" : reason.trim())) close(); };
  const contra = sides(why)[1];
  return (
    <Dialog wide title={t("merge.title")} onClose={close} onSubmit={() => void merge()}
      actions={
        <>
          <button type="button" className="btn" onClick={close}>{t("cancel")}</button>
          {readOnly ? null : (
            <>
              {isNamed(entities.get(ids[0])?.type) ? <button type="button" className="btn" id="not-same" onClick={() => void reject()}>{t("same.reject")}</button> : null}
              <button type="submit" className="btn main" disabled={!both}>{t("merge.save")}</button>
            </>
          )}
        </>
      }>
      <p>{t("merge.text")}</p>
      {contra.length ? <p className="note warn">{t("same.but", { why: words(t, contra) })}</p> : null}
      <div className="compare" role="region" aria-label={t("merge.table")} tabIndex={0} aria-busy={!answer}>
        <table>
          <thead>
            <tr>
              <th scope="col">{t("merge.keep")}</th>
              {ids.map((i) => (
                <th scope="col" key={i}>
                  <label className="opt"><input type="radio" name="keep" disabled={readOnly} checked={keep === i} onChange={() => setKeep(i)} /><span>{entities.get(i)?.display}</span></label>
                </th>
              ))}
            </tr>
          </thead>
          <tbody>
            {lines.map((l) => (
              <tr key={`${l.is} ${l.of}`}>
                <th scope="row">{label(t, l)}</th>
                {l.sides.map((values, i) => <td key={ids[i]}><Values of={values} line={l} /></td>)}
              </tr>
            ))}
          </tbody>
        </table>
        {answer === "failed" ? <p className="muted">{t("ways.gone")}</p> : null}
      </div>
      {readOnly ? null : (
        <Field label={t("merge.reason")} hint={t("merge.reason_hint")}>
          <input type="text" name="reason" autoComplete="off" value={reason} onChange={(e) => setReason(e.target.value)} />
        </Field>
      )}
    </Dialog>
  );
}

const label = (t: T, { is, of }: Row) =>
  is === "name" ? t("merge.names") : is === "number" ? t("merge.number") : is === "source" ? t("details.sources")
    : is === "property" ? t.named("property", of) : of[0] === ">" ? `${t.named("relation", of.slice(1))} …` : `… ${t.named("relation", of.slice(1))}`;

function Values({ of, line }: { of: string[]; line: Row }) {
  const t = useT();
  if (!of.length) return <span className="muted" aria-label={t("merge.nothing")}>–</span>;
  // Common items are always listed, never just counted.
  const list = of.toSorted((a, b) => Number(isSame(line, b)) - Number(isSame(line, a)));
  return (
    <ul>
      {list.slice(0, SHOWN).map((v, i) => (
        <li key={`${v} ${i}`}>{isSame(line, v) ? <><b>{v}</b> <span className="tag">{t("merge.both")}</span></> : v}</li>
      ))}
      {list.length > SHOWN ? <li className="muted">{t("merge.more", { count: list.length - SHOWN })}</li> : null}
    </ul>
  );
}
