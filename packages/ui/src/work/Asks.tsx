// Dialogs of the workspace.
import { useEffect, useState } from "react";
import type { Confidence, DateRead, GraphRow, Period } from "@osint/client";
import { Choose } from "./Choose";
import { CommonNames } from "./Common";
import { CaseDialog, DeleteCase, Password, Protect } from "./CaseAsks";
import { ExportCase, ImportCase, ImportTable } from "./Exchange";
import * as act from "../app/actions";
import { type Ask, isShared, MAIN, type RunPlan, set, useApp } from "../app/state";
import { type T, useT } from "../app/text";
import { ReadFiles } from "./Files";
import { PastedFields, RelationFields, usePasted, useRelation } from "./fields";
import { AddResult, OpenPage } from "./Pages";
import { joined, minutes, tooFew } from "./quota";
import { AddCapture, ShowCapture } from "./Captures";
import { SavePage } from "./Inbox";
import { PickNumber } from "./Numbers";
import { Merge } from "./Same";
import { ConfidenceSelect, Dialog, Field } from "../parts/parts";
import { HOLDS } from "./ownership";

const close = () => set({ ask: null });

export function Asks() {
  const ask = useApp((s) => s.ask);
  if (!ask) return null;
  switch (ask.is) {
    case "add": return <Add {...ask} />;
    case "run": return <Run plan={ask.plan} />;
    case "local": return <Local {...ask} />;
    case "key": return <Key {...ask} />;
    case "choose": return <Choose ask={ask} />;
    case "number": return <PickNumber ask={ask} />;
    case "merge": return <Merge ids={ask.ids} why={ask.why ?? []} />;
    case "relate": return <Relate ids={ask.ids} />;
    case "fact": return <Fact id={ask.id} />;
    case "case": return <CaseDialog />;
    case "password": return <Password name={ask.name} />;
    case "protect": return <Protect remove={ask.remove} />;
    case "delete_case": return <DeleteCase name={ask.name} />;
    case "import_case": return <ImportCase />;
    case "export": return <ExportCase />;
    case "import_table": return <ImportTable />;
    case "files": return <ReadFiles {...ask} />;
    case "put": return <Put ids={ask.ids} />;
    case "graph": return <EditGraph graph={ask.graph} />;
    case "confirm": return <Confirm {...ask} />;
    case "page": return <OpenPage {...ask} />;
    case "result": return <AddResult visit={ask.visit} />;
    case "capture": return <AddCapture {...ask} />;
    case "seen": return <ShowCapture {...ask} />;
    case "inbox": return <SavePage {...ask} />;
  }
}

/** Adds entities from pasted text, one per line. The detected type can be changed. */
function Add({ type: given, at }: Extract<Ask, { is: "add" }>) {
  const t = useT();
  const pasted = usePasted(given);
  const [busy, setBusy] = useState(false);
  const { entries } = pasted;
  const save = async () => {
    if (!entries?.length || busy) return;
    setBusy(true);
    const ok = await act.addEntities(entries, at);
    setBusy(false);
    if (ok) close();
  };
  return (
    <Dialog title={t("add.title")} onClose={close} onSubmit={() => void save()} actions={
      <>
        <button type="button" className="btn" onClick={close}>{t("cancel")}</button>
        <button type="submit" className="btn main" disabled={!entries?.length || busy}>{t("add.save", { count: Math.max(1, pasted.lines.length) })}</button>
      </>
    }>
      <PastedFields of={pasted} label={t("add.value")} rows={4} onEnter={() => void save()} />
    </Dialog>
  );
}

/** List names only up to this number. */
const MANY_NAMES = 4;
/** Collapse longer lists of hosts. */
const MANY_HOSTS = 10;

