// Shared components.
import { type FormEvent, type ReactNode, useEffect, useRef } from "react";
import type { Confidence, Outcome } from "@osint/client";
import { travel } from "../app/actions";
import { useT } from "../app/text";
import { useApp } from "../app/state";
import { colourOf } from "../graph/icons";
import { look } from "../graph/types";

export function useDark(): boolean {
  const theme = useApp((s) => s.theme);
  return theme === "dark" || (theme === "system" && matchMedia("(prefers-color-scheme: dark)").matches);
}

export function TypeIcon({ type }: { type: string }) {
  const dark = useDark();
  return (
    <svg className="i" viewBox="0 0 24 24" aria-hidden="true" style={{ color: colourOf(type, dark) }}>
      <path d={look(type).path} />
    </svg>
  );
}

const DRAWN = {
  close: "M6 6l12 12M18 6L6 18",
  fold: "M9 6l6 6-6 6",
  plus: "M12 5v14M5 12h14",
  minus: "M5 12h14",
  search: "M11 4a7 7 0 1 0 0 14 7 7 0 0 0 0-14M16 16l5 5",
  more: "M5 12h.01M12 12h.01M19 12h.01",
  back: "M15 5l-7 7 7 7",
  star: "M12 3.8l2.5 5.2 5.7.8-4.1 4 1 5.7-5.1-2.7-5.1 2.7 1-5.7-4.1-4 5.7-.8z",
  bin: "M5 7h14M10 7V4h4v3M7 7l1 13h8l1-13M10.5 11v5M13.5 11v5",
  lock: "M6 11h12v9H6zM8.5 11V8a3.5 3.5 0 0 1 7 0v3",
  up: "M6 15l6-6 6 6",
  down: "M6 9l6 6 6-6",
  panel_left: "M4 5h16v14H4zM9 5v14M6 8.5h1M6 11.5h1",
  panel_right: "M4 5h16v14H4zM15 5v14M17 8.5h1M17 11.5h1"
};
export const Icon = ({ name }: { name: keyof typeof DRAWN }) => (
  <svg className="i" viewBox="0 0 24 24" aria-hidden="true">
    <path d={DRAWN[name]} />
  </svg>
);

export function Star({ name, on, change }: { name: string; on: boolean; change: (on: boolean) => unknown }) {
  const t = useT();
  const label = t("source.favourite", { name });
  return <button type="button" className="star" aria-pressed={on} aria-label={label} title={label} onClick={() => void change(!on)}><Icon name="star" /></button>;
}

/** Logo. */
export const Mark = () => (
  <svg className="i mark" viewBox="0 0 24 24" aria-hidden="true">
    <path d="M8 12l7-5M8 12l7 6M5 9.5a2.5 2.5 0 1 0 0 5 2.5 2.5 0 0 0 0-5M17.5 3.5a2 2 0 1 0 0 4 2 2 0 0 0 0-4M17.5 17a2 2 0 1 0 0 4 2 2 0 0 0 0-4" />
  </svg>
);

/** Line sample, same pattern as in the graph. */
export const LineSample = ({ of }: { of: Confidence }) => (
  <svg className="sample" viewBox="0 0 26 8" aria-hidden="true">
    <path d="M1 4h24" strokeDasharray={of === "confirmed" ? undefined : of === "likely" ? "6 4" : "2 4"} />
  </svg>
);

export function Sure({ of }: { of: Confidence }) {
  const t = useT();
  return (
    <span className={`tag ${of === "confirmed" ? "ok" : of === "possible" ? "warn" : ""}`}>
      <LineSample of={of} />
      {t(`confidence.${of}`)}
    </span>
  );
}

export function OutcomeTag({ of }: { of: Outcome | null }) {
  const t = useT();
  if (!of) return null;
  return <span className={`tag ${of === "found" ? "ok" : of === "nothing_found" ? "" : of === "partly_done" ? "warn" : "bad"}`}>{t(`outcome.${of}`)}</span>;
}

export const LEVELS: Confidence[] = ["confirmed", "likely", "possible"];
export function ConfidenceSelect({ value, onChange, id }: { value: Confidence; onChange: (c: Confidence) => void; id?: string }) {
  const t = useT();
  return (
    <select id={id} value={value} onChange={(e) => onChange(e.target.value as Confidence)}>
      {LEVELS.map((c) => <option key={c} value={c}>{t(`confidence.${c}`)}</option>)}
    </select>
  );
}

/** Modal dialog, based on `<dialog>`. */
export function Dialog({ title, onClose, onSubmit, wide, children, actions }: {
  title: string; onClose: () => void; onSubmit?: () => void; wide?: boolean; children: ReactNode; actions: ReactNode;
}) {
  const ref = useRef<HTMLDialogElement>(null);
  useEffect(() => {
    const d = ref.current;
    d?.showModal();
    return () => d?.close();
  }, []);
  const submit = (e: FormEvent) => {
    e.preventDefault();
    onSubmit?.();
  };
  return (
    <dialog ref={ref} className={wide ? "wide" : undefined} aria-labelledby="dialog-title" onCancel={(e) => { e.preventDefault(); onClose(); }}>
      <form className="in" onSubmit={submit}>
        <h2 id="dialog-title">{title}</h2>
        {children}
        <div className="end">{actions}</div>
      </form>
    </dialog>
  );
}

export function Field({ label, hint, error, children }: { label: string; hint?: ReactNode; error?: string | undefined; children: ReactNode }) {
  return (
    <label className="f">
      <span>{label}</span>
      {children}
      {error ? <small className="err">{error}</small> : null}
      {hint ? <small>{hint}</small> : null}
    </label>
  );
}

export function Toasts() {
  const t = useT();
  const toast = useApp((s) => s.toast);
  useEffect(() => {
    // Errors stay until they are closed.
    if (!toast || toast.bad) return;
    const timer = setTimeout(() => useApp.setState((s) => (s.toast?.id === toast.id ? { toast: null } : {})), toast.undo ? 9000 : 5000);
    return () => clearTimeout(timer);
  }, [toast]);
  return (
    <div id="toast" role="status" aria-live="polite" hidden={!toast} className={toast?.bad ? "bad" : undefined}>
      {toast ? (
        <>
          <span>{t(toast.key, toast.values)}</span>
          {toast.undo ? <button type="button" onClick={() => { const undo = toast.undo; useApp.setState({ toast: null }); void (typeof undo === "function" ? undo() : travel(true)); }}>{t("tool.undo")}</button> : null}
          <button type="button" aria-label={t("close")} onClick={() => useApp.setState({ toast: null })}><Icon name="close" /></button>
        </>
      ) : null}
    </div>
  );
}

