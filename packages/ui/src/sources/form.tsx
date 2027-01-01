// Form inputs of the source editor. Fields are addressed by path, like the flaws from the engine.
import { createContext, type ReactNode, useContext, useEffect, useId, useState } from "react";
import type { Change, Flaw, LocalText, SourceRecord } from "@osint/client";
import { known, useT } from "../app/text";
import { LOOKS } from "../graph/types";
import { LANGUAGES, type Lang } from "../i18n";
import { Icon } from "../parts/parts";
import { covers, type Json, newStep, read, type Step, STEPS, stepOf, write } from "./record";

export type Form = {
  record: SourceRecord;
  change: (next: (r: SourceRecord) => SourceRecord) => void;
  flaws: Flaw[];
  /** Marks a field with invalid input that is not in the record yet. */
  broken: (field: string, is: boolean) => void;
  /** Flaws found outside of saving. */
  found?: (flaws: Flaw[]) => void;
};
const Context = createContext<Form | null>(null);
export const FormProvider = Context.Provider;
export function useForm(): Form {
  const f = useContext(Context);
  if (!f) throw new Error("no form");
  return f;
}

function useField<T>(at: string): [T, (v: T) => void] {
  const { record, change } = useForm();
  return [read(record, at) as T, (v) => change((r) => write(r, at, v))];
}

/** Flaws of a field and everything below it. */
function Flaws({ at, id }: { at: string; id?: string | undefined }) {
  const t = useT();
  const found = [...new Set(useForm().flaws.filter((f) => covers(at, f.field)).map((f) => f.flaw))];
  return found.length ? <small className="err" id={id}>{found.map((f) => t(`flaw.${f}`)).join(" ")}</small> : null;
}
const useFlawed = (at: string) => useForm().flaws.some((f) => covers(at, f.field));

type Common = { at: string; label: string; hint?: ReactNode };

export function Text({ at, label, hint, optional, mono, rows, list, placeholder }: Common & { optional?: boolean; mono?: boolean; rows?: number; list?: string; placeholder?: string }) {
  const [value, put] = useField<string | null | undefined>(at);
  const flawed = useFlawed(at);
  const id = useId();
  const common = {
    name: at, value: value ?? "", autoComplete: "off", spellCheck: rows !== undefined && !mono, className: mono ? "mono" : undefined, placeholder,
    "aria-invalid": flawed || undefined, "aria-describedby": flawed ? id : undefined
  };
  const got = (v: string) => put(optional && !v ? null : v);
  return (
    <label className="f" data-field={at}>
      <span>{label}</span>
      {rows ? <textarea {...common} rows={rows} onChange={(e) => got(e.target.value)} /> : <input type="text" {...common} list={list} onChange={(e) => got(e.target.value)} />}
      <Flaws at={at} id={id} />
      {hint ? <small>{hint}</small> : null}
    </label>
  );
}

/** Integer. Keeps the last valid value while the input is invalid, unless it is optional. */
export function Num({ at, label, hint, optional, max }: Common & { optional?: boolean; max: number }) {
  const [value, put] = useField<number | null | undefined>(at);
  const [text, setText] = useState(value?.toString() ?? "");
  const { broken } = useForm();
  const read = (s: string) => (s.trim() === "" && optional ? null : /^\d{1,9}$/.test(s.trim()) ? Number(s) : undefined);
  const now = read(text);
  useEffect(() => { if (now !== undefined && now !== (value ?? null)) setText(value?.toString() ?? ""); }, [value]);
  const bad = now === undefined;
  useBroken(at, bad, broken);
  const t = useT();
  return (
    <label className="f" data-field={at}>
      <span>{label}</span>
      <input type="number" name={at} min={0} max={max} value={text} aria-invalid={bad || undefined} onChange={(e) => {
        setText(e.target.value);
        const n = read(e.target.value);
        if (n !== undefined) put(n);
      }} />
      {bad ? <small className="err">{t("flaw.no_number")}</small> : <Flaws at={at} />}
      {hint ? <small>{hint}</small> : null}
    </label>
  );
}

function useBroken(at: string, is: boolean, broken: Form["broken"]) {
  useEffect(() => {
    broken(at, is);
    return () => broken(at, false);
  }, [at, is, broken]);
}