function Run({ plan }: { plan: RunPlan }) {
  const t = useT();
  const { recipe } = plan;
  const typesAt = (id: string) => recipe ? recipe.steps.filter((s) => s.sources.some((x) => x.source === id)).flatMap((s) => s.types) : act.typesOf(plan.entities);
  const nameOf = (id: string) => plan.sources.find((s) => s.id === id)?.name ?? id;
  const scripts = plan.sources.filter((s) => s.kind === "script");
  const hosts = [
    ...plan.hosts.filter((h) => !h.includes("{{")).map((h) => <div key={h} className="mono">{h}</div>),
    ...(plan.hosts.some((h) => h.includes("{{input.")) ? [<div key="value">{t("run.value_host")}</div>] : []),
    ...(plan.hosts.some((h) => h.includes("{{") && !h.includes("{{input.")) ? [<div key="named">{t("run.named_host")}</div>] : []),
    ...(plan.sources.some((s) => s.kind === "dns") ? [<div key="dns">{t("run.name_servers")}</div>] : []),
    ...(plan.sources.some((s) => s.kind === "list") ? [<div key="list" className="small muted">{t("run.list")}</div>] : []),
    ...(plan.sources.some((s) => s.kind === "phone") ? [<div key="here">{t("run.on_computer")}</div>] : []),
    ...(scripts.length ? [<div key="script">{t("run.script", { name: scripts.map((s) => s.name).join(", ") })}</div>] : [])
  ];
  const active = plan.sources.some((s) => s.contact === "active");
  const entities = useApp((s) => s.entities);
  const usernames = [...plan.entities].flatMap((id) => { const e = entities.get(id); return e?.type === "username" ? [e.display] : []; });
  const shared = plan.sources.filter((s) => isShared(s, typesAt(s.id)));
  const limited = plan.shares.filter((s) => s.quota?.allowances.length);
  const wait = minutes(joined(plan.shares));
  // Irreversible, so the button doesn't get the initial focus.
  const careful = active || shared.length > 0;
  return (
    <Dialog title={recipe ? t("run.recipe_title", { name: recipe.name }) : t("run.title", { name: plan.sources.length > MANY_NAMES ? t("many.sources", { count: plan.sources.length }) : plan.sources.map((s) => s.name).join(", "), count: plan.entities.length })} onClose={close}
      onSubmit={() => { close(); void act.start(plan); }}
      actions={
        <>
          <button type="button" className="btn" autoFocus={careful} onClick={close}>{t("cancel")}</button>
          <button type="submit" className="btn main" autoFocus={!careful} disabled={!plan.sources.length}>{t(recipe ? "run.start" : "run.go")}</button>
        </>
      }>
      <dl>
        {recipe?.steps.length ? (
          <>
            <dt>{t("run.steps")}</dt>
            <dd>
              <ol id="steps">
                {recipe.steps.map((s, i) => (
                  <li key={i}>{s.types.map((x) => t.named("type", x)).join(", ")}{i ? ` (${t("run.most", { count: s.most })})` : ""}: {s.sources.map((x) => nameOf(x.source)).join(", ")}</li>
                ))}
              </ol>
            </dd>
          </>
        ) : null}
        {recipe?.left_out.length ? <><dt>{t("run.left_out")}</dt><dd id="left-out">{recipe.left_out.map((l) => <div key={l.source}>{l.name ?? l.source}: {t(`left_out.${l.because}`)}</div>)}</dd></> : null}
        {plan.sources.length ? (
          <>
            <dt>{t("run.requests")}</dt><dd className="num">{recipe ? <>{t("run.most", { count: plan.requests })}<div className="small muted">{t("run.at_most_note")}</div></> : t("run.about", { count: plan.requests })}</dd>
            {limited.length ? (
              <>
                <dt>{t("run.left")}</dt>
                <dd id="left">
                  {limited.map((s) => <div key={s.source}>{limited.length > 1 ? `${s.name}: ` : ""}{s.quota?.allowances.map((a) => t(`run.left_${a.span}`, { left: a.left, limit: a.limit })).join(", ")}{s.quota?.shared_with.length ? <div className="small muted">{t("run.shared_limit", { names: s.quota.shared_with.join(", ") })}</div> : null}</div>)}
                  <div className="small muted">{t("run.left_note")}</div>
                </dd>
              </>
            ) : null}
            {wait ? <><dt>{t("run.time")}</dt><dd>{t("run.minutes", { count: wait })}</dd></> : null}
            <dt>{t("run.contacts")}</dt><dd>{hosts.length > MANY_HOSTS ? <details id="hosts"><summary>{t("many.addresses", { count: hosts.length })}</summary>{hosts}</details> : hosts}</dd>
            {plan.keys.length ? <><dt>{t("run.keys")}</dt><dd>{plan.keys.join(", ")}</dd></> : null}
            <dt>{t("run.visibility")}</dt><dd>{t(active ? "run.active" : plan.sources.every((s) => s.kind === "phone") ? "run.unseen" : plan.sources.length === scripts.length ? "run.script_unknown" : "run.passive")}{plan.sources.some((s) => s.kind === "site") ? <div className="small muted">{t("run.sites")}</div> : null}</dd>
          </>
        ) : null}
      </dl>
      {joined(plan.shares).map((s) => {
        const few = tooFew(s);
        const until = s.quota?.paused_until;
        return few === null && until == null ? null : (
          <p className="note warn" key={s.source}>
            {until == null ? t("run.too_few", { name: s.name, left: few ?? 0, count: s.requests }) : t("run.paused", { name: s.name, until: t.moment(until) })}
          </p>
        );
      })}
      {recipe ? <p className={plan.sources.length ? "muted" : "note warn"}>{t(plan.sources.length ? "run.recipe_note" : "run.nobody")}</p> : null}
      <CommonNames names={usernames} />
      {shared.length ? <p className="note warn">{t("run.shared", { name: shared.map((s) => s.name).join(", ") })}</p> : null}
    </Dialog>
  );
}

