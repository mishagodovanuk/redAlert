// Form fields shared by several dialogs.
import { useEffect, useState } from "react";
import * as act from "../app/actions";
import { useApp } from "../app/state";
import { useT } from "../app/text";
import { LOOKS } from "../graph/types";
import { Field, TypeIcon } from "../parts/parts";

/** Entities from text, one per line. `entries` is null while a type is missing. */
export function usePasted(given = "", first = "") {
  const [text, setText] = useState(first);
  const [type, setType] = useState(given);
  const [other, setOther] = useState("");
  const [found, setFound] = useState<Map<string, string | null>>(new Map());
  const lines = [...new Set(text.split("\n").map((l) => l.trim()).filter(Boolean))];

  useEffect(() => {
    if (type) return;
    let current = true;
    const timer = setTimeout(() => {
      Promise.all(lines.slice(0, 200).map(async (l) => [l, (await act.call({ op: "text.detect", args: { text: l } }))[0] ?? null] as const))
        .then((f) => current && setFound(new Map(f)), () => {});
    }, 120);
    return () => { current = false; clearTimeout(timer); };
  }, [text, type]);

  const custom = type === "+";
  const chosen = custom ? other.trim() : type;
  const badName = custom && other !== "" && !/^[a-z][a-z0-9_]{0,39}$/.test(other.trim());
  const typeOf = (l: string) => chosen || found.get(l) || null;
  const typed = lines.flatMap((value) => { const x = typeOf(value); return x ? [{ type: x, value }] : []; });
  return { text, setText, type, setType, other, setOther, lines, custom, chosen, badName, typeOf, entries: badName || typed.length < lines.length ? null : typed };
}

export function PastedFields({ of: p, label, rows, onEnter }: { of: ReturnType<typeof usePasted>; label: string; rows: number; onEnter?: () => void }) {
  const t = useT();
  const known = useApp((s) => s.entities);
  const counts = Map.groupBy(p.lines.map(p.typeOf), (x) => x);
  const types = [...new Set([...Object.keys(LOOKS), ...[...known.values()].map((e) => e.type)])];
  return (
    <>
      <Field label={label} hint={t("add.hint")}>
        <textarea name="values" rows={rows} autoFocus spellCheck={false} autoComplete="off" value={p.text} onChange={(e) => p.setText(e.target.value)}
          onKeyDown={(e) => { if (onEnter && e.key === "Enter" && !e.shiftKey && !p.text.includes("\n")) { e.preventDefault(); onEnter(); } }} />
      </Field>
      <Field label={t("add.type")}>
        <select value={p.type} onChange={(e) => p.setType(e.target.value)}>
          <option value="">{t("add.detect")}</option>
          {types.map((x) => <option key={x} value={x}>{t.named("type", x)}</option>)}
          <option value="+">{t("add.new_type")}</option>
        </select>
      </Field>
      {p.custom ? (
        <Field label={t("add.type_name")} hint={t("add.type_hint")} error={p.badName ? t("add.type_bad") : undefined}>
          <input type="text" name="type-name" autoComplete="off" spellCheck={false} value={p.other} onChange={(e) => p.setOther(e.target.value)} />
        </Field>
      ) : null}
      {!p.chosen && counts.has("email") ? <p className="small muted">{t("add.fediverse")}</p> : null}
      {!p.chosen && p.lines.length ? (
        <div className="row" aria-live="polite">
          {[...counts].map(([x, l]) => x
            ? <span className="tag" key={x}><TypeIcon type={x} />{t.named("type", x)}{l.length > 1 ? ` ×${t.number(l.length)}` : ""}</span>
            : <span className="tag warn" key="?">{t("add.unknown", { count: l.length })}</span>)}
        </div>
      ) : null}
    </>
  );
}

const RELATIONS = ["related_to", "resolves_to", "alias_of", "name_server", "mail_handled_by", "secured_by", "covers", "registrant", "owned_by", "controlled_by", "subsidiary_of", "officer_of", "director_of", "founder_of", "located_in", "uses", "has_account", "same_owner", "part_of", "announced_by", "redirects_to", "may_have", "serves", "same_file", "identified_as", "reported_for"];

/** Relation, known or custom. */
export function useRelation() {
  const [relation, setRelation] = useState("related_to");
  const [own, setOwn] = useState("");
  return { relation, setRelation, own, setOwn, said: relation === "+" ? own.trim() : relation };
}

export function RelationFields({ of: r, hint }: { of: ReturnType<typeof useRelation>; hint?: string }) {
  const t = useT();
  return (
    <>
      <Field label={t("relate.relation")} hint={hint}>
        <select name="relation-kind" value={r.relation} onChange={(e) => r.setRelation(e.target.value)}>
          {RELATIONS.map((x) => <option key={x} value={x}>{t.named("relation", x)}</option>)}
          <option value="+">{t("relate.own")}</option>
        </select>
      </Field>
      {r.relation === "+" ? <Field label={t("relate.own_name")}><input type="text" name="relation" autoComplete="off" value={r.own} onChange={(e) => r.setOwn(e.target.value)} /></Field> : null}
    </>
  );
}
