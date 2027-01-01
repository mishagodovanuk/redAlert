import { useEffect, useState } from "react";
import * as act from "./app/actions";
import { set, useApp } from "./app/state";
import { useT } from "./app/text";
import { NewPassword } from "./parts/Password";
import { Field, Icon } from "./parts/parts";

export function Start() {
  const t = useT();
  const cases = useApp((s) => s.cases);
  const [name, setName] = useState("");
  const [value, setValue] = useState("");
  const [locked, setLocked] = useState(false);
  const [password, setPassword] = useState("");
  const [busy, setBusy] = useState(false);
  const ready = name.trim() !== "" && (!locked || password !== "") && !busy;
  useEffect(() => { void act.attempt(act.listCases); }, []);
  const begin = async () => {
    if (!ready) return;
    setBusy(true);
    const text = value.trim();
    if (await act.createCase(name.trim(), locked ? password : null) && text) {
      await act.attempt(async () => {
        const [type] = await act.call({ op: "text.detect", args: { text } });
        if (type) await act.addEntities([{ type, value: text }]);
        else act.say("say.type_unknown", undefined, { bad: true });
      });
    }
    setBusy(false);
  };
  return (
    <main id="start">
      <section>
        <h1>{t("start.title")}</h1>
        <p>{t("start.text")}</p>
        <form onSubmit={(e) => { e.preventDefault(); void begin(); }}>
          <Field label={t("start.name")}><input type="text" name="case-name" autoFocus autoComplete="off" value={name} placeholder={t("start.name_example")} onChange={(e) => setName(e.target.value)} /></Field>
          <Field label={t("start.point")} hint={t("start.point_hint")}><input type="text" name="starting-point" autoComplete="off" spellCheck={false} value={value} placeholder="example.com" onChange={(e) => setValue(e.target.value)} /></Field>
          <label className="check"><input type="checkbox" name="with-password" checked={locked} onChange={(e) => { setLocked(e.target.checked); setPassword(""); }} /> {t("start.password")}</label>
          {locked ? <NewPassword focus onChange={setPassword} /> : null}
          <button type="submit" className="btn main" disabled={!ready}>{t("start.go")}</button>
        </form>
      </section>
      <section aria-label={t("start.earlier")}>
        <div className="row"><h2 className="grow">{t("start.earlier")}</h2><button type="button" className="btn" disabled={busy} onClick={() => set({ ask: { is: "import_case" } })}>{t("start.import")}</button></div>
        <div className="row sample"><p className="grow muted">{t("start.sample_text")}</p><button type="button" className="btn" id="sample" disabled={busy || !cases} onClick={() => { setBusy(true); void act.openSample(t("start.sample_name")).finally(() => setBusy(false)); }}>{t("start.sample")}</button></div>
        {cases?.length === 0 ? <p className="muted">{t("start.none")}</p> : null}
        {cases?.map((c) => (
          <div className="caserow" key={c.name}>
            <button type="button" className="open" disabled={busy} onClick={() => void act.openCase(c.name)}>
              {c.protected ? <span className="locked" title={t("start.locked")}><Icon name="lock" /><span className="sr">{t("start.locked")}</span></span> : null}
              <span className="grow clip">{c.name}</span><span className="muted num">{t.moment(c.modified)}</span>
            </button>
            <button type="button" className="quiet" title={t("case.delete")} aria-label={`${t("case.delete")}: ${c.name}`} disabled={busy} onClick={() => set({ ask: { is: "delete_case", name: c.name } })}><Icon name="bin" /></button>
          </div>
        ))}
      </section>
    </main>
  );
}