export function Choice({ at, label, hint, options, none }: Common & { options: readonly (readonly [string, string])[]; none?: string }) {
  const [value, put] = useField<string | null | undefined>(at);
  const known = !value || options.some(([v]) => v === value);
  return (
    <label className="f" data-field={at}>
      <span>{label}</span>
      <select name={at} value={value ?? ""} onChange={(e) => put(e.target.value || null)}>
        {none !== undefined ? <option value="">{none}</option> : null}
        {known ? null : <option value={value ?? ""}>{value}</option>}
        {options.map(([v, name]) => <option key={v} value={v}>{name}</option>)}
      </select>
      <Flaws at={at} />
      {hint ? <small>{hint}</small> : null}
    </label>
  );
}

export function Check({ at, label }: { at: string; label: string }) {
  const [value, put] = useField<boolean>(at);
  return (
    <div data-field={at}>
      <label className="chk"><input type="checkbox" name={at} checked={value ?? false} onChange={(e) => put(e.target.checked)} />{label}</label>
      <Flaws at={at} />
    </div>
  );
}

/** Comma separated list. */
export function Words({ at, label, hint, numbers, mono }: Common & { numbers?: boolean; mono?: boolean }) {
  const [value, put] = useField<(string | number)[]>(at);
  const split = (s: string) => [...new Set(s.split(",").map((w) => w.trim()).filter(Boolean))];
  const [text, setText] = useState(value.join(", "));
  const { broken } = useForm();
  const t = useT();
  const words = split(text);
  const bad = numbers === true && words.some((w) => !/^\d{1,5}$/.test(w));
  useBroken(at, bad, broken);
  useEffect(() => { if (!bad && words.join() !== value.join()) setText(value.join(", ")); }, [value]);
  return (
    <label className="f" data-field={at}>
      <span>{label}</span>
      <input type="text" name={at} autoComplete="off" spellCheck={false} className={mono ? "mono" : undefined} value={text} aria-invalid={bad || undefined} onChange={(e) => {
        setText(e.target.value);
        const next = split(e.target.value);
        if (!numbers) put(next);
        else if (next.every((w) => /^\d{1,5}$/.test(w))) put(next.map(Number));
      }} />
      {bad ? <small className="err">{t("flaw.no_number")}</small> : <Flaws at={at} />}
      {hint ? <small>{hint}</small> : null}
    </label>
  );
}

/** One item per line, for values that may contain commas. */
export function Lines({ at, label, hint, placeholder }: Common & { placeholder?: string }) {
  const [value, put] = useField<string[]>(at);
  const split = (s: string) => [...new Set(s.split(/\r?\n/).map((w) => w.trim()).filter(Boolean))];
  const [text, setText] = useState(value.join("\n"));
  const flawed = useFlawed(at);
  const id = useId();
  useEffect(() => { if (split(text).join("\n") !== value.join("\n")) setText(value.join("\n")); }, [value]);
  return (
    <label className="f" data-field={at}>
      <span>{label}</span>
      <textarea name={at} rows={2} className="mono" autoComplete="off" spellCheck={false} placeholder={placeholder} value={text} aria-invalid={flawed || undefined} aria-describedby={flawed ? id : undefined} onChange={(e) => {
        setText(e.target.value);
        put(split(e.target.value));
      }} />
      <Flaws at={at} id={id} />
      {hint ? <small>{hint}</small> : null}
    </label>
  );
}

