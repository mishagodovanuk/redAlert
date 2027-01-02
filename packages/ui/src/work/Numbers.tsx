// Register numbers a lookup uses.
import type { AskedWith, KnownNumber } from "@osint/client";
import { useState } from "react";
import * as act from "../app/actions";
import { type Ask, set, useApp } from "../app/state";
import { type T, useT } from "../app/text";
import { Dialog, Sure } from "../parts/parts";

const close = () => set({ ask: null });

/** E.g. `LEI number 5299…` for `lei:5299…`. */
export function numberText(t: T, number: string): string {
  const at = number.indexOf(":");
  return at < 0 ? number : `${t.named("property", number.slice(0, at))} ${number.slice(at + 1)}`;
}

function by(t: T, w: Pick<AskedWith, "by" | "by_user">): string {
  return [...w.by, ...(w.by_user ? [t("numbers.you")] : [])].join(", ");
}

/** Which number a lookup used and who stated it. */
export function askedWith(t: T, w: AskedWith): string {
  const number = numberText(t, w.number);
  const from = by(t, w);
  return from ? t("numbers.stated", { number, by: from }) : t("numbers.joined", { number });
}

/** Several numbers of one register are stated about an entity. */
export function PickNumber({ ask }: { ask: Extract<Ask, { is: "number" }> }) {
  const t = useT();
  const entity = useApp((s) => s.entities.get(ask.entity));
  const [picked, setPicked] = useState<string | null>(null);
  const go = () => {
    if (!picked) return;
    close();
    void act.runWith(ask, picked);
  };
  return (
    <Dialog title={t("numbers.title", { name: entity?.display ?? "", source: ask.name })} onClose={close} onSubmit={go} actions={
      <>
        <button type="button" className="btn" onClick={close}>{t("cancel")}</button>
        <button type="submit" className="btn main" disabled={!picked}>{t("numbers.go")}</button>
      </>
    }>
      <p>{t("numbers.text")}</p>
      <ul className="cands">
        {ask.numbers.map(({ with: w, stated }: KnownNumber) => (
          <li key={w.number}>
            <label className="chk">
              <input type="radio" name="number" value={w.number} checked={picked === w.number} onChange={() => setPicked(w.number)} />
              <span>
                <b>{numberText(t, w.number)}</b> <Sure of={w.confidence} />
                <span className="facts"><span className="muted">{stated ? t("numbers.by", { by: by(t, w) }) : t("numbers.own")}</span></span>
              </span>
            </label>
          </li>
        ))}
      </ul>
      <p className="small muted">{t("numbers.note")}</p>
    </Dialog>
  );
}
