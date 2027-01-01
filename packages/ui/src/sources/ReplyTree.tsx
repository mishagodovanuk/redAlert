// Parsed reply as a tree. Clicking a value creates a mapping rule.
import { useEffect, useRef, useState } from "react";
import * as act from "../app/actions";
import { useT } from "../app/text";
import { LOOKS } from "../graph/types";
import { Field } from "../parts/parts";
import { factName, type Way } from "./pick";

export type Picked = { way: Way; makes: { type: string | null; property: string | null } };

export function ReplyTree({ data, onPick }: { data: unknown; onPick?: ((p: Picked) => void) | undefined }) {
  const t = useT();
  const [chosen, setChosen] = useState<{ way: Way; text: string } | null>(null);
  return (
    <>
      {onPick ? <p className="muted">{t("pick.hint")}</p> : null}
      <div className="tree"><Branch v={data} way={[]} name="" pick={onPick ? (way, text) => setChosen({ way, text }) : null} chosen={chosen?.way ?? null} /></div>
      {onPick && chosen ? <Use key={chosen.way.join("\n")} {...chosen} done={(makes) => { setChosen(null); if (makes) onPick({ way: chosen.way, makes }); }} /> : null}
    </>
  );
}

function Branch({ v, way, name, pick, chosen }: { v: unknown; way: Way; name: string; pick: ((way: Way, text: string) => void) | null; chosen: Way | null }) {
  const t = useT();
  const list = Array.isArray(v);
  const parts = typeof v === "object" && v !== null ? Object.entries(v) : null;
  // Expand the first item only.
  const [open, setOpen] = useState(way.length < 8 && (typeof way.at(-1) !== "number" || way.at(-1) === 0));
  if (!parts) {
    const text = String(v);
    const is = chosen === way;
    return (
      <div className="leaf">{name ? <span className="muted">{name}: </span> : null}
        {pick && v !== null ? <button type="button" aria-pressed={is} onClick={() => pick(way, text)}>{text || "…"}</button> : <span>{text}</span>}
      </div>
    );
  }
  return (
    <details open={open} onToggle={(e) => { if (e.target === e.currentTarget) setOpen(e.currentTarget.open); }}>
      <summary>{name || t("pick.reply")} <span className="muted">{list ? `[${t.number(parts.length)}]` : ""}</span></summary>
      {open ? parts.map(([k, x]) => <Kept key={k} v={x} step={list ? Number(k) : k} way={way} name={list ? `${Number(k) + 1}` : k} pick={pick} chosen={chosen} />) : null}
    </details>
  );
}

/** Stable path objects, compared by identity. */
function Kept({ step, way, ...rest }: { v: unknown; step: string | number; way: Way; name: string; pick: ((way: Way, text: string) => void) | null; chosen: Way | null }) {
  const [mine] = useState(() => [...way, step]);
  return <Branch {...rest} way={mine} />;
}

function Use({ way, text, done }: { way: Way; text: string; done: (makes: Picked["makes"] | null) => void }) {
  const t = useT();
  const [fact, setFact] = useState(false);
  const [type, setType] = useState<string | null>(null);
  const [property, setProperty] = useState(factName(way));
  // Scroll to the panel, the reply above can be long.
  const panel = useRef<HTMLFormElement>(null);
  useEffect(() => {
    panel.current?.querySelector("input")?.focus({ preventScroll: true });
    panel.current?.scrollIntoView({ block: "nearest" });
  }, []);
  // Suggested type.
  useEffect(() => {
    let here = true;
    act.call({ op: "text.detect", args: { text } }).then(([found]) => {
      if (!here) return;
      if (found) setType((was) => was ?? found);
      else setFact(true);
    }, () => {});
    return () => { here = false; };
  }, [text]);
  const kind = type ?? "domain";
  return (
    <form ref={panel} className="maprow use" onSubmit={(e) => { e.preventDefault(); done(fact ? { type: null, property: property.trim() } : { type: kind, property: null }); }}>
      <p className="mono wrap">{text}</p>
      <fieldset className="chks">
        <legend>{t("edit.becomes")}</legend>
        <label className="chk"><input type="radio" name="use" checked={!fact} onChange={() => setFact(false)} />{t("edit.an_entity")}</label>
        <label className="chk"><input type="radio" name="use" checked={fact} onChange={() => setFact(true)} />{t("edit.a_fact")}</label>
      </fieldset>
      {fact ? <Field label={t("edit.fact_name")}><input type="text" name="use-fact" className="mono" autoComplete="off" value={property} onChange={(e) => setProperty(e.target.value)} /></Field>
        : <Field label={t("table.type")}><select name="use-type" value={kind} onChange={(e) => setType(e.target.value)}>{[...new Set([...Object.keys(LOOKS), kind])].map((x) => <option key={x} value={x}>{t.named("type", x)}</option>)}</select></Field>}
      <div className="row">
        <button type="submit" className="btn main" disabled={fact && !property.trim()}>{t("pick.add")}</button>
        <button type="button" className="btn" onClick={() => done(null)}>{t("cancel")}</button>
      </div>
    </form>
  );
}
