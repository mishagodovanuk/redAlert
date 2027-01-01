import type { Insights, Rule, RuleRow, When } from "@osint/client";
import { ApiFailure } from "@osint/client";
import { useState } from "react";
import * as act from "./app/actions";
import { get, useApp } from "./app/state";
import { known, useT } from "./app/text";
import { type Row, type Shelf, ShelfPage } from "./shelf";
import { Check, Flaws, Languages, Num, Types, useForm } from "./sources/form";
import { read, write } from "./sources/record";
import { alone, conditions } from "./work/rule";

const COMMON = { types: ["ip"], relations: [], used_by_many: false };

const row = ({ id, revision, rule }: RuleRow): Row<Rule> => ({ id, revision, item: rule });

const RULES: Shelf<Rule> = {
  page: "rules",
  list: "rules",
  one: "rule",
  words: {
    title: "nav.rules", text: "rules.text", none: "rules.none", create: "rules.create", new: "rules.new", defaults: "rules.defaults",
    back: "say.rule_back", deleted: "say.rule_deleted", saved: "say.rule_saved", had_defaults: "say.default_rules", no_defaults: "say.no_default_rules",
    trash: "rules.trash", purge: "rules.purge", import: "rules.import", export: "rules.export"
  },
  rows: () => get().rules.map(row),
  load: act.loadRules,
  add: (rule) => act.call({ op: "rule.add", args: { rule } }),
  update: async ({ id, revision }, rule) => row(await act.call({ op: "rule.update", args: { id, base: revision, rule } })),
  drop: (id, gone) => (gone ? act.call({ op: "rule.delete", args: { id } }) : act.call({ op: "rule.restore", args: { id } })),
  defaults: () => act.call({ op: "rule.defaults" }),
  trash: async () => (await act.call({ op: "rule.trash" })).map(row),
  purge: (id) => act.call({ op: "rule.purge", args: { id } }),
  history: async (id) => (await act.call({ op: "rule.history", args: { id } })).map(({ rule, ...v }) => ({ ...v, item: rule })),
  yaml: (rule) => act.call({ op: "rule.yaml", args: { rule } }),
  parse: (text) => act.call({ op: "rule.parse", args: { text } }),
  blank: () => ({ name: "", description: "", types: ["domain"], common: COMMON, at_least: 3, dates: null })
};

export function Rules() {
  const t = useT();
  useApp((s) => s.rules);
  return (
    <ShelfPage of={RULES} columns={<th>{t("rules.looks_for")}</th>} cells={(r) => <td><Conditions of={r} /></td>}>
      {(rule, change) => <Fields rule={rule} change={change} />}
    </ShelfPage>
  );
}

function Conditions({ of }: { of: Rule }) {
  const t = useT();
  return <ul className="conditions">{conditions(t, of).map((c) => <li key={c}>{c}</li>)}</ul>;
}

function Fields({ rule, change }: { rule: Rule; change: (next: Rule) => void }) {
  const t = useT();
  const { common, dates } = rule;
  return (
    <>
      <Languages at="name" label={t("edit.name")} line />
      <Languages at="description" label={t("rules.description")} hint={t("rules.description_hint")} />
      <Types at="types" label={t("rules.types")} />
      <section className="step" aria-labelledby="rule-common">
        <h2 id="rule-common">{t("rules.common")}</h2>
        <label className="chk"><input type="checkbox" name="common" checked={common !== null} onChange={(e) => change(e.target.checked ? { ...rule, common: COMMON, at_least: Math.max(2, rule.at_least) } : alone(rule))} />{t("rules.has_common")}</label>
        {common ? (
          <>
            <Types at="common.types" label={t("rules.common_types")} />
            <Types at="common.relations" of="relation" label={t("rules.relations")} hint={t("rules.relations_hint")} />
            <Num at="at_least" label={t("rules.at_least")} hint={t("rules.at_least_hint")} max={10_000} />
            <Check at="common.used_by_many" label={t("rules.used_by_many")} />
          </>
        ) : null}
      </section>
      <section className="step" aria-labelledby="rule-dates">
        <h2 id="rule-dates">{t("rules.dates")}</h2>
        {common ? <label className="chk"><input type="checkbox" name="dates" checked={dates !== null} onChange={(e) => change({ ...rule, dates: e.target.checked ? { first: { thing: "registered" }, second: null, days: 2 } : null })} />{t("rules.has_dates")}</label> : null}
        {dates ? (
          <>
            <Moment at="dates.first" label={t("rules.first")} linked={common !== null} />
            <Moment at="dates.second" label={t("rules.second")} linked={common !== null} other />
            <Num at="dates.days" label={t("rules.days")} hint={t("rules.days_hint")} max={3660} />
          </>
        ) : null}
        <Flaws at="dates" />
      </section>
      <datalist id="known-dates">{known("property").filter((x) => DATED.has(x)).map((x) => <option key={x} value={x}>{t.named("property", x)}</option>)}</datalist>
      <Try rule={rule} />
    </>
  );
}

