// Tabs of the source editor. Together they cover every field of a record.
import { type ReactNode, useRef, useState } from "react";
import type { MappingRule, PagesBy, RequestBody, SaysRule, ServerLookup, SourceKind, SourceRequest } from "@osint/client";
import * as act from "../app/actions";
import { useApp } from "../app/state";
import { useT } from "../app/text";
import { LOOKS } from "../graph/types";
import { Icon } from "../parts/parts";
import { Changes, Check, Choice, Flaws, JsonText, Languages, Lines, Num, Pairs, Text, Types, useForm, Words } from "./form";
import { ListTab } from "./ListTab";
import { ScriptFields } from "./Script";
import { asKind, blankPages, blankRequest, blankRule, DNS_TYPES, EXAMPLES, KINDS, type Parked, type Tab, write } from "./record";
import { useAnswer } from "../work/answer";
import { HOLDS } from "../work/ownership";

const PLACE = "{{input.value}}";

export function TabFields({ tab }: { tab: Tab }) {
  switch (tab) {
    case "general": return <General />;
    case "input": return <Input />;
    case "request": return <Request />;
    case "auth": return <Auth />;
    case "list": return <ListTab />;
    case "response": return <ResponseTab />;
    case "mapping": return <Mapping />;
    case "limits": return <Limits />;
  }
}

/** Advanced fields, expanded if any is set. */
function More({ title, open, children }: { title: string; open: boolean; children: ReactNode }) {
  const [is] = useState(open);
  return <details className="more" open={is}><summary>{title}</summary>{children}</details>;
}

function General() {
  const t = useT();
  const { record, change } = useForm();
  const parked = useRef<Parked>({});
  const turn = (kind: SourceKind) => {
    const [next, rest] = asKind(record, kind, parked.current);
    parked.current = rest;
    change(() => next);
  };
  return (
    <>
      <Text at="name" label={t("edit.name")} placeholder={t("edit.name_example")} />
      <Languages at="description" label={t("edit.description")} />
      <label className="f" data-field="kind">
        <span>{t("source.kind")}</span>
        <select name="kind" value={record.kind} onChange={(e) => turn(e.target.value as SourceKind)}>
          {KINDS.map((k) => <option key={k} value={k}>{t(`kind.${k}`)}</option>)}
        </select>
        <small>{t("edit.kind_hint")}</small>
      </label>
      <Choice at="contact" label={t("edit.contact")} hint={t("edit.contact_hint")} options={[["passive", t("edit.passive")], ["active", t("edit.active")]]} />
      <Text at="origin" label={t("edit.origin")} hint={t("edit.origin_hint")} optional />
      <div className="two">
        <Words at="categories" label={t("library.categories")} hint={t("edit.commas")} />
        <Words at="tags" label={t("details.tags")} hint={t("edit.commas")} />
      </div>
      <Choice at="icon" label={t("edit.icon")} none={t("edit.icon_none")} options={[...Object.keys(LOOKS), "globe", "id-card"].map((k) => [k, k === "globe" ? t("edit.icon_globe") : k === "id-card" ? t("edit.icon_card") : t.named("type", k)])} />
      <Text at="website" label={t("edit.website")} optional />
      <Text at="docs" label={t("edit.docs")} optional />
      <Text at="terms" label={t("edit.terms")} optional />
      <Check at="non_commercial" label={t("edit.non_commercial")} />
      <div className="gap" />
      <Languages at="notes" label={t("details.notes")} />
      <Flaws at="schema" />
    </>
  );
}

