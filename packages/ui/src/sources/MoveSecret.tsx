import { useEffect, useMemo, useState } from "react";
import type { SourceRecord } from "@osint/client";
import * as act from "../app/actions";
import { useT } from "../app/text";
import { Dialog, Field } from "../parts/parts";
import { takeSecret } from "./record";

/** Offers to move a key from a field to the keychain. */
export function MoveSecret({ record, fields, close, keep, moved }: { record: SourceRecord; fields: string[]; close: () => void; keep: () => void; moved: (r: SourceRecord) => void }) {
  const t = useT();
  const found = useMemo(() => fields.map((f) => takeSecret(record, f)).find((m) => m !== null) ?? null, [record, fields]);
  const [name, setName] = useState(record.name);
  const [hosts, setHosts] = useState<string[]>([]);
  useEffect(() => {
    void act.attempt(async () => setHosts((await act.call({ op: "source.preview", args: { record } })).hosts));
  }, [record]);
  const usable = hosts.filter((h) => h.startsWith("https://") && !h.includes("{{"));
  const move = async () => {
    if (!found || !name.trim()) return;
    const credential = name.trim();
    const ok = await act.attempt(() => act.call({ op: "credential.add", args: { name: credential, secret: found.secret, hosts: usable } }));
    if (!ok) return;
    close();
    moved({ ...found.record, auth: { ...found.auth, credential, optional: false } });
  };
  return (
    <Dialog title={t("secret.title")} onClose={close} onSubmit={() => void move()} actions={
      <>
        <button type="button" className="btn" onClick={() => { close(); keep(); }}>{t("secret.not")}</button>
        <button type="button" className={found ? "btn" : "btn main"} onClick={close}>{t("secret.edit")}</button>
        {found ? <button type="submit" className="btn main" disabled={!name.trim() || !usable.length}>{t("secret.move")}</button> : null}
      </>
    }>
      <p>{fields.map((f) => <span className="mono wrap" key={f}>{f} </span>)}</p>
      <p>{t("secret.text")}</p>
      {found ? (
        <>
          <Field label={t("keys.name")}><input type="text" name="key-name" autoComplete="off" value={name} onChange={(e) => setName(e.target.value)} /></Field>
          <p><b>{t("keys.hosts")}</b><br />{usable.length ? <span className="mono">{usable.join(", ")}</span> : t("secret.no_address")}</p>
        </>
      ) : <p className="note">{t("secret.by_hand")}</p>}
    </Dialog>
  );
}