/** Types or relations, including custom ones. */
export function Types({ at, label, hint, among, of = "type" }: Common & { among?: string[]; of?: "type" | "relation" }) {
  const t = useT();
  const [value, put] = useField<string[]>(at);
  const [own, setOwn] = useState("");
  const list = [...new Set([...(among ?? (of === "type" ? Object.keys(LOOKS) : known(of))), ...value])];
  const name = own.trim();
  const ok = /^[a-z][a-z0-9_]{0,39}$/.test(name);
  const add = () => {
    if (!ok) return;
    if (!value.includes(name)) put([...value, name]);
    setOwn("");
  };
  return (
    <fieldset data-field={at}>
      <legend>{label}</legend>
      {hint ? <small className="muted">{hint}</small> : null}
      <div className="chks">
        {list.map((x) => (
          <label className="chk" key={x}>
            <input type="checkbox" checked={value.includes(x)} onChange={(e) => put(e.target.checked ? [...value, x] : value.filter((v) => v !== x))} />{t.named(of, x)}
          </label>
        ))}
      </div>
      {among ? null : (
        <div className="row own">
          <input type="text" aria-label={t(of === "type" ? "add.type_name" : "rules.own_relation")} placeholder={t(of === "type" ? "edit.own_type" : "rules.own_relation")} autoComplete="off" spellCheck={false} value={own} onChange={(e) => setOwn(e.target.value)}
            onKeyDown={(e) => { if (e.key === "Enter") { e.preventDefault(); add(); } }} />
          <button type="button" className="btn" disabled={!ok} onClick={add}>{t("edit.add")}</button>
        </div>
      )}
      {name && !ok ? <small className="err">{t("add.type_bad")}</small> : null}
      <Flaws at={at} />
    </fieldset>
  );
}

/** Name and value pairs, e.g. headers. Incomplete rows stay in the form only. */
export function Pairs({ at, label, hint, add, name, value: valueName = "" }: Common & { add: string; name: string; value?: string }) {
  const t = useT();
  const [value, put] = useField<Record<string, string> | undefined>(at);
  const [rows, setRows] = useState<[string, string][]>(() => Object.entries(value ?? {}));
  const { broken } = useForm();
  const made = (r: [string, string][]) => Object.fromEntries(r.filter(([k]) => k.trim()).map(([k, v]) => [k.trim(), v]));
  const key = (o: Record<string, string>) => JSON.stringify(Object.entries(o).toSorted(([a], [b]) => (a < b ? -1 : 1)));
  useEffect(() => { if (key(made(rows)) !== key(value ?? {})) setRows(Object.entries(value ?? {})); }, [value]);
  const names = rows.map(([k]) => k.trim()).filter(Boolean);
  const twice = new Set(names).size !== names.length;
  const empty = rows.some(([k, v]) => !k.trim() && v);
  useBroken(at, twice || empty, broken);
  const set = (next: [string, string][]) => {
    setRows(next);
    put(made(next));
  };
  return (
    <fieldset className="rows" data-field={at}>
      <legend>{label}</legend>
      {hint ? <small className="muted">{hint}</small> : null}
      {rows.map(([k, v], i) => (
        // Rows are only appended at the end, so the index is a stable key.
        <div className="rw" key={i}>
          <input type="text" className="mono key" aria-label={`${label}: ${name}`} placeholder={name} autoComplete="off" spellCheck={false} value={k} onChange={(e) => set(rows.with(i, [e.target.value, v]))} />
          <input type="text" className="mono" aria-label={`${k || label}: ${valueName || t("edit.value")}`} placeholder={valueName || t("edit.value")} autoComplete="off" spellCheck={false} value={v} onChange={(e) => set(rows.with(i, [k, e.target.value]))} />
          <button type="button" className="quiet" aria-label={t("edit.remove", { name: k })} title={t("edit.remove", { name: k })} onClick={() => set(rows.toSpliced(i, 1))}><Icon name="close" /></button>
        </div>
      ))}
      {twice ? <small className="err">{t("flaw.duplicate")}</small> : empty ? <small className="err">{t("flaw.no_name")}</small> : <Flaws at={at} />}
      <button type="button" className="btn" onClick={() => setRows([...rows, ["", ""]])}>{add}</button>
    </fieldset>
  );
}