function Input() {
  const t = useT();
  const { record } = useForm();
  const site = record.kind === "site";
  const phone = record.kind === "phone";
  return (
    <>
      <Types at="input.types" label={t("edit.accepts")} hint={record.kind === "link" ? t("edit.accepts_link") : site ? t("site.accepts") : undefined} {...((site || phone) && { among: [site ? "username" : "phone"] })} />
      {record.kind === "list" || phone ? <Flaws at="shares" /> : <Types at="shares" label={t("edit.shares")} hint={t("edit.shares_hint")} among={record.input.types} />}
      <Text at="input.pattern" label={t("edit.pattern")} hint={t("edit.pattern_hint", { group: "(?P<host>.+)", place: "{{input.host}}" })} optional mono />
      <Changes at="input.change" label={t("edit.clean")} hint={t("edit.clean_hint")} />
      {record.kind === "http" ? <Pairs at="input.numbers" label={t("edit.numbers")} hint={t("edit.numbers_hint", { place: "{{input.number}}" })} add={t("edit.numbers_add")} name={t("edit.register")} value={t("edit.numbers_form")} /> : <Flaws at="input.numbers" />}
      <Pairs at="input.params" label={t("edit.params")} hint={t("edit.params_hint", { example: "{{param.name}}" })} add={t("edit.params_add")} name={t("edit.key")} value={t("edit.default")} />
    </>
  );
}

function Request() {
  const { record } = useForm();
  return record.kind === "link" ? <LinkFields /> : record.kind === "dns" ? <DnsFields /> : record.kind === "list" ? <ListFile /> : record.kind === "site" ? <SitePages /> : record.kind === "phone" ? <PhoneFields /> : record.kind === "script" ? <ScriptFields /> : <HttpFields />;
}

/** The list address must not depend on the input. */
function ListFile() {
  const t = useT();
  const { record, change } = useForm();
  const request = record.requests[0];
  return (
    <>
      <p className="note">{t("list.file_text")}</p>
      {request ? <OneRequest at="requests[0]" request={request} index={0} alone remove={() => {}} /> : <button type="button" className="btn" onClick={() => change((r) => ({ ...r, requests: [{ ...blankRequest("list"), url: "https://" }] }))}>{t("list.file_add")}</button>}
      <Flaws at="requests" />
    </>
  );
}

/** Profile page and the request used for the check. */
function SitePages() {
  const t = useT();
  const { record, change } = useForm();
  const request = record.requests[0];
  return (
    <>
      <Text at="site.page" label={t("site.page")} hint={t("site.page_hint", { place: PLACE })} mono />
      <h3>{t("site.request")}</h3>
      <small className="muted block">{t("site.request_hint")}</small>
      {request ? <OneRequest at="requests[0]" request={request} index={0} alone remove={() => {}} /> : <button type="button" className="btn" onClick={() => change((r) => ({ ...r, requests: [{ ...blankRequest("main"), url: "https://" }] }))}>{t("site.request_add")}</button>}
      <Flaws at="requests" />
    </>
  );
}

function LinkFields() {
  const t = useT();
  return <Text at="link" label={t("edit.page")} hint={t("edit.address_hint", { place: PLACE })} mono rows={2} />;
}

function DnsFields() {
  const t = useT();
  const { record, change } = useForm();
  const records = record.dns?.records ?? [];
  const list = [...new Set([...DNS_TYPES, ...records])];
  return (
    <>
      <fieldset data-field="dns.records">
        <legend>{t("edit.dns_records")}</legend>
        <small className="muted">{t("edit.dns_records_hint")}</small>
        <div className="chks">
          {list.map((x) => (
            <label className="chk mono" key={x}>
              <input type="checkbox" checked={records.includes(x)} onChange={(e) => change((r) => write(r, "dns.records", e.target.checked ? [...records, x] : records.filter((v) => v !== x)))} />{x}
            </label>
          ))}
        </div>
        <Flaws at="dns.records" />
      </fieldset>
      <Words at="dns.servers" label={t("edit.dns_servers")} hint={t("edit.dns_servers_hint")} mono />
    </>
  );
}

function PhoneFields() {
  const t = useT();
  return (
    <>
      <p className="note">{t("phone.text")}</p>
      <Text at="phone.country" label={t("phone.country")} hint={t("phone.country_hint")} optional mono />
    </>
  );
}

