// Shared parts of the result panels.
import type { EntityRow } from "@osint/client";
import { type FormEvent, useEffect, useState } from "react";
import * as act from "../app/actions";
import { useApp } from "../app/state";
import { TypeIcon } from "../parts/parts";

/** Refetches when the case or the query changes, keeping the old data meanwhile. */
export function useAnswer<A>(ask: () => Promise<A>, question: string): A | "failed" | null {
  const edition = useApp((s) => s.edition);
  const [answer, setAnswer] = useState<A | "failed" | null>(null);
  useEffect(() => {
    let current = true;
    ask().then((a) => current && setAnswer(a), () => current && setAnswer("failed"));
    return () => { current = false; };
  // oxlint-disable-next-line react-hooks/exhaustive-deps -- the question says all that `ask` depends on
  }, [question, edition]);
  return answer;
}

export function Entity({ of: e, label }: { of: EntityRow; label?: string }) {
  return (
    <button type="button" className="lrow" onClick={() => void act.visit(e.id)}>
      {label ? <span className="muted end-of">{label}</span> : null}<TypeIcon type={e.type} /><span className="clip">{e.display}</span>
    </button>
  );
}

export function Line({ label, yes, hints, optional, onDone }: { label: string; yes: string; hints?: string[]; optional?: boolean; onDone: (text: string) => unknown }) {
  const [text, setText] = useState("");
  const ready = optional || text.trim() !== "";
  const send = (e: FormEvent) => {
    e.preventDefault();
    if (ready) void onDone(text.trim());
  };
  return (
    <form className="line" onSubmit={send}>
      <label className="f"><span>{label}</span>
        <input type="text" name="line" autoFocus autoComplete="off" list={hints ? "line-hints" : undefined} value={text} onChange={(e) => setText(e.target.value)} />
      </label>
      {hints ? <datalist id="line-hints">{hints.map((h) => <option key={h} value={h} />)}</datalist> : null}
      <button type="submit" className="btn main" disabled={!ready}>{yes}</button>
    </form>
  );
}
