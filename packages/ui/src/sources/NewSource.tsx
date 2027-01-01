import { useState } from "react";
import { ApiFailure, type SourceKind, type SourceRecord } from "@osint/client";
import * as act from "../app/actions";
import { useApp } from "../app/state";
import { useT } from "../app/text";
import { Field, Icon } from "../parts/parts";
import { blank, KINDS } from "./record";

export function NewSource({ start }: { start: (r: SourceRecord, sample?: string) => void }) {
  const t = useT();
  const sources = useApp((s) => s.sources);
  const [name, setName] = useState("");
  const [kind, setKind] = useState<SourceKind>("http");
  const [from, setFrom] = useState<"blank" | "curl" | "copy" | "text">("blank");
  const [copy, setCopy] = useState("");
  const [text, setText] = useState("");
  const [value, setValue] = useState("");
  const [unread, setUnread] = useState(false);
  const ready = from === "blank" || (from === "copy" ? copy !== "" : text.trim() !== "");
  const go = () => act.attempt(async () => {
    if (!ready) return;
    const called = name.trim();
    if (from === "blank") return start(blank(kind, called));
    if (from === "curl") {
      try {
        const { record, left_out } = await act.call({ op: "source.from_curl", args: { text, value: value.trim() } });
        start({ ...record, name: called || record.name }, value.trim());
        if (left_out.length) act.say("say.left_out", { list: left_out.join(", ") });
      } catch (e) {
        if (!(e instanceof ApiFailure) || e.code !== "flawed") throw e;
        setUnread(true);
      }
      return;
    }
    const record = from === "copy"
      ? (await act.call({ op: "source.get", args: { source: copy } })).record
      : await act.call({ op: "source.parse", args: { text } });
    start({ ...record, name: called || (from === "copy" ? t("library.copy_of", { name: record.name }) : record.name) });
  });
  return (
    <div className="pg">
      <main>
        <div className="head"><button type="button" className="quiet" onClick={() => act.go("sources")}><Icon name="back" /> {t("nav.sources")}</button><h1>{t("command.new_source")}</h1></div>
        <form onSubmit={(e) => { e.preventDefault(); void go(); }}>
          <Field label={t("edit.name")}><input type="text" name="new-name" autoFocus autoComplete="off" placeholder={t("edit.name_example")} value={name} onChange={(e) => setName(e.target.value)} /></Field>
          <fieldset className="opts narrow">
            <legend>{t("new.from")}</legend>
            {(["blank", "curl", "copy", "text"] as const).map((x) => (
              <label className="opt" key={x}><input type="radio" name="from" value={x} checked={from === x} onChange={() => setFrom(x)} /><span>{t(`new.${x}`)}</span></label>
            ))}
          </fieldset>
          {from === "blank" ? (
            <fieldset className="opts narrow">
              <legend>{t("new.does")}</legend>
              {KINDS.map((k) => (
                <label className="opt" key={k}><input type="radio" name="kind" value={k} checked={kind === k} onChange={() => setKind(k)} /><span>{t(`new.${k}`)}<br /><small className="muted">{t(`new.${k}_hint`)}</small></span></label>
              ))}
            </fieldset>
          ) : from === "curl" ? (
            <>
              <Field label={t("new.command")}><textarea className="mono" name="curl" rows={8} spellCheck={false} placeholder="curl https://api.example.com/…" value={text} aria-invalid={unread || undefined} onChange={(e) => { setText(e.target.value); setUnread(false); }} /></Field>
              {unread ? <p className="err" role="alert">{t("new.curl_bad")}</p> : null}
              <Field label={t("new.curl_value")}><input type="text" name="curl-value" autoComplete="off" spellCheck={false} placeholder="example.com" value={value} onChange={(e) => setValue(e.target.value)} /></Field>
              <p className="muted">{t("new.curl_text")}</p>
            </>
          ) : from === "copy" ? (
            <Field label={t("ask.source")}>
              <select name="copy" value={copy} onChange={(e) => setCopy(e.target.value)}>
                <option value="">{t("new.choose")}</option>
                {sources.map((s) => <option key={s.id} value={s.id}>{s.name}</option>)}
              </select>
            </Field>
          ) : <Field label="YAML"><textarea className="mono" name="yaml" rows={12} spellCheck={false} value={text} onChange={(e) => setText(e.target.value)} /></Field>}
          <button type="submit" className="btn main" disabled={!ready}>{t("new.go")}</button>
        </form>
      </main>
    </div>
  );
}