function HttpFields() {
  const t = useT();
  const { record, change } = useForm();
  const [shape, setShape] = useState(0);
  const list = record.requests;
  const add = () => {
    let n = list.length + 1;
    while (list.some((q) => q.id === `step${n}`)) n++;
    change((r) => ({ ...r, requests: [...r.requests, { ...blankRequest(`step${n}`), url: "https://" }] }));
  };
  return (
    <>
      {list.map((q, i) => <OneRequest key={`${shape} ${i}`} at={`requests[${i}]`} request={q} index={i} alone={list.length === 1} remove={() => { change((r) => ({ ...r, requests: r.requests.toSpliced(i, 1) })); setShape(shape + 1); }} />)}
      <button type="button" className="btn" onClick={add}>{t("edit.next_request")}</button>
      <small className="muted block">{t("edit.next_request_hint", { example: "{{main.id}}" })}</small>
    </>
  );
}

const BODIES = ["none", "json", "form", "raw"] as const;

function OneRequest({ at, request, index, alone, remove }: { at: string; request: SourceRequest; index: number; alone: boolean; remove: () => void }) {
  const t = useT();
  const { record, change } = useForm();
  const parked = useRef<Record<string, unknown>>({});
  const list = record.kind === "list";
  const only = list || record.kind === "site";
  const body = request.body ? (Object.keys(request.body)[0] as (typeof BODIES)[number]) : "none";
  const turn = (next: string) => {
    if (request.body) Object.assign(parked.current, request.body);
    const value = parked.current[next] ?? (next === "raw" ? "" : {});
    change((r) => write(r, `${at}.body`, next === "none" ? null : ({ [next]: value } as RequestBody)));
  };
  const pages = request.pages;
  const page = (by: PagesBy | "") => {
    if (pages) parked.current[`pages ${pages.by}`] = pages;
    change((r) => write(r, `${at}.pages`, by ? (parked.current[`pages ${by}`] ?? blankPages(by)) : null));
  };
  const lookup: ServerLookup = { url: "https://", rows: "$[*]", keys: "$.keys[*]", server: "$.server", by: "domain_suffix" };
  const fields = (
    <>
      <div className="addr">
        <Choice at={`${at}.method`} label={t("edit.method")} options={[["get", "GET"], ["post", "POST"]]} />
        <Text at={`${at}.url`} label={t("ask.address")} hint={list ? undefined : t("edit.address_hint", { place: PLACE })} mono />
      </div>
      <Pairs at={`${at}.query`} label={t("edit.query")} add={t("edit.query_add")} name={t("edit.key")} />
      <Pairs at={`${at}.headers`} label={t("edit.headers")} hint={t("edit.headers_hint")} add={t("edit.headers_add")} name={t("edit.key")} />
      <label className="f" data-field={`${at}.body`}>
        <span>{t("edit.body")}</span>
        <select value={body} onChange={(e) => turn(e.target.value)}>{BODIES.map((b) => <option key={b} value={b}>{t(`body.${b}`)}</option>)}</select>
        {body === "none" ? <Flaws at={`${at}.body`} /> : null}
      </label>
      {body === "json" ? <JsonText at={`${at}.body.json`} label={t("body.json")} hint={t("edit.json_hint", { place: PLACE })} />
        : body === "form" ? <Pairs at={`${at}.body.form`} label={t("body.form")} add={t("edit.form_add")} name={t("edit.key")} />
        : body === "raw" ? <Text at={`${at}.body.raw`} label={t("body.raw")} mono rows={5} /> : null}
      {body !== "none" ? <Flaws at={`${at}.body`} /> : null}
      {only ? null : <label className="f" data-field={`${at}.pages`}>
        <span>{t("edit.pages")}</span>
        <select name={`${at}.pages`} value={pages?.by ?? ""} onChange={(e) => page(e.target.value as PagesBy | "")}>
          <option value="">{t("pages.none")}</option>
          {(["number", "cursor", "link"] as const).map((b) => <option key={b} value={b}>{t(`pages.${b}`)}</option>)}
        </select>
        <Flaws at={`${at}.pages.by`} />
        {pages ? <small>{t(`pages.${pages.by}_hint`, { place: "{{page}}" })}</small> : null}
      </label>}
      {pages && !only ? (
        <div className="two">
          {pages.by === "number" ? (
            <>
              <Num at={`${at}.pages.start`} label={t("pages.start")} max={1_000_000} />
              <Num at={`${at}.pages.step`} label={t("pages.step")} max={100_000} />
            </>
          ) : <Text at={`${at}.pages.next`} label={t(pages.by === "link" ? "pages.next_link" : "pages.next")} mono />}
          <Num at={`${at}.pages.most`} label={t("pages.most")} hint={t("pages.most_hint")} max={100} />
        </div>
      ) : null}
      {only ? null : <More title={t("edit.more")} open={request.types.length > 0 || !!request.pattern || !!request.server_lookup || Object.keys(request.take).length > 0 || request.id !== "main" || !!request.register || request.choose}>
        <Text at={`${at}.id`} label={t("edit.request_id")} hint={t("edit.request_id_hint")} mono />
        <Types at={`${at}.types`} label={t("edit.only_types")} hint={t("edit.only_types_hint")} among={record.input.types} />
        <Text at={`${at}.pattern`} label={t("edit.pattern")} hint={t("edit.request_pattern_hint")} optional mono />
        <Text at={`${at}.register`} label={t("edit.request_register")} hint={t("edit.request_register_hint", { place: "{{input.number}}" })} optional mono />
        <Check at={`${at}.choose`} label={t("edit.choose")} />
        <small className="muted block">{t("edit.choose_hint")}</small>
        <Pairs at={`${at}.take`} label={t("edit.take")} hint={t("edit.take_hint")} add={t("edit.take_add")} name={t("edit.key")} value={t("edit.path")} />
        <label className="chk">
          <input type="checkbox" checked={!!request.server_lookup} onChange={(e) => {
            if (request.server_lookup) parked.current.lookup = request.server_lookup;
            change((r) => write(r, `${at}.server_lookup`, e.target.checked ? (parked.current.lookup ?? lookup) : null));
          }} />{t("edit.lookup")}
        </label>
        <small className="muted block">{t("edit.lookup_hint", { place: "{{server}}" })}</small>
        {request.server_lookup ? (
          <div className="maprow">
            <Text at={`${at}.server_lookup.url`} label={t("edit.lookup_url")} mono />
            <Text at={`${at}.server_lookup.rows`} label={t("edit.lookup_rows")} mono />
            <Text at={`${at}.server_lookup.keys`} label={t("edit.lookup_keys")} mono />
            <Text at={`${at}.server_lookup.server`} label={t("edit.lookup_server")} mono />
            <Choice at={`${at}.server_lookup.by`} label={t("edit.lookup_by")} options={[["domain_suffix", t("edit.by_domain")], ["ip_range", t("edit.by_ip")], ["number_range", t("edit.by_number")]]} />
          </div>
        ) : null}
      </More>}
    </>
  );
  if (alone) return fields;
  return (
    <section className="maprow" aria-label={request.id}>
      <div className="row"><h3 className="grow">{t("edit.request_n", { number: index + 1 })} <span className="mono muted">{request.id}</span></h3>
        <button type="button" className="quiet" onClick={remove}>{t("edit.request_remove")}</button>
      </div>
      {fields}
    </section>
  );
}

