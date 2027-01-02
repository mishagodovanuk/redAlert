import { useEffect, useState } from "react";
import type { Offer, Updates as Found } from "@osint/client";
import * as act from "../app/actions";
import { useT } from "../app/text";
import { Dialog, Field } from "../parts/parts";
import { change, loadDefaults } from "./do";
import { atFirst, type Chosen, keyOf, lacking, taking } from "./offers";
import { textIn } from "./record";

/** Maximum size of a pack. */
const LARGEST = 16 * 1024 * 1024;

/** Updates of the default sources, recipes and rules. */
export function Updates({ close }: { close: () => void }) {
  const t = useT();
  const [found, setFound] = useState<Found | null>(null);
  const [chosen, setChosen] = useState<Chosen>(new Map());
  const [busy, setBusy] = useState(false);
  const look = async (args: { download?: boolean; file?: string }) => {
    setBusy(true);
    await act.attempt(async () => {
      const f = await act.call({ op: "update.check", args });
      setFound(f);
      setChosen(atFirst(f.offers));
    });
    setBusy(false);
  };
  useEffect(() => { void look({}); }, []);
  const offers = found?.offers ?? [];
  const fresh = offers.filter((o) => o.kind === "new");
  const known = offers.filter((o) => o.kind !== "new");
  const take = taking(offers, chosen);
  const go = async () => {
    if (!found || !take.length || busy) return;
    setBusy(true);
    const ok = await change(() => act.call({ op: "update.take", args: { number: found.number, take } }));
    await act.attempt(() => Promise.all([act.loadRecipes(), act.loadRules()]));
    setBusy(false);
    if (!ok) return void look({});
    act.say("say.updated", { count: take.length });
    close();
  };
  const choose = (list: Offer[], on: boolean) => {
    const next = new Map(chosen);
    for (const o of list) {
      if (on) next.set(keyOf(o), new Set(o.kind === "edited" ? o.fields.map((f) => f.field) : []));
      else next.delete(keyOf(o));
    }
    setChosen(next);
  };
  const chooseField = (o: Offer, field: string, on: boolean) => {
    const fields = new Set(chosen.get(keyOf(o)));
    if (on) fields.add(field);
    else fields.delete(field);
    const next = new Map(chosen);
    if (fields.size) next.set(keyOf(o), fields);
    else next.delete(keyOf(o));
    setChosen(next);
  };
  const some = fresh.filter((o) => chosen.has(keyOf(o))).length;
  const kind = (o: Offer) => (o.does ? t(`kind.${o.does}`) : t(o.of === "rule" ? "updates.rule" : "updates.recipe"));
  const lacks = (o: Offer) => {
    const names = lacking(o, chosen);
    return names.length ? <span className="tag warn">{t("updates.missing", { names: names.join(", ") })}</span> : null;
  };
  return (
    <Dialog wide title={t("updates.title")} onClose={close} onSubmit={() => void go()} actions={
      <>
        <button type="button" className="btn" disabled={busy} onClick={() => void loadDefaults().then(close)}>{t("library.defaults")}</button>
        <button type="button" className="btn" onClick={close}>{t("cancel")}</button>
        <button type="submit" className="btn main" disabled={!take.length || busy}>{t("updates.take", { count: take.length })}</button>
      </>
    }>
      <p>{t("updates.text")}</p>
      {found ? (
        <div className="updates" aria-live="polite">
          <p className="muted">{t("updates.pack", { number: found.number, day: t.day(Date.parse(`${found.made}T12:00`)) })}</p>
          {offers.length ? null : <p><b>{t("updates.none")}</b></p>}
          {known.map((o) => (
            <section key={keyOf(o)} className="offer">
              <label><input type="checkbox" checked={chosen.has(keyOf(o))} onChange={(e) => choose([o], e.target.checked)} /><b>{textIn(o.name, t.lang)}</b>{o.of === "source" ? null : <span className="tag">{kind(o)}</span>}
                {o.kind === "edited" ? <span className="tag warn">{t("updates.edited")}</span> : null}</label>
              {o.new_hosts.length ? <p><span className="tag warn">{t("updates.new_address")}</span> <span className="mono">{o.new_hosts.join(", ")}</span><br /><small>{t("updates.no_key")}</small></p> : null}
              {o.missing.length ? <p>{lacks(o)}</p> : null}
              {o.kind === "edited" ? <p className="muted small">{t("updates.edited_text")}</p> : null}
              <table className="plain">
                <thead><tr><th>{t("history.field")}</th><th>{t("updates.now")}</th><th>{t("updates.then")}</th></tr></thead>
                <tbody>{o.fields.map((f) => (
                  <tr key={f.field}>
                    <td className="mono">{o.kind === "edited"
                      ? <label><input type="checkbox" checked={chosen.get(keyOf(o))?.has(f.field) ?? false} onChange={(e) => chooseField(o, f.field, e.target.checked)} />{f.field}</label>
                      : f.field}</td>
                    <td className="mono"><div className="value">{f.before ?? "–"}</div></td><td className="mono"><div className="value">{f.after ?? "–"}</div></td>
                  </tr>
                ))}</tbody>
              </table>
            </section>
          ))}
          {fresh.length ? (
            <section className="offer">
              <label><input type="checkbox" ref={(e) => { if (e) e.indeterminate = some > 0 && some < fresh.length; }} checked={some === fresh.length} onChange={(e) => choose(fresh, e.target.checked)} /><b>{t("updates.new", { count: fresh.length })}</b></label>
              <details>
                <summary>{t("updates.list")}</summary>
                <div className="many">{fresh.map((o) => (
                  <label key={keyOf(o)}><input type="checkbox" checked={chosen.has(keyOf(o))} onChange={(e) => choose([o], e.target.checked)} />{textIn(o.name, t.lang)} <span className="muted small">{kind(o)}</span>{o.off ? <span className="tag">{t("updates.off")}</span> : null}{lacks(o)}</label>
                ))}</div>
              </details>
            </section>
          ) : null}
          {found.skipped.length ? <p className="note warn">{t("updates.skipped", { count: found.skipped.length })} <span className="mono">{found.skipped.join(", ")}</span></p> : null}
          <p className="muted small">{t("updates.deleted")}</p>
        </div>
      ) : busy ? <p className="muted" role="status">{t("updates.looking")}</p> : null}
      {found?.can_download ? <p><button type="button" className="btn" disabled={busy} onClick={() => void look({ download: true })}>{t("updates.download")}</button> <small>{t("updates.download_hint")}</small></p> : null}
      <Field label={t("updates.file")} hint={found && !found.can_download ? t("updates.no_place") : undefined}>
        <input type="file" name="pack" accept=".pack,.txt" disabled={busy} onChange={(e) => {
          const file = e.target.files?.[0];
          if (!file) return;
          if (file.size > LARGEST) return act.say("import.too_large", undefined, { bad: true });
          void file.text().then((text) => look({ file: text }));
        }} />
      </Field>
    </Dialog>
  );
}