/** Known date properties. Others can be typed in. */
const DATED = new Set(["registered", "expires", "first_seen", "last_seen", "last_reported"]);
type Kind = "together" | "link" | "thing" | "common";
const kindOf = (w: When | null): Kind => (w === null ? "together" : w === "link" ? "link" : "thing" in w ? "thing" : "common");

/** `linked`: the rule has a shared neighbour. */
function Moment({ at, label, linked, other }: { at: string; label: string; linked: boolean; other?: boolean }) {
  const t = useT();
  const { record, change } = useForm();
  const value = (read(record, at) ?? null) as When | null;
  const kind = kindOf(value);
  const name = value && typeof value !== "string" ? ("thing" in value ? value.thing : value.common) : "registered";
  const put = (to: Kind, as = name) => change((r) => write(r, at, to === "together" ? null : to === "link" ? "link" : { [to]: as }));
  const kinds: Kind[] = [...(linked && other ? ["together" as const] : []), "thing", ...(linked ? ["link" as const] : []), ...(linked && other ? ["common" as const] : [])];
  return (
    <fieldset data-field={at} className="moment">
      <legend>{label}</legend>
      <div className="row">
        <select name={at} aria-label={label} value={kind} onChange={(e) => put(e.target.value as Kind)}>
          {(kinds.includes(kind) ? kinds : [...kinds, kind]).map((k) => <option key={k} value={k}>{t(`rules.from_${k}`)}</option>)}
        </select>
        {kind === "thing" || kind === "common" ? <input type="text" className="mono" name={`${at}.name`} list="known-dates" autoComplete="off" spellCheck={false} aria-label={t("rules.property")} placeholder={t("rules.property")} value={name} onChange={(e) => put(kind, e.target.value)} /> : null}
      </div>
      {at === "dates.first" ? <Flaws at={at} /> : null}
    </fieldset>
  );
}

/** Live preview of an unsaved rule. */
function Try({ rule }: { rule: Rule }) {
  const t = useT();
  const open = useApp((s) => s.info?.name);
  const entities = useApp((s) => s.entities);
  const { found } = useForm();
  const [answer, setAnswer] = useState<{ of: Rule; is: Insights } | null>(null);
  const [busy, setBusy] = useState(false);
  if (!open) return <p className="muted">{t("rules.no_case")}</p>;
  const ask = async () => {
    setBusy(true);
    try {
      setAnswer({ of: rule, is: await act.call({ op: "rule.try", args: { rule } }) });
    } catch (e) {
      if (e instanceof ApiFailure) found?.(e.flaws);
      act.failed(e);
    } finally {
      setBusy(false);
    }
  };
  const now = answer?.of === rule ? answer.is : null;
  return (
    <div className="step" id="try">
      <button type="button" className="btn" disabled={busy} onClick={() => void ask()}>{t("rules.try", { name: open })}</button>
      <div aria-live="polite">
        {now ? <p>{t(now.items.length ? "rules.tried" : "rules.tried_none", { count: now.items.length + now.more })}</p> : null}
        {now?.items.length ? <ul>{now.items.slice(0, 5).map((i) => <li key={i.about}>{entities.get(i.about)?.display} ({t.number(i.count)})</li>)}</ul> : null}
      </div>
    </div>
  );
}