function Auth() {
  const t = useT();
  const { record, change } = useForm();
  const keys = useApp((s) => s.keys);
  const parked = useRef(record.auth);
  const auth = record.auth;
  const script = record.kind === "script";
  const places = ["header", "query", "bearer", "basic"] as const;
  const turn = (place: string) => {
    if (auth) parked.current = auth;
    if (!place) return change((r) => ({ ...r, auth: null }));
    const named = !script && (place === "header" || place === "query");
    const before = auth ?? parked.current;
    change((r) => ({
      ...r,
      auth: { credential: "", optional: false, ...before, place: place as (typeof places)[number], name: named ? (before?.name ?? parked.current?.name ?? "") : null }
    }));
  };
  return (
    <>
      <label className="f" data-field="auth.place">
        <span>{t("edit.sign_in")}</span>
        <select value={auth ? (script ? "header" : auth.place) : ""} onChange={(e) => turn(e.target.value)}>
          <option value="">{t("auth.none")}</option>
          {script ? <option value="header">{t("auth.script")}</option> : places.map((p) => <option key={p} value={p}>{t(`auth.${p}`)}</option>)}
        </select>
        <small>{auth ? t(script ? "auth.script_hint" : `auth.${auth.place}_hint`) : t("auth.none_hint")}</small>
      </label>
      {auth ? (
        <>
          {!script && (auth.place === "header" || auth.place === "query") ? <Text at="auth.name" label={t(auth.place === "header" ? "auth.header_name" : "auth.query_name")} mono /> : null}
          <Text at="auth.credential" label={t("auth.key")} hint={t("auth.key_hint")} list="known-keys" />
          <datalist id="known-keys">{[...keys].map((k) => <option key={k} value={k} />)}</datalist>
          {auth.credential && !keys.has(auth.credential) ? <p className="note warn">{t("auth.no_key", { name: auth.credential })}</p> : null}
          <Check at="auth.optional" label={t("auth.optional")} />
          <div className="gap" />
          <Text at="auth.sign_up" label={t("auth.sign_up")} hint={t("auth.sign_up_hint")} optional />
          <div className="two">
            <label className="f" data-field="auth.sample">
              <span>{t("auth.sample")}</span>
              <select name="auth.sample.type" value={auth.sample?.type ?? ""} onChange={(e) => {
                const type = e.target.value;
                change((r) => write(r, "auth.sample", type ? { type, value: auth.sample?.value || EXAMPLES[type] || "" } : null));
              }}>
                <option value="">{t("auth.no_sample")}</option>
                {[...new Set([...record.input.types, ...(auth.sample ? [auth.sample.type] : [])])].map((x) => <option key={x} value={x}>{t.named("type", x)}</option>)}
              </select>
              <Flaws at="auth.sample.type" />
              <small>{t("auth.sample_hint")}</small>
            </label>
            {auth.sample ? <Text at="auth.sample.value" label={t("test.sample")} mono /> : null}
          </div>
        </>
      ) : null}
    </>
  );
}