function Local({ source, name, address, again }: Extract<Ask, { is: "local" }>) {
  const t = useT();
  const allow = async () => {
    close();
    const ok = await act.attempt(async () => {
      const { local_addresses } = await act.call({ op: "source.get", args: { source } });
      await act.call({ op: "source.allow_local", args: { source, addresses: [...local_addresses, address] } });
    });
    if (ok) await again();
  };
  return (
    <Dialog title={t("local.title")} onClose={close} onSubmit={() => void allow()} actions={
      <>
        <button type="button" className="btn main" autoFocus onClick={close}>{t("local.refuse")}</button>
        <button type="submit" className="btn">{t("local.allow")}</button>
      </>
    }>
      <dl><dt>{t("ask.source")}</dt><dd>{name}</dd><dt>{t("ask.address")}</dt><dd className="mono">{address}</dd></dl>
      <p>{t("local.text")}</p>
    </Dialog>
  );
}

function Key({ source, name, address, again }: Extract<Ask, { is: "key" }>) {
  const t = useT();
  const [key, setKey] = useState<{ id: string; name: string; hosts: string[] } | null>(null);
  useEffect(() => {
    void act.attempt(async () => {
      const { record } = await act.call({ op: "source.get", args: { source } });
      const { credentials } = await act.call({ op: "credential.list" });
      setKey(credentials.find((c) => c.name === record.auth?.credential) ?? null);
    });
  }, [source]);
  const allow = async () => {
    if (!key) return;
    close();
    if (await act.attempt(() => act.call({ op: "credential.update", args: { credential: key.id, hosts: [...key.hosts, address] } }))) await again();
  };
  return (
    <Dialog title={t("key.title")} onClose={close} onSubmit={() => void allow()} actions={
      <>
        <button type="button" className="btn main" autoFocus onClick={close}>{t("key.refuse")}</button>
        <button type="submit" className="btn" disabled={!key}>{t("key.allow")}</button>
      </>
    }>
      <dl>
        <dt>{t("key.key")}</dt><dd>{key?.name ?? "…"}</dd>
        <dt>{t("ask.source")}</dt><dd>{name}</dd>
        <dt>{t("key.approved")}</dt><dd className="mono">{key?.hosts.map((h) => <div key={h}>{h}</div>)}</dd>
        <dt>{t("key.new")}</dt><dd className="mono"><b>{address}</b></dd>
      </dl>
      <p>{t("key.text")}</p>
    </Dialog>
  );
}

/** Reads a date while it is typed. */
function useDate(text: string, property?: string): DateRead | null {
  const [read, setRead] = useState<DateRead | null>(null);
  useEffect(() => {
    let late = false;
    void act.attempt(async () => {
      const is = await act.readDate(text, property);
      if (!late) setRead(is);
    });
    return () => { late = true; };
  }, [text, property]);
  return read;
}

