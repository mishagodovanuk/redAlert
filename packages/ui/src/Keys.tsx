import { useCallback, useEffect, useState } from "react";
import type { CredentialList, CredentialRow, SourceRecord } from "@osint/client";
import * as act from "./app/actions";
import { get, set, useApp } from "./app/state";
import { useT } from "./app/text";
import { Dialog, Field } from "./parts/parts";
import { type KeyTest, tryKey } from "./sources/do";

/** Source that can use a key. */
type User = { id: string; enabled: boolean; record: SourceRecord };
type Editing = { row: CredentialRow | null; name: string };

/** Keys are write-only, the engine never returns them. */
export function Keys() {
  const t = useT();
  const keys = useApp((s) => s.keys);
  const [list, setList] = useState<CredentialList | null>(null);
  const [editing, setEditing] = useState<Editing | null>(null);
  const [users, setUsers] = useState<User[]>([]);
  const [tests, setTests] = useState<ReadonlyMap<string, KeyTest | "running" | null>>(new Map());
  const load = useCallback(() => act.attempt(async () => {
    setList(await act.call({ op: "credential.list" }));
    await act.loadSources();
    const found = await Promise.all(get().sources.filter((s) => s.credential).map(async (s) =>
      ({ id: s.id, enabled: s.enabled, record: (await act.call({ op: "source.get", args: { source: s.id } })).record })));
    setUsers(found);
  }), []);
  useEffect(() => { void load(); }, [load]);
  const usersOf = (name: string) => users.filter((u) => u.record.auth?.credential === name);
  const waiting = [...Map.groupBy(users.filter((u) => u.enabled && u.record.auth && !keys.has(u.record.auth.credential)), (u) => u.record.auth?.credential ?? "")]
    .map(([name, by]) => ({ name, by, optional: by.every((u) => u.record.auth?.optional) }))
    .toSorted((a, b) => Number(a.optional) - Number(b.optional) || a.name.localeCompare(b.name));
  const test = async (c: CredentialRow) => {
    const result = (r: KeyTest | "running" | null) => setTests((m) => new Map(m).set(c.id, r));
    result("running");
    let got: KeyTest | null = null;
    // Errors of the test itself are handled by `attempt`.
    const ran = await act.attempt(async () => { got = await tryKey(usersOf(c.name)); });
    if (ran) result(got);
    else setTests((m) => new Map([...m].filter(([id]) => id !== c.id)));
  };
  const said = (c: CredentialRow) => {
    const r = tests.get(c.id);
    if (r === undefined) return null;
    if (r === null) return <small className="block">{t("keys.no_test")}</small>;
    if (r === "running") return <small className="block muted">{t("keys.testing")}</small>;
    if (r.is === "works") return <small className="block ok">{t("keys.works", { name: r.source })}</small>;
    if (r.is === "wrong") return <small className="block err">{t("keys.wrong", { name: r.source })}</small>;
    return <small className="block">{t("keys.unclear", { name: r.source })}{r.problem ? ` ${t(`problem.${r.problem}`)}` : ""}</small>;
  };
  const remove = (c: CredentialRow) => set({
    ask: {
      is: "confirm", title: "keys.delete_title", text: "keys.delete_text", yes: "delete", danger: true, values: { name: c.name },
      run: async () => {
        await act.attempt(() => act.call({ op: "credential.delete", args: { credential: c.id } }));
        await load();
      }
    }
  });
  return (
    <div className="pg">
      <main id="keys">
        <div className="head"><h1>{t("nav.keys")}</h1><button type="button" className="btn main" id="new-key" onClick={() => setEditing({ row: null, name: "" })}>{t("keys.add")}</button></div>
        <p className="note">{t("keys.text")}</p>
        {list && !list.lasting ? <p className="note warn">{t("keys.not_lasting")}</p> : null}
        {list?.credentials.length ? (
          <table className="plain">
            <thead><tr><th>{t("edit.name")}</th><th>{t("keys.hosts")}</th><th>{t("keys.used_by")}</th><th>{t("library.status")}</th><th /></tr></thead>
            <tbody>
              {list.credentials.map((c) => (
                <tr key={c.id}>
                  <td><b>{c.name}</b></td>
                  <td className="mono">{c.hosts.map((h) => <div key={h}>{h}</div>)}</td>
                  <td>{usersOf(c.name).map((u) => u.record.name).join(", ") || "–"}{c.together || usersOf(c.name).length < 2 ? null : <small className="block muted">{t("keys.apart")}</small>}</td>
                  <td><span className={c.has_key ? "tag ok" : "tag warn"}>{t(c.has_key ? "keys.there" : "keys.missing")}</span><div aria-live="polite">{said(c)}</div></td>
                  <td><div className="row end-row">{c.has_key && usersOf(c.name).length ? <button type="button" className="btn" disabled={tests.get(c.id) === "running"} aria-label={`${t("keys.test")}: ${c.name}`} onClick={() => void test(c)}>{t("keys.test")}</button> : null}<button type="button" className="btn" aria-label={`${t("library.edit")}: ${c.name}`} onClick={() => setEditing({ row: c, name: c.name })}>{t("library.edit")}</button><button type="button" className="btn danger" aria-label={`${t("delete")}: ${c.name}`} onClick={() => remove(c)}>{t("delete")}</button></div></td>
                </tr>
              ))}
            </tbody>
          </table>
        ) : list ? <p className="muted">{t("keys.none")}</p> : null}
        <h2>{t("keys.waiting")}</h2>
        {waiting.length ? waiting.map(({ name, by, optional }) => {
          const page = by.find((u) => u.record.auth?.sign_up);
          const terms = by.find((u) => u.record.terms);
          return (
            <div className="row waits" key={name}>
              <div className="grow">
                <b>{name}</b> {optional ? <span className="tag">{t("keys.optional")}</span> : null} {by.some((u) => u.record.non_commercial) ? <span className="tag">{t("edit.non_commercial")}</span> : null}
                <div className="small muted">{t("keys.used_by")}: {by.map((u) => u.record.name).join(", ")}</div>
              </div>
              {terms ? <button type="button" className="btn" aria-label={`${t("keys.terms")}: ${name}`} onClick={() => void act.openPage(terms.id, null, "terms")}>{t("keys.terms")}</button> : null}
              {page ? <button type="button" className="btn" aria-label={`${t("keys.get")}: ${name}`} onClick={() => void act.openPage(page.id, null, "sign_up")}>{t("keys.get")}</button> : null}
              <button type="button" className="btn main" aria-label={`${t("keys.add")}: ${name}`} onClick={() => setEditing({ row: list?.credentials.find((c) => c.name === name) ?? null, name })}>{t("keys.add")}</button>
            </div>
          );
        }) : <p className="muted">{t("keys.none_waiting")}</p>}
      </main>
      {editing ? <KeyDialog {...editing} close={() => setEditing(null)} saved={(id) => {
        // The previous test result is outdated.
        if (id) setTests((m) => new Map([...m].filter(([x]) => x !== id)));
        return load();
      }} /> : null}
    </div>
  );
}