function ResponseTab() {
  const t = useT();
  const { kind, response: { format, columns } } = useForm().record;
  const list = kind === "list";
  if (kind === "site") return <SiteAnswers />;
  return (
    <>
      <Choice at="response.format" label={t("edit.format")} hint={t(`format.${format}_hint`)} options={(["json", "json_lines", "csv", "xml", "html", "text"] as const).filter((f) => !list || f !== "html").map((f) => [f, t(`format.${f}`)])} />
      {format === "csv" || columns.length ? <Words at="response.columns" label={t("edit.columns")} hint={t("edit.columns_hint")} mono /> : null}
      {list ? null : <Words at="response.nothing_found" label={t("edit.when_nothing")} hint={t("edit.codes_hint")} numbers />}
      <Words at="response.bad_key" label={t("edit.when_bad_key")} numbers />
      <Words at="response.rate_limited" label={t("edit.when_limited")} numbers />
      <Says />
    </>
  );
}

function SiteAnswers() {
  const t = useT();
  return (
    <>
      <p className="note">{t("site.answers")}</p>
      <Lines at="site.missing_texts" label={t("site.missing_texts")} hint={t("site.lines")} />
      <Lines at="site.found_texts" label={t("site.found_texts")} hint={t("site.found_hint", { place: PLACE })} />
      <Check at="site.moved_is_missing" label={t("site.moved")} />
      <div className="gap" />
      <Words at="response.nothing_found" label={t("site.missing_codes")} hint={t("site.missing_codes_hint")} numbers />
      <Lines at="site.blocked_texts" label={t("site.blocked_texts")} hint={t("site.blocked_hint")} />
      <Words at="response.rate_limited" label={t("edit.when_limited")} numbers />
      <Words at="response.bad_key" label={t("edit.when_bad_key")} numbers />
      <Text at="site.nobody" label={t("site.nobody")} hint={t("site.nobody_hint")} optional mono />
      <Flaws at="response.format" />
    </>
  );
}