const understood = (t: T, d: DateRead | null) => (d?.is === "date" ? t(d.within ? `date.${d.within}` : "date.day", { day: t.date(d.at, d.within) }) : undefined);

function DateField({ name, label, value, set: put, read }: { name: string; label: string; value: string; set: (text: string) => void; read: DateRead | null }) {
  const t = useT();
  const flaw = read?.is === "flaw" ? read.flaw : null;
  return (
    <Field label={label} error={flaw ? t(`date.${flaw}`) : undefined} hint={<span aria-live="polite">{flaw ? null : understood(t, read) ?? t("date.hint")}</span>}>
      <input type="text" name={name} autoComplete="off" maxLength={40} aria-invalid={flaw !== null} value={value} onChange={(e) => put(e.target.value)} />
    </Field>
  );
}

/** `null` if an end is not a date, or the period ends before it starts. */
function periodOf(from: DateRead | null, to: DateRead | null): Period | null {
  if ((from && from.is !== "date") || (to && to.is !== "date") || (from && to && from.at > to.last)) return null;
  return { from: from?.at ?? null, to: to?.last ?? null, from_within: from?.within ?? null, to_within: to?.within ?? null };
}

function Relate({ ids }: { ids: [number, number] }) {
  const t = useT();
  const entities = useApp((s) => s.entities);
  const [turned, setTurned] = useState(false);
  const relation = useRelation();
  const [sure, setSure] = useState<Confidence>("likely");
  const [since, setSince] = useState("");
  const [until, setUntil] = useState("");
  const [share, setShare] = useState("");
  const [start, end] = [useDate(since), useDate(until)];
  const turnedAround = start?.is === "date" && end?.is === "date" && start.at > end.last;
  const [from, to] = turned ? [ids[1], ids[0]] : ids;
  const { said } = relation;
  const held = HOLDS.includes(said);
  const save = async () => {
    // What is shown can be older than what is typed.
    await act.attempt(async () => {
      const period = periodOf(await act.readDate(since), await act.readDate(until));
      if (said && period && await act.relate(from, to, said, sure, period, held ? share.trim() : "")) close();
    });
  };
  return (
    <Dialog title={t("relate.title")} onClose={close} onSubmit={() => void save()}
      actions={
        <>
          <button type="button" className="btn" onClick={close}>{t("cancel")}</button>
          <button type="submit" className="btn main" disabled={!said || periodOf(start, end) === null}>{t("relate.save")}</button>
        </>
      }>
      <p><b>{entities.get(from)?.display}</b> {said ? t.named("relation", said) : "…"} <b>{entities.get(to)?.display}</b> <button type="button" className="quiet" onClick={() => setTurned(!turned)}>{t("relate.turn")}</button></p>
      <RelationFields of={relation} />
      {held ? <Field label={t("relate.share")} hint={t("relate.share_hint")}><input type="text" name="share" autoComplete="off" value={share} onChange={(e) => setShare(e.target.value)} /></Field> : null}
      <Field label={t("details.confidence")}><ConfidenceSelect value={sure} onChange={setSure} /></Field>
      <div className="two">
        <DateField name="since" label={t("relate.since")} value={since} set={setSince} read={start} />
        <DateField name="until" label={t("relate.until")} value={until} set={setUntil} read={end} />
      </div>
      {turnedAround ? <p className="err" role="alert">{t("date.turned")}</p> : null}
    </Dialog>
  );
}

