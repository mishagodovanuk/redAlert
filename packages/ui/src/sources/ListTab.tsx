// Search rules and state of a downloaded list.
import { useEffect, useState } from "react";
import type { ListState } from "@osint/client";
import * as act from "../app/actions";
import { set, useApp } from "../app/state";
import { useT } from "../app/text";
import { Choice, Flaws, Num, Pairs, Text, useForm, Words } from "./form";
import { isOld, listDay } from "./lists";
import { blankName, write } from "./record";

export function ListTab() {
  const t = useT();
  const id = useApp((s) => s.editing);
  const { record, change } = useForm();
  const [shape, setShape] = useState(0);
  const names = record.list?.names ?? [];
  const byName = record.list?.compare !== "value";
  return (
    <>
      {id ? <Saved id={id} /> : null}
      <Choice at="list.compare" label={t("list.compare")} hint={t(byName ? "list.compare_name_hint" : "list.compare_value_hint")} options={[["name", t("list.compare_name")], ["value", t("list.compare_value")]]} />
      <Words at="list.entries" label={t("list.entries")} hint={t("list.entries_hint", { example: "list/people/person" })} mono />
      <h3>{t(byName ? "list.names" : "list.values")}</h3>
      <small className="muted block">{t("list.names_hint")}</small>
      {names.map((_, i) => (
        <section key={`${shape} ${i}`} className="maprow" aria-label={t("edit.rule_n", { number: i + 1 })} data-field={`list.names[${i}]`}>
          <div className="row"><h3 className="grow">{t("edit.rule_n", { number: i + 1 })}</h3>
            <button type="button" className="quiet" onClick={() => { change((r) => write(r, "list.names", names.toSpliced(i, 1))); setShape(shape + 1); }}>{t("edit.rule_remove")}</button>
          </div>
          <div className="two">
            <Text at={`list.names[${i}].each`} label={t("edit.rows")} mono />
            <Text at={`list.names[${i}].value`} label={t("edit.value")} mono />
            <Choice at={`list.names[${i}].means`} label={t("list.means")} options={(["name", "alias", "weak_alias"] as const).map((m) => [m, t(`list.means_${m}`)])} />
            <Text at={`list.names[${i}].join`} label={t("edit.join")} hint={t("edit.join_hint")} optional mono />
          </div>
        </section>
      ))}
      {names.length ? null : <Flaws at="list.names" />}
      <button type="button" className="btn" onClick={() => change((r) => write(r, "list.names", [...names, blankName()]))}>{t("edit.rule_add")}</button>
      <div className="gap" />
      <Text at="list.about" label={t("list.about")} hint={t("list.about_hint")} optional mono />
      <Pairs at="list.types" label={t("list.types")} hint={t("list.types_hint")} add={t("list.types_add")} name={t("list.types_name")} value={t("table.type")} />
      <div className="two">
        <Text at="list.born" label={t("list.born")} hint={t("list.moves")} optional mono />
        <Text at="list.country" label={t("list.country")} hint={t("list.moves")} optional mono />
        <Text at="list.dated" label={t("list.dated")} hint={t("list.dated_hint")} optional mono />
        <Num at="list.least" label={t("list.least")} hint={t("list.least_hint")} max={100} />
      </div>
    </>
  );
}

function Saved({ id }: { id: string }) {
  const t = useT();
  const unsaved = useApp((s) => s.unsaved);
  const { record } = useForm();
  const [state, setState] = useState<ListState | null>(null);
  const [busy, setBusy] = useState(false);
  useEffect(() => {
    let current = true;
    act.call({ op: "list.state", args: { sources: [id] } }).then(([s]) => current && setState(s ?? null), () => {});
    return () => { current = false; };
  }, [id, unsaved]);
  const update = () => act.attempt(async () => {
    setBusy(true);
    try {
      setState(await act.call({ op: "list.update", args: { source: id } }));
    } finally {
      setBusy(false);
    }
  });
  if (!state) return null;
  const { list, problem, detail } = state;
  return (
    <section className={list && (problem || isOld(list, Date.now())) ? "note warn" : "note"} id="saved-list" aria-busy={busy}>
      <div aria-live="polite">
        {list ? (
          <>
            <p><b>{t("list.saved", { count: list.entries })}</b> {t("list.saved_at", { moment: t.moment(list.fetched_at) })}{list.dated ? ` ${t("list.saved_dated", { day: listDay(list.dated) })}` : ""}</p>
            {isOld(list, Date.now()) ? <p>{t("list.old")}</p> : null}
          </>
        ) : <p>{t("list.none")}</p>}
        {problem ? <p>{t(list ? "list.failed_kept" : "list.failed")} {t(`problem.${problem}`)}{detail ? <span className="mono"> {detail}</span> : null}{" "}
          {(problem === "local_address" || problem === "key_not_approved") && detail ? <button type="button" className="quiet" onClick={() => set({ ask: { is: problem === "local_address" ? "local" : "key", source: id, name: record.name, address: detail, again: update } })}>{t("ask.review")}</button> : null}
        </p> : null}
      </div>
      <button type="button" className="btn" id="update-list" disabled={busy || unsaved} onClick={() => void update()}>{busy ? <><span className="spin" /> {t("list.updating")}</> : t(list ? "list.update" : "list.download")}</button>
      {unsaved ? <small>{t("list.save_first")}</small> : null}
    </section>
  );
}