const MEANINGS = ["answer", "nothing_found", "bad_key", "rate_limited", "unavailable", "refused"] as const;

/** Response rules, for APIs that report errors with status 200. */
function Says() {
  const t = useT();
  const { record, change } = useForm();
  const [shape, setShape] = useState(0);
  const says = record.response.says ?? [];
  const put = (next: SaysRule[]) => change((r) => write(r, "response.says", next));
  return (
    <section data-field="response.says" aria-labelledby="says">
      <h3 id="says">{t("says.title")}</h3>
      <small className="muted block">{t("says.hint")}</small>
      {says.map((_, i) => (
        <section key={`${shape} ${i}`} className="maprow" aria-label={t("edit.rule_n", { number: i + 1 })}>
          <div className="row"><h3 className="grow">{t("edit.rule_n", { number: i + 1 })}</h3>
            <button type="button" className="quiet" onClick={() => { put(says.toSpliced(i, 1)); setShape(shape + 1); }}>{t("edit.rule_remove")}</button>
          </div>
          <div className="two">
            <Text at={`response.says[${i}].value`} label={t("says.value")} mono />
            <Text at={`response.says[${i}].matches`} label={t("says.matches")} mono />
            <Choice at={`response.says[${i}].means`} label={t("says.means")} options={MEANINGS.map((m) => [m, t(`says.${m}`)])} />
          </div>
        </section>
      ))}
      <Flaws at="response.says" />
      <button type="button" className="btn" onClick={() => put([...says, { value: "$.status", matches: "^ok$", means: "answer" }])}>{t("edit.rule_add")}</button>
    </section>
  );
}

function Mapping() {
  const t = useT();
  const { record, change } = useForm();
  // Rules have no id. Changing the key on reorder resets their local state.
  const [shape, setShape] = useState(0);
  const reorder = (next: MappingRule[], focus: number) => {
    change((r) => ({ ...r, mapping: next }));
    setShape(shape + 1);
    requestAnimationFrame(() => document.querySelector<HTMLElement>(`section[data-field="mapping[${focus}]"]`)?.focus());
  };
  return (
    <>
      <p className="note">{t(record.kind === "list" ? "list.mapping_text" : record.kind === "site" ? "site.mapping_text" : record.kind === "phone" ? "phone.mapping_text" : "edit.mapping_text")}</p>
      {record.mapping.map((m, i) => <Rule key={`${shape} ${i}`} at={`mapping[${i}]`} rule={m} index={i} reorder={reorder} />)}
      <Flaws at="mapping" />
      <button type="button" className="btn" onClick={() => change((r) => ({ ...r, mapping: [...r.mapping, blankRule()] }))}>{t("edit.rule_add")}</button>
    </>
  );
}

