import { useCallback, useEffect, useMemo, useRef, useState } from "react";
import { ApiFailure, type Flaw, type SourceEntry, type SourceRecord } from "@osint/client";
import * as act from "../app/actions";
import { set, useApp } from "../app/state";
import { known, useT } from "../app/text";
import { Icon } from "../parts/parts";
import { MenuButton } from "../parts/Menu";
import * as does from "./do";
import { FormProvider } from "./form";
import { History } from "./History";
import { MoveSecret } from "./MoveSecret";
import { NewSource } from "./NewSource";
import { Permission } from "./Script";
import { covers, same, type Tab, tabOf, tabsOf, valueAt, whole } from "./record";
import { TabFields } from "./tabs";
import { TestPanel } from "./TestPanel";

type Begin = { entry: SourceEntry | null; record: SourceRecord; key: number; sample?: string | undefined };
let sheets = 0;

export function Editor({ source }: { source: string }) {
  const t = useT();
  const [begin, setBegin] = useState<Begin | null>(null);
  const shown = useRef<string | null>(null);
  useEffect(() => {
    if (shown.current === source) return;
    shown.current = source;
    setBegin(null);
    if (!source) return;
    act.attempt(async () => {
      const entry = await act.call({ op: "source.get", args: { source } });
      if (shown.current === source) setBegin({ entry, record: whole(entry.record), key: ++sheets });
    }).then((ok) => { if (!ok) act.go("sources"); });
  }, [source]);
  const saved = useCallback((entry: SourceEntry, anew = false) => {
    shown.current = entry.row.id;
    if (anew) setBegin({ entry, record: whole(entry.record), key: ++sheets });
    set({ editing: entry.row.id, unsaved: false });
  }, []);
  if (begin) return <Sheet key={begin.key} begin={begin} saved={saved} />;
  if (!source) return <NewSource start={(record, sample) => setBegin({ entry: null, record: whole(record), key: ++sheets, sample })} />;
  return <p className="pad muted" role="status">{t("edit.opening")}</p>;
}

