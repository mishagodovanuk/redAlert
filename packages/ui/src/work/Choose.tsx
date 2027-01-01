// Candidate picker for a name search.
import { useMemo, useState } from "react";
import * as act from "../app/actions";
import { type Ask, isShared, set, useApp } from "../app/state";
import { useT } from "../app/text";
import { Dialog } from "../parts/parts";

const close = () => set({ ask: null });
/** Show a filter from this many candidates. */
const LONG = 8;

export function Choose({ ask }: { ask: Extract<Ask, { is: "choose" }> }) {
  const t = useT();
  const { source, name, list } = ask;
  const entity = useApp((s) => s.entities.get(ask.entity));
  const shared = useApp((s) => s.sources.some((x) => x.id === source && entity && isShared(x, [entity.type])));
  const [picked, setPicked] = useState<ReadonlySet<number>>(new Set());
  const [text, setText] = useState("");
  const [busy, setBusy] = useState(false);
  const shown = useMemo(() => {
    const words = text.toLocaleLowerCase().split(/\s+/).filter(Boolean);
    return (list?.found ?? []).flatMap((c, at) => {
      const all = [c.name, c.id ?? "", ...c.facts.map(([, v]) => v), ...c.links.map(([, v]) => v)].join(" ").toLocaleLowerCase();
      return words.every((w) => all.includes(w)) ? [{ c, at }] : [];
    });
  }, [list, text]);
  const looked = entity?.display ?? "";
  const failed = list?.outcome === "could_not_check";
  const { problem = null, detail = null } = list ?? {};
  const again = () => act.askWho(source, name, ask.entity, true, ask.graph);

  const keep = async (which: number[], same: boolean) => {
    if (busy) return;
    setBusy(true);
    close();
    await act.pickWho(ask, which, same);
  };
  const tick = (at: number) => setPicked((old) => {
    const next = new Set(old);
    if (!next.delete(at)) next.add(at);
    return next;
  });
  const mine = [...picked];
  return (
    <Dialog wide={list === null || list.found.length > 0} title={t("choose.title", { name: looked })} onClose={close} onSubmit={() => { if (mine.length === 1) void keep(mine, true); }}
      actions={
        <>
          <button type="button" className="btn" autoFocus={!list} onClick={close}>{t("cancel")}</button>
          {failed ? <button type="button" className="btn" onClick={() => void again()}>{t("jobs.retry")}</button> : null}
          {list && !failed ? <button type="button" className="btn" id="none-of-them" onClick={() => void keep([], false)}>{t(list.found.length ? "choose.none" : "choose.note_it")}</button> : null}
          {list?.found.length ? (
            <>
              <button type="button" className="btn" id="add-apart" disabled={!mine.length} onClick={() => void keep(mine, false)}>{t("choose.apart")}</button>
              <button type="submit" className="btn main" disabled={mine.length !== 1}>{t("choose.same")}</button>
            </>
          ) : null}
        </>
      }>
      {list ? null : <p role="status"><span className="spin" /> {t("choose.asking", { source: name })}</p>}
      {problem ? (
        <p className="note warn" role="alert">
          {t(`problem.${problem}`)}{detail ? <span className="mono"> {detail}</span> : null}{" "}
          {(problem === "local_address" || problem === "key_not_approved") && detail ? (
            <button type="button" className="quiet" onClick={() => set({ ask: { is: problem === "local_address" ? "local" : "key", source, name, address: detail, again } })}>{t("ask.review")}</button>
          ) : null}
          {problem === "needs_key" || problem === "bad_key" ? <button type="button" className="quiet" onClick={() => set({ ask: null, page: "keys" })}>{t("nav.keys")}</button> : null}
        </p>
      ) : null}
      {list && !failed && !list.found.length ? <p>{t("choose.nobody", { source: name })}</p> : null}
      {list?.found.length ? (
        <>
          <p>{t("choose.text", { source: name, count: list.found.length })}</p>
          {list.found.length >= LONG ? <input type="search" name="find-candidate" autoComplete="off" value={text} aria-label={t("choose.find")} placeholder={t("choose.find")} onChange={(e) => setText(e.target.value)} /> : null}
          <ul className="cands">
            {shown.map(({ c, at }) => (
              <li key={at}>
                <label className="chk">
                  <input type="checkbox" checked={picked.has(at)} onChange={() => tick(at)} />
                  <span>
                    <b>{c.name}</b>{c.id ? <span className="mono muted"> {c.id}</span> : null}
                    <span className="facts">
                      {c.facts.map(([k, v]) => <span key={`${k} ${v}`}><span className="muted">{t.named("property", k)}</span> {v}</span>)}
                      {c.links.map(([k, v]) => <span key={`${k} ${v}`}><span className="muted">{t.named("relation", k)}</span> {v}</span>)}
                    </span>
                  </span>
                </label>
              </li>
            ))}
          </ul>
          {shown.length ? null : <p className="muted">{t("choose.no_match")}</p>}
          <p className="small muted">{t("choose.note")}</p>
        </>
      ) : null}
      {shared && !list ? <p className="note warn">{t("run.shared", { name })}</p> : null}
    </Dialog>
  );
}