/** Same rule as in the engine: plain HTTP only to this computer. */
const SAFE = /^(https:\/\/[^/]+|http:\/\/(127(\.\d{1,3}){3}|\[::1\])(:\d+)?)\/?$/i;

function KeyDialog({ row, name: given, close, saved }: Editing & { close: () => void; saved: (id: string | null) => Promise<unknown> }) {
  const t = useT();
  const sources = useApp((s) => s.sources);
  const [name, setName] = useState(given);
  const [secret, setSecret] = useState("");
  const [hosts, setHosts] = useState(row?.hosts.join("\n") ?? "");
  const [together, setTogether] = useState(row?.together ?? true);
  const [busy, setBusy] = useState(false);
  // Hosts of the source that needs this key.
  useEffect(() => {
    const user = row ? undefined : sources.find((s) => s.credential === given);
    if (!user) return;
    void act.attempt(async () => {
      const { record } = await act.call({ op: "source.get", args: { source: user.id } });
      const preview = await act.call({ op: "source.preview", args: { record } });
      setHosts((h) => h || preview.hosts.filter((x) => x.startsWith("https://") && !x.includes("{{")).join("\n"));
    });
  }, [row, given]);
  const list = hosts.split(/[\s,]+/).filter(Boolean);
  const plain = list.some((h) => !SAFE.test(h));
  const short = secret !== "" && secret.length < 8;
  const ready = name.trim() !== "" && list.length > 0 && !plain && !short && (row?.has_key || secret !== "");
  const save = async () => {
    if (!ready || busy) return;
    setBusy(true);
    const ok = await act.attempt(() => row
      ? act.call({ op: "credential.update", args: { credential: row.id, name: name.trim(), hosts: list, secret: secret || null, together } })
      : act.call({ op: "credential.add", args: { name: name.trim(), secret, hosts: list } }));
    setBusy(false);
    if (!ok) return;
    close();
    await saved(row?.id ?? null);
  };
  return (
    <Dialog title={row ? row.name : t("keys.add")} onClose={close} onSubmit={() => void save()} actions={
      <>
        <button type="button" className="btn" onClick={close}>{t("cancel")}</button>
        <button type="submit" className="btn main" disabled={!ready || busy}>{t("keys.save")}</button>
      </>
    }>
      <Field label={t("keys.name")} hint={t("keys.name_hint")}><input type="text" name="key-name" autoFocus={!given} autoComplete="off" value={name} onChange={(e) => setName(e.target.value)} /></Field>
      <Field label={t("key.key")} hint={t(row?.has_key ? "keys.keep_hint" : "keys.secret_hint")} error={short ? t("keys.short") : undefined}>
        <input type="password" name="key-secret" autoFocus={!!given} autoComplete="new-password" spellCheck={false} value={secret} onChange={(e) => setSecret(e.target.value)} />
      </Field>
      <Field label={t("keys.hosts")} hint={t("keys.hosts_hint")} error={plain ? t("keys.bad_host") : undefined}>
        <textarea className="mono" name="key-hosts" rows={3} spellCheck={false} placeholder="https://api.example.com" value={hosts} onChange={(e) => setHosts(e.target.value)} />
      </Field>
      {row ? (
        <>
          <label className="chk"><input type="checkbox" name="key-together" checked={together} onChange={(e) => setTogether(e.target.checked)} /> {t("keys.together")}</label>
          <p className="small muted">{t("keys.together_hint")}</p>
        </>
      ) : null}
    </Dialog>
  );
}