function Sheet({ begin, saved }: { begin: Begin; saved: (e: SourceEntry, anew?: boolean) => void }) {
  const t = useT();
  const [entry, setEntry] = useState(begin.entry);
  const [record, setRecord] = useState(begin.record);
  const [tab, setTab] = useState<Tab>("general");
  const [yaml, setYaml] = useState<{ text: string; was: string } | null>(null);
  const [flaws, setFlaws] = useState<Flaw[]>([]);
  const [tried, setTried] = useState(begin.entry !== null);
  const [busy, setBusy] = useState(false);
  const [dialog, setDialog] = useState<{ is: "history" } | { is: "secret"; fields: string[]; record: SourceRecord } | null>(null);
  const [brokenFields, setBroken] = useState<ReadonlySet<string>>(new Set());
  /** Flagged fields the user has confirmed not to be keys. */
  const accepted = useRef(new Set<string>());
  const enabled = useApp((s) => s.sources.find((x) => x.id === entry?.row.id)?.enabled ?? entry?.row.enabled ?? false);
  const base = entry ? entry.record : null;
  const typed = yaml !== null && yaml.text !== yaml.was;
  const unsaved = useMemo(() => !base || typed || brokenFields.size > 0 || !same(base, record), [base, typed, brokenFields, record]);
  useEffect(() => { set({ unsaved }); }, [unsaved]);
  useEffect(() => () => set({ unsaved: false }), []);

  const mark = (r: SourceRecord, f: Flaw) => `${f.field}\n${JSON.stringify(valueAt(r, f.field))}`;
  // Flags on saved fields were confirmed before.
  useEffect(() => {
    if (!base) return;
    act.call({ op: "source.check", args: { record: base } }).then((found) => {
      for (const f of found) if (f.flaw === "looks_like_secret") accepted.current.add(mark(base, f));
    }, () => {});
  }, [base]);
  useEffect(() => {
    let current = true;
    const timer = setTimeout(() => {
      act.call({ op: "source.check", args: { record } }).then(
        (found) => current && setFlaws(found.filter((f) => f.flaw !== "looks_like_secret" || !accepted.current.has(mark(record, f)))),
        () => {}
      );
    }, 250);
    return () => { current = false; clearTimeout(timer); };
  }, [record]);

  const broken = useCallback((field: string, is: boolean) => setBroken((b) => {
    if (b.has(field) === is) return b;
    const next = new Set(b);
    if (is) next.add(field);
    else next.delete(field);
    return next;
  }), []);
  const change = useCallback((next: (r: SourceRecord) => SourceRecord) => setRecord(next), []);
  const form = useMemo(() => ({ record, change, broken, flaws: tried ? flaws : [] }), [record, change, broken, tried, flaws]);

  const show = (field: string) => {
    if (yaml) return;
    setTab(tabOf(field));
    setTimeout(() => {
      const all = [...document.querySelectorAll<HTMLElement>("#edf [data-field]")].filter((e) => covers(e.dataset.field as string, field));
      const el = all.toSorted((a, b) => (b.dataset.field as string).length - (a.dataset.field as string).length)[0];
      const closed = el?.closest("details");
      if (closed) closed.open = true;
      const to = el?.matches("section") ? el : el?.querySelector<HTMLElement>("input, select, textarea, button");
      to?.focus();
      to?.scrollIntoView({ block: "center" });
    });
  };
  const wrong = (e: unknown) => {
    if (!(e instanceof ApiFailure) || !e.flaws.length) return act.failed(e);
    setTried(true);
    setFlaws(e.flaws);
    act.failed(e);
  };
  /** Current record, parsed from the YAML view if that is active. */
  const current = async (): Promise<SourceRecord | null> => {
    if (!yaml || !typed) return record;
    try {
      const next = whole(await act.call({ op: "source.parse", args: { text: yaml.text } }));
      setRecord(next);
      return next;
    } catch (e) {
      wrong(e);
      return null;
    }
  };
  const turn = async (toText: boolean) => {
    if (toText === (yaml !== null)) return;
    if (toText) await act.attempt(async () => {
      const text = await act.call({ op: "source.yaml", args: { record } });
      setYaml({ text, was: text });
    });
    else if (await current()) setYaml(null);
  };
  const save = async (given?: SourceRecord) => {
    if (busy) return;
    setTried(true);
    const first = [...brokenFields][0];
    if (first && !yaml) {
      act.say("error.flawed", undefined, { bad: true });
      return show(first);
    }
    setBusy(true);
    try {
      const now = given ?? (await current());
      if (!now) return;
      const secrets = (await act.call({ op: "source.check", args: { record: now } })).filter((f) => f.flaw === "looks_like_secret");
      const no_secret = secrets.length > 0 && secrets.every((f) => accepted.current.has(mark(now, f)));
      if (secrets.length && !no_secret) return setDialog({ is: "secret", record: now, fields: secrets.filter((f) => !accepted.current.has(mark(now, f))).map((f) => f.field) });
      const next = entry
        ? await act.call({ op: "source.update", args: { source: entry.row.id, base: entry.row.revision, record: now, no_secret } })
        : await act.call({ op: "source.add", args: { record: now, no_secret } });
      setEntry(next);
      setRecord(whole(next.record));
      if (yaml) {
        const text = await act.call({ op: "source.yaml", args: { record: next.record } });
        setYaml({ text, was: text });
      }
      saved(next);
      await act.loadSources();
      act.say("say.source_saved");
    } catch (e) {
      wrong(e);
      if (e instanceof ApiFailure && e.flaws[0]) show(e.flaws[0].field);
    } finally {
      setBusy(false);
    }
  };
  const saving = useRef(save);
  saving.current = save;
  useEffect(() => {
    const keys = (e: KeyboardEvent) => {
      if ((e.ctrlKey || e.metaKey) && e.code === "KeyS") {
        e.preventDefault();
        if (!document.querySelector("dialog[open]")) void saving.current();
      }
    };
    addEventListener("keydown", keys);
    return () => removeEventListener("keydown", keys);
  }, []);

  const tabs = tabsOf(record.kind);
  const at = tabs.includes(tab) ? tab : "general";
  const id = entry?.row.id;
  const listed = tried ? flaws : [];
  return (
    <FormProvider value={form}>
      <div id="ed">
        <div id="edh">
          <button type="button" className="quiet" onClick={() => act.go("sources")}><Icon name="back" /> {t("nav.sources")}</button>
          <h1>{record.name || t("command.new_source")}</h1>
          {unsaved ? <span className="tag warn" id="unsaved">{t("edit.unsaved")}</span> : null}
          <span className="grow" />
          {id ? <label className="chk"><input type="checkbox" checked={enabled} onChange={(e) => void does.enable([id], e.target.checked)} />{t("edit.enabled")}</label> : null}
          <div className="row" role="group" aria-label={t("edit.view")}>
            <button type="button" className="quiet" aria-pressed={!yaml} onClick={() => void turn(false)}>{t("edit.form")}</button>
            <button type="button" className="quiet" aria-pressed={!!yaml} onClick={() => void turn(true)}>YAML</button>
          </div>
          {id ? (
            <>
              <button type="button" className="btn" onClick={() => setDialog({ is: "history" })}>{t("edit.history")}</button>
              <MenuButton label={t("library.actions", { name: record.name })} items={[
                { name: t("library.duplicate"), run: () => act.leave(() => does.duplicate(id, t("library.copy_of", { name: entry.record.name }))) },
                { name: t("delete"), danger: true, run: () => act.leave(async () => { if (await does.remove([id])) act.go("sources"); }) }
              ]} />
            </>
          ) : null}
          <button type="button" className="btn main" id="save" title={t("tool.keys", { keys: "Ctrl S" })} disabled={busy || (!unsaved && !!entry)} onClick={() => void save()}>{t(entry ? "edit.save" : "edit.create")}</button>
        </div>
        {listed.length ? (
          <div id="edflaws" role="alert">
            <b>{t("edit.flaws", { count: listed.length })}</b>
            <ul>{listed.slice(0, 20).map((f, i) => <li key={i}>{yaml || f.flaw === "unreadable" ? <><span className="mono">{f.field}</span> {t(`flaw.${f.flaw}`)}</> : <button type="button" onClick={() => show(f.field)}>{t(`tab.${tabOf(f.field)}`)}: <span className="mono">{f.field}</span> {t(`flaw.${f.flaw}`)}</button>}</li>)}</ul>
          </div>
        ) : null}
        {yaml ? null : (
          <div id="edt" role="tablist" aria-label={t("edit.fields")} onKeyDown={(e) => {
            const step = e.key === "ArrowRight" ? 1 : e.key === "ArrowLeft" ? -1 : 0;
            if (!step) return;
            const next = tabs[(tabs.indexOf(at) + step + tabs.length) % tabs.length] as Tab;
            setTab(next);
            document.getElementById(`tab-${next}`)?.focus();
          }}>
            {tabs.map((x) => {
              const n = listed.filter((f) => tabOf(f.field) === x).length;
              return <button type="button" role="tab" className="quiet" key={x} id={`tab-${x}`} aria-controls="edf" aria-selected={x === at} tabIndex={x === at ? 0 : -1} onClick={() => setTab(x)}>{t(`tab.${x}`)}{n ? <span className="count">{t.number(n)}</span> : null}</button>;
            })}
          </div>
        )}
        <div id="edb">
          {yaml ? (
            <div id="edf">
              <label className="f" style={{ maxWidth: "none", height: "100%" }}>
                <span>YAML</span>
                <textarea id="yaml" spellCheck={false} value={yaml.text} onChange={(e) => setYaml({ ...yaml, text: e.target.value })} />
                <small>{t("edit.yaml_hint")}</small>
              </label>
            </div>
          ) : (
            <div id="edf" role="tabpanel" aria-labelledby={`tab-${at}`} key={at}>
              <TabFields tab={at} />
              {at === "request" && record.kind === "script" ? <Permission entry={entry} unsaved={unsaved} /> : null}
              {at === "request" && entry?.local_addresses.length ? <LocalAddresses entry={entry} changed={setEntry} /> : null}
            </div>
          )}
          <div id="edp"><TestPanel sample={begin.sample ?? ""} onRule={yaml ? undefined : (next) => { setRecord(next); show(`mapping[${next.mapping.length - 1}].${next.mapping.at(-1)?.type ? "relation" : "property"}`); }} record={record} entry={entry} unsaved={unsaved} current={current} onPermission={() => { if (!yaml) return show("script.permission"); void turn(false).then(() => setTab("request")); }} onLocal={setEntry} onFlaws={wrong} /></div>
        </div>
      </div>
      <datalist id="known-types">{["domain", "ip", "asn", "netblock", "url", "certificate", "email", "username", "account", "person", "company", "address", "location", "phone", "file_hash", "malware", "vulnerability"].map((x) => <option key={x} value={x}>{t.named("type", x)}</option>)}</datalist>
      <datalist id="known-relations">{known("relation").map((x) => <option key={x} value={x}>{t.named("relation", x)}</option>)}</datalist>
      {dialog?.is === "history" && entry ? <History entry={entry} unsaved={unsaved} close={() => setDialog(null)} restored={(e) => saved(e, true)} /> : null}
      {dialog?.is === "secret" ? (
        <MoveSecret record={dialog.record} fields={dialog.fields} close={() => setDialog(null)}
          keep={() => {
            for (const field of dialog.fields) accepted.current.add(mark(dialog.record, { field, flaw: "looks_like_secret" }));
            void save(dialog.record);
          }}
          moved={(next) => {
            setRecord(next);
            setYaml(null);
            void save(next);
          }} />
      ) : null}
    </FormProvider>
  );
}

function LocalAddresses({ entry, changed }: { entry: SourceEntry; changed: (e: SourceEntry) => void }) {
  const t = useT();
  const without = (address: string) => act.attempt(async () => changed(await act.call({ op: "source.allow_local", args: { source: entry.row.id, addresses: entry.local_addresses.filter((a) => a !== address) } })));
  return (
    <fieldset className="rows">
      <legend>{t("edit.local")}</legend>
      <small className="muted">{t("edit.local_hint")}</small>
      {entry.local_addresses.map((a) => <div className="rw" key={a}><span className="mono grow">{a}</span><button type="button" className="btn" onClick={() => void without(a)}>{t("evidence.remove")}</button></div>)}
    </fieldset>
  );
}
