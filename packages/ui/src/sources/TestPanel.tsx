// Test run of a saved or unsaved source.
import { useEffect, useRef, useState } from "react";
import type { SourceEntry, SourceRecord, TestFinding, TestReport } from "@osint/client";
import * as act from "../app/actions";
import { set } from "../app/state";
import { useT } from "../app/text";
import { Field, OutcomeTag, Sure, TypeIcon } from "../parts/parts";
import { pathsOf, withRule } from "./pick";
import { EXAMPLES } from "./record";
import { ReplyTree } from "./ReplyTree";

export function TestPanel({ sample, onRule, record, entry, unsaved, current, onPermission, onLocal, onFlaws }: {
  record: SourceRecord; entry: SourceEntry | null; unsaved: boolean;
  sample: string;
  /** Adds a mapping rule. Not available in the YAML view. */
  onRule?: ((next: SourceRecord) => void) | undefined;
  /** Current record, also from the YAML view. `null` if it is invalid. */
  current: () => Promise<SourceRecord | null>;
  /** Goes to the script approval. */
  onPermission: () => void;
  onLocal: (entry: SourceEntry) => void; onFlaws: (e: unknown) => void;
}) {
  const t = useT();
  const types = record.input.types;
  const [chosen, setChosen] = useState("");
  const type = types.includes(chosen) ? chosen : (types[0] ?? "");
  const [value, setValue] = useState(sample);
  const [params, setParams] = useState<Record<string, string>>({});
  const [busy, setBusy] = useState(false);
  const [report, setReport] = useState<TestReport | null>(null);
  const latest = useRef(0);
  useEffect(() => () => { latest.current = -1; }, []);

  const run = async () => {
    if (!value.trim() || !type || busy) return;
    const mine = ++latest.current;
    setBusy(true);
    setReport(null);
    try {
      const now = await current();
      if (!now) return;
      const known = Object.fromEntries(Object.entries(params).filter(([k]) => k in now.input.params));
      const got = await act.call({ op: "source.test", args: { source: entry?.row.id ?? null, record: now, type, value: value.trim(), params: known } });
      if (mine === latest.current) setReport(got);
    } catch (e) {
      onFlaws(e);
    } finally {
      // Update together with the report: its buttons start the next test, which would be ignored while this
      // one counts as running.
      if (mine === latest.current) setBusy(false);
    }
    if (entry) await act.attempt(act.loadSources);
  };

  const allowLocal = async (address: string) => {
    if (!entry) return;
    await act.attempt(async () => {
      const known = (await act.call({ op: "source.get", args: { source: entry.row.id } })).local_addresses;
      onLocal(await act.call({ op: "source.allow_local", args: { source: entry.row.id, addresses: [...known, address] } }));
      await run();
    });
  };
  const allowKey = (address: string) => act.attempt(async () => {
    const { credentials } = await act.call({ op: "credential.list" });
    const key = credentials.find((c) => c.name === record.auth?.credential);
    if (!key) return act.go("keys");
    await act.call({ op: "credential.update", args: { credential: key.id, hosts: [...key.hosts, address] } });
    await run();
  });
  const address = report?.detail ?? "";

  if (record.kind === "link") {
    const ready = entry && !unsaved && (!types.length || !!value.trim());
    return (
      <>
        <h2>{t("test.title")}</h2>
        <p>{t(entry && !unsaved ? (types.length ? "test.page_text" : "test.page_plain") : "test.page_save_first")}</p>
        <form onSubmit={(e) => { e.preventDefault(); if (ready) void act.openPage(entry.row.id, types.length ? { type, value: value.trim() } : null); }}>
          {types.length ? <Sample types={types} type={type} setType={setChosen} value={value} setValue={setValue} /> : null}
          <button type="submit" className="btn main" disabled={!ready}>{t("test.page_show")}</button>
        </form>
      </>
    );
  }
  return (
    <>
      <h2>{t("test.title")}</h2>
      <form onSubmit={(e) => { e.preventDefault(); void run(); }}>
        <Sample types={types} type={type} setType={setChosen} value={value} setValue={setValue} />
        {Object.entries(record.input.params).map(([k, normal]) => (
          <Field key={k} label={t.named("property", k)}><input type="text" name={`param-${k}`} autoComplete="off" value={params[k] ?? normal} onChange={(e) => setParams({ ...params, [k]: e.target.value })} /></Field>
        ))}
        {record.shares.includes(type) ? <p className="note warn">{t("run.shared", { name: record.name })}</p> : null}
        {record.contact === "active" ? <p className="note warn">{t("run.active")}</p> : null}
        <button type="submit" className="btn main" id="run-test" disabled={busy || !value.trim() || !type}>{t(busy ? (record.kind === "script" ? "test.script_running" : "test.running") : "test.run")}</button>
      </form>
      <div aria-live="polite" id="report">
        {report ? (
          <>
            <p className="row gapped"><OutcomeTag of={report.outcome} />{t("test.would_add", { count: report.found.length })}</p>
            {report.problem ? <p className="err">{t(`problem.${report.problem}`)} {report.detail ? <span className="mono">{report.detail}</span> : null}</p> : null}
            {report.problem === "local_address" ? (entry
              ? <button type="button" className="btn" onClick={() => set({ ask: { is: "confirm", title: "local.title", text: "local.text", yes: "local.allow", no: "local.refuse", run: () => allowLocal(address) } })}>{t("ask.review")}</button>
              : <p className="muted">{t("test.local_save_first")}</p>) : null}
            {report.problem === "key_not_approved" ? <button type="button" className="btn" onClick={() => set({ ask: { is: "confirm", title: "key.title", text: "key.text", yes: "key.allow", no: "key.refuse", run: () => allowKey(address) } })}>{t("ask.review")}</button> : null}
            {report.problem === "script_not_allowed" ? <button type="button" className="btn" onClick={onPermission}>{t("ask.review")}</button> : null}
            {report.problem === "needs_key" || report.problem === "bad_key" ? <button type="button" className="btn" onClick={() => act.go("keys")}>{t("nav.keys")}</button> : null}
            {report.found.map((f, i) => <Finding key={i} f={f} />)}
            {report.replies.map((r, i) => (
              <section key={i}>
                <h3>{record.kind === "site" && r.request === "nobody" ? t("test.nobody") : record.kind === "script" ? t(r.request === "errors" ? "test.script_errors" : "test.script_said") : t("test.reply", { name: r.request })}{r.status === null ? null : <span className="tag num">{r.status}</span>}</h3>
                <p className="mono wrap">{r.address}</p>
                {r.data === null ? <pre tabIndex={0}>{pretty(r.text)}</pre> : (
                  <>
                    <ReplyTree data={r.data} onPick={onRule && record.kind === "http" ? (p) => onRule(withRule(record, r.request, pathsOf(r.data, p.way), p.makes)) : undefined} />
                    <details className="more"><summary>{t("test.as_text")}</summary><pre tabIndex={0}>{pretty(r.text)}</pre></details>
                  </>
                )}
                {r.size > new Blob([r.text]).size ? <small className="muted">{t("evidence.cut")}</small> : null}
              </section>
            ))}
          </>
        ) : <p className="muted gapped">{t("test.text")}</p>}
      </div>
    </>
  );
}