function Fact({ id }: { id: number }) {
  const t = useT();
  const name = useApp((s) => s.entities.get(id)?.display);
  const [property, setProperty] = useState("");
  const [value, setValue] = useState("");
  const [sure, setSure] = useState<Confidence>("confirmed");
  const date = useDate(value, property.trim());
  const flaw = date?.is === "flaw" ? date.flaw : null;
  const ready = property.trim() && value.trim() && (!flaw || flaw === "unreadable");
  return (
    <Dialog title={t("fact.title", { name: name ?? "" })} onClose={close} onSubmit={() => { if (ready) void act.addFact(id, property.trim(), value.trim(), sure).then((ok) => ok && close()); }}
      actions={
        <>
          <button type="button" className="btn" onClick={close}>{t("cancel")}</button>
          <button type="submit" className="btn main" disabled={!ready}>{t("fact.save")}</button>
        </>
      }>
      <Field label={t("fact.name")}><input type="text" name="property" autoFocus autoComplete="off" value={property} onChange={(e) => setProperty(e.target.value)} /></Field>
      <Field label={t("fact.value")} error={flaw && flaw !== "unreadable" ? t(`date.${flaw}`) : undefined} hint={flaw === "unreadable" ? t("fact.no_date") : understood(t, date)}><input type="text" name="value" autoComplete="off" value={value} onChange={(e) => setValue(e.target.value)} /></Field>
      <Field label={t("details.confidence")}><ConfidenceSelect value={sure} onChange={setSure} /></Field>
    </Dialog>
  );
}

function Put({ ids }: { ids: number[] }) {
  const t = useT();
  const here = useApp((s) => s.graph);
  const graphs = useApp((s) => s.graphs);
  const others = ids.length ? graphs.filter((g) => g.id !== MAIN && g.id !== here) : [];
  const [to, setTo] = useState(0);
  const [name, setName] = useState("");
  const ready = to !== 0 || name.trim() !== "";
  const save = () => {
    if (ready) void (to ? act.putInto(to, ids) : act.newGraph(name.trim(), ids)).then((ok) => ok && close());
  };
  return (
    <Dialog title={t(ids.length ? "graphs.put_title" : "graphs.new")} onClose={close} onSubmit={save} actions={
      <>
        <button type="button" className="btn" onClick={close}>{t("cancel")}</button>
        <button type="submit" className="btn main" disabled={!ready}>{t(to ? "graphs.put_do" : "graphs.create")}</button>
      </>
    }>
      <p>{ids.length ? t("graphs.put_text", { count: ids.length }) : t("graphs.new_text")}</p>
      {others.length ? (
        <Field label={t("graphs.which")}>
          <select name="graph" value={to} onChange={(e) => setTo(Number(e.target.value))}>
            <option value={0}>{t("graphs.a_new_one")}</option>
            {others.map((g) => <option key={g.id} value={g.id}>{g.name}</option>)}
          </select>
        </Field>
      ) : null}
      {to ? null : <Field label={t("graphs.name")}><input type="text" name="graph-name" autoFocus autoComplete="off" maxLength={200} value={name} onChange={(e) => setName(e.target.value)} /></Field>}
    </Dialog>
  );
}

function EditGraph({ graph }: { graph: GraphRow }) {
  const t = useT();
  const [name, setName] = useState(graph.name);
  const ready = name.trim() !== "";
  return (
    <Dialog title={t("graphs.edit", { name: graph.name })} onClose={close} onSubmit={() => { if (ready) void act.renameGraph(graph.id, name.trim()).then((ok) => ok && close()); }} actions={
      <>
        <button type="button" className="btn danger" id="delete-graph" onClick={() => { close(); void act.deleteGraph(graph.id); }}>{t("graphs.delete")}</button>
        <span className="grow" />
        <button type="button" className="btn" onClick={close}>{t("cancel")}</button>
        <button type="submit" className="btn main" disabled={!ready}>{t("graphs.rename")}</button>
      </>
    }>
      <Field label={t("graphs.name")}><input type="text" name="graph-name" autoFocus autoComplete="off" maxLength={200} value={name} onChange={(e) => setName(e.target.value)} /></Field>
      <p className="muted">{t("graphs.delete_text")}</p>
    </Dialog>
  );
}

function Confirm({ title, text, yes, no = "cancel", values, danger, run }: Extract<Ask, { is: "confirm" }>) {
  const t = useT();
  return (
    <Dialog title={t(title, values)} onClose={close} onSubmit={() => { close(); void run(); }} actions={
      <>
        <button type="button" className="btn" autoFocus onClick={close}>{t(no)}</button>
        <button type="submit" className={danger ? "btn danger" : "btn main"}>{t(yes)}</button>
      </>
    }>
      <p>{t(text, values)}</p>
    </Dialog>
  );
}