function Rule({ at, rule, index, reorder }: { at: string; rule: MappingRule; index: number; reorder: (next: MappingRule[], focus: number) => void }) {
  const t = useT();
  const { record, change } = useForm();
  const parked = useRef<Partial<MappingRule>>({});
  const makes = rule.type !== null && rule.type !== undefined;
  const put = (next: Partial<MappingRule>) => change((r) => write(r, at, { ...rule, ...next }));
  const turn = (entity: boolean) => {
    parked.current = { ...parked.current, ...(makes ? { type: rule.type ?? null, relation: rule.relation ?? null, reverse: rule.reverse, official: rule.official ?? null, percent: rule.percent ?? null } : { property: rule.property ?? null, verdict: rule.verdict }) };
    const p = parked.current;
    put(entity
      ? { type: p.type ?? "domain", relation: p.relation ?? "related_to", reverse: p.reverse ?? false, official: p.official ?? null, percent: p.percent ?? null, property: null, verdict: false }
      : { type: null, relation: null, reverse: false, official: null, percent: null, property: p.property ?? "", verdict: p.verdict ?? false });
  };
  const earlier = record.mapping.slice(0, index).flatMap((m) => (m.id && m.type ? [[m.id, m.id] as const] : []));
  const move = (to: number) => reorder(record.mapping.with(index, record.mapping[to] as MappingRule).with(to, rule), to);
  const said = makes ? t.named("type", rule.type ?? "") : rule.property ? t.named("property", rule.property) : "…";
  return (
    <section className="maprow" tabIndex={-1} data-field={at} aria-label={t("edit.rule_n", { number: index + 1 })}>
      <div className="row">
        <h3 className="grow">{t("edit.rule_n", { number: index + 1 })} <span className="muted">{said}</span></h3>
        <button type="button" className="quiet" disabled={index === 0} aria-label={t("edit.earlier")} title={t("edit.earlier")} onClick={() => move(index - 1)}><Icon name="up" /></button>
        <button type="button" className="quiet" disabled={index === record.mapping.length - 1} aria-label={t("edit.later")} title={t("edit.later")} onClick={() => move(index + 1)}><Icon name="down" /></button>
        <button type="button" className="quiet" onClick={() => reorder(record.mapping.toSpliced(index, 1), Math.max(0, index - 1))}>{t("edit.rule_remove")}</button>
      </div>
      <div className="two">
        <Text at={`${at}.each`} label={t("edit.rows")} hint={t("edit.rows_hint")} mono />
        <Text at={`${at}.value`} label={t("edit.value")} hint={t("edit.value_hint")} mono />
      </div>
      <fieldset className="chks">
        <legend>{t("edit.becomes")}</legend>
        <label className="chk"><input type="radio" name={`${at}.becomes`} checked={makes} onChange={() => turn(true)} />{t("edit.an_entity")}</label>
        <label className="chk"><input type="radio" name={`${at}.becomes`} checked={!makes} onChange={() => turn(false)} />{t("edit.a_fact")}</label>
      </fieldset>
      <div className="two">
        {makes ? (
          <>
            <Text at={`${at}.type`} label={t("table.type")} list="known-types" mono />
            <Text at={`${at}.relation`} label={t("edit.link_says")} list="known-relations" mono />
          </>
        ) : <Text at={`${at}.property`} label={t("edit.fact_name")} hint={t("edit.fact_name_hint")} mono />}
        <Choice at={`${at}.confidence`} label={t("details.confidence")} options={(["confirmed", "likely", "possible"] as const).map((c) => [c, t(`confidence.${c}`)])} />
        <Choice at={`${at}.from`} label={t("edit.starts_at")} none={t("edit.the_input")} options={earlier} />
      </div>
      {makes ? null : <Check at={`${at}.verdict`} label={t("edit.verdict")} />}
      <Changes at={`${at}.change`} label={t("edit.change_value")} />
      <More title={t("edit.more")} open={Boolean(rule.id || rule.request || (rule.join !== null && rule.join !== undefined) || rule.keep_matching || rule.skip_matching || rule.reverse || rule.official || rule.percent || rule.valid_from || rule.valid_to)}>
        {makes ? <Check at={`${at}.reverse`} label={t("edit.reverse")} /> : null}
        <div className="two">
          <Text at={`${at}.join`} label={t("edit.join")} hint={t("edit.join_hint")} optional mono />
          <Text at={`${at}.keep_matching`} label={t("edit.keep")} optional mono />
          <Text at={`${at}.skip_matching`} label={t("edit.skip")} optional mono />
          {record.kind === "http" && (record.requests.length > 1 || rule.request) ? <Choice at={`${at}.request`} label={t("edit.from_request")} none={t("edit.any_request")} options={record.requests.map((q) => [q.id, q.id])} /> : null}
          <Text at={`${at}.id`} label={t("edit.rule_id")} hint={t("edit.rule_id_hint")} optional mono />
          <Text at={`${at}.valid_from`} label={t("edit.valid_from")} hint={t("edit.path")} optional mono />
          <Text at={`${at}.valid_to`} label={t("edit.valid_to")} hint={t("edit.path")} optional mono />
        </div>
        {rule.type === "person" || rule.type === "company" || rule.official ? (
          <>
            <label className="chk"><input type="checkbox" checked={!!rule.official} onChange={(e) => put({ official: e.target.checked ? { register: "", number: "$", change: [] } : null })} />{t("edit.official")}</label>
            <small className="muted block">{t("edit.official_hint")}</small>
            {rule.official ? <div className="two"><Text at={`${at}.official.register`} label={t("edit.register")} mono /><Text at={`${at}.official.number`} label={t("edit.number")} mono /></div> : null}
            {rule.official ? <Changes at={`${at}.official.change`} label={t("edit.change_number")} /> : null}
          </>
        ) : <Flaws at={`${at}.official`} />}
        {(rule.relation && HOLDS.includes(rule.relation)) || rule.percent ? (
          <>
            <label className="chk"><input type="checkbox" checked={!!rule.percent} onChange={(e) => put({ percent: e.target.checked ? { value: "$", change: [] } : null })} />{t("edit.percent")}</label>
            <small className="muted block">{t("edit.percent_hint")}</small>
            {rule.percent ? <Text at={`${at}.percent.value`} label={t("edit.percent_value")} hint={t("edit.path")} mono /> : null}
            {rule.percent ? <Changes at={`${at}.percent.change`} label={t("edit.change_percent")} /> : null}
          </>
        ) : <Flaws at={`${at}.percent`} />}
      </More>
    </section>
  );
}