/** Pretty-prints JSON. Anything else, or a truncated reply, is left as it is. */
function pretty(text: string): string {
  try {
    return JSON.stringify(JSON.parse(text), null, 2);
  } catch {
    return text;
  }
}

function Sample({ types, type, setType, value, setValue }: { types: string[]; type: string; setType: (t: string) => void; value: string; setValue: (v: string) => void }) {
  const t = useT();
  return (
    <>
      {types.length > 1 ? (
        <Field label={t("table.type")}>
          <select name="test-type" value={type} onChange={(e) => setType(e.target.value)}>{types.map((x) => <option key={x} value={x}>{t.named("type", x)}</option>)}</select>
        </Field>
      ) : null}
      <Field label={t("test.sample")}>
        <input type="text" name="test-value" autoComplete="off" spellCheck={false} placeholder={EXAMPLES[type]} value={value} onChange={(e) => setValue(e.target.value)} />
      </Field>
    </>
  );
}

function Finding({ f }: { f: TestFinding }) {
  const t = useT();
  return (
    <div className="finding">
      <TypeIcon type={f.type} /><b>{f.entity}</b>
      {f.to !== null ? <><span className="muted">{t.named("relation", f.says ?? "")}</span><TypeIcon type={f.to_type ?? ""} /><b>{f.to}</b></>
        : f.says !== null ? <><span className="muted">{t.named("property", f.says)}:</span><span>{f.value}</span>{f.verdict ? <span className="tag">{t("verdict.tag")}</span> : null}</> : null}
      <Sure of={f.confidence} />
    </div>
  );
}