export function Changes({ at, label, hint }: Common) {
  const t = useT();
  const [value, put] = useField<Change[]>(at);
  const input = (i: number, text: string, name: string, got: (s: string) => Change) => (
    <input type="text" className="mono" aria-label={name} placeholder={name} autoComplete="off" spellCheck={false} value={text} onChange={(e) => put(value.with(i, got(e.target.value)))} />
  );
  return (
    <fieldset className="rows" data-field={at}>
      <legend>{label}</legend>
      {hint ? <small className="muted">{hint}</small> : null}
      {value.map((c, i) => (
        <div className="rw" key={i}>
          <select aria-label={t("change.label", { number: i + 1 })} value={stepOf(c)} onChange={(e) => put(value.with(i, newStep(e.target.value as Step)))}>
            {STEPS.map((s) => <option key={s} value={s}>{t(`change.${s}`)}</option>)}
          </select>
          {typeof c === "string" ? <span className="grow" />
            : "split" in c ? input(i, c.split, t("change.at"), (split) => ({ split }))
            : "extract" in c ? input(i, c.extract, t("change.pattern"), (extract) => ({ extract }))
            : "default" in c ? input(i, c.default, t("edit.value"), (d) => ({ default: d }))
            : <>{input(i, c.replace.find, t("change.pattern"), (find) => ({ replace: { ...c.replace, find } }))}{input(i, c.replace.with, t("change.with"), (w) => ({ replace: { ...c.replace, with: w } }))}</>}
          <button type="button" className="quiet" disabled={i === 0} aria-label={t("edit.earlier")} title={t("edit.earlier")} onClick={() => put(value.with(i, value[i - 1] as Change).with(i - 1, c))}><Icon name="up" /></button>
          <button type="button" className="quiet" aria-label={t("edit.remove", { name: t(`change.${stepOf(c)}`) })} title={t("edit.remove", { name: t(`change.${stepOf(c)}`) })} onClick={() => put(value.toSpliced(i, 1))}><Icon name="close" /></button>
        </div>
      ))}
      <Flaws at={at} />
      <button type="button" className="btn" onClick={() => put([...value, "trim"])}>{t("change.add")}</button>
    </fieldset>
  );
}

/** Localised text. `line`: single line input. */
export function Languages({ at, label, hint, line }: Common & { line?: boolean }) {
  const t = useT();
  const [value, put] = useField<LocalText>(at);
  if (typeof value === "string") {
    return (
      <div data-field={at}>
        <Text at={at} label={label} hint={hint} {...(line ? {} : { rows: 3 })} />
        <button type="button" className="quiet under" onClick={() => put({ [t.lang]: value })}>{t("edit.per_language")}</button>
      </div>
    );
  }
  const codes = [...new Set([...Object.keys(LANGUAGES), ...Object.keys(value)])];
  const set = (code: string, text: string) => {
    const { [code]: _, ...rest } = value;
    put(text ? { ...rest, [code]: text } : rest);
  };
  return (
    <fieldset data-field={at} className="langs">
      <legend>{label}</legend>
      {codes.map((c) => (
        <label className="f" key={c}>
          <span className="small">{LANGUAGES[c as Lang] ?? c}</span>
          {line ? <input type="text" autoComplete="off" lang={c} name={`${at}.${c}`} value={value[c] ?? ""} onChange={(e) => set(c, e.target.value)} />
            : <textarea rows={2} lang={c} name={`${at}.${c}`} value={value[c] ?? ""} onChange={(e) => set(c, e.target.value)} />}
        </label>
      ))}
      {hint ? <small className="muted">{hint}</small> : null}
      {Object.keys(value).length < 2 ? <button type="button" className="quiet under" onClick={() => put(Object.values(value)[0] ?? "")}>{t("edit.one_language")}</button> : null}
      <Flaws at={at} />
    </fieldset>
  );
}

/** JSON editor. Updates the record whenever the input is valid. */
export function JsonText({ at, label, hint }: Common) {
  const t = useT();
  const [value, put] = useField<Json>(at);
  const [text, setText] = useState(() => JSON.stringify(value, null, 2));
  const { broken } = useForm();
  const read = (s: string): { is: Json } | null => {
    try {
      return { is: JSON.parse(s) as Json };
    } catch {
      return null;
    }
  };
  const now = read(text);
  useBroken(at, !now, broken);
  useEffect(() => { if (now && JSON.stringify(now.is) !== JSON.stringify(value)) setText(JSON.stringify(value, null, 2)); }, [value]);
  return (
    <label className="f" data-field={at}>
      <span>{label}</span>
      <textarea className="mono" rows={7} name={at} spellCheck={false} value={text} aria-invalid={!now || undefined} onChange={(e) => {
        setText(e.target.value);
        const next = read(e.target.value);
        if (next) put(next.is);
      }} />
      {now ? <Flaws at={at} /> : <small className="err">{t("flaw.unreadable")}</small>}
      {hint ? <small>{hint}</small> : null}
    </label>
  );
}

export { Flaws };