function Limits() {
  const t = useT();
  const sources = useApp((s) => s.sources);
  const editing = useApp((s) => s.editing);
  const { kind } = useForm().record;
  const list = kind === "list";
  const left = useAnswer(async () => (editing ? act.call({ op: "source.quota", args: { sources: [editing] } }) : []), editing ?? "");
  const quota = left === "failed" ? undefined : left?.[0];
  return (
    <>
      {quota?.allowances.length ? (
        <p id="limits-left">
          {t("run.left")}: {quota.allowances.map((a) => t(`run.left_${a.span}`, { left: a.left, limit: a.limit })).join(", ")}
          {quota.shared_with.length ? <span className="small muted block">{t("run.shared_limit", { names: quota.shared_with.join(", ") })}</span> : null}
        </p>
      ) : null}
      <p className="note">{t(kind === "script" ? "script.limits_text" : "limits.text")}</p>
      <div className="two">
        {(["per_second", "per_minute", "per_hour", "per_day"] as const).map((k) => <Num key={k} at={`limits.${k}`} label={t(`limits.${k}`)} optional max={1_000_000} />)}
        <Num at="limits.parallel" label={t("limits.parallel")} max={16} />
        <Num at="limits.retries" label={t("limits.retries")} max={5} />
        <Num at="limits.timeout_seconds" label={t("limits.timeout_seconds")} max={300} />
        <Num at="limits.results" label={t("limits.results")} max={10_000} />
        <Num at="limits.largest_reply_mb" label={t("limits.largest_reply_mb")} hint={t("limits.largest_hint")} max={200} />
        <Num at="limits.keep_hours" label={t(list ? "list.keep_hours" : "limits.keep_hours")} hint={t(list ? "list.keep_hint" : "limits.keep_hint")} max={2160} />
      </div>
      <Choice at="fallback" label={t("limits.fallback")} hint={t("limits.fallback_hint")} none={t("limits.nobody")} options={sources.filter((s) => s.id !== editing && s.kind !== "link").map((s) => [s.id, s.name])} />
    </>
  );
}
