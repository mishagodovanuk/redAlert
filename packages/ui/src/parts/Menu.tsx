import { type KeyboardEvent, useEffect, useLayoutEffect, useRef, useState } from "react";
import { Icon } from "./parts";

export type Item = { name: string; run: () => unknown; danger?: boolean };

export function MenuButton({ label, items }: { label: string; items: Item[] }) {
  const [open, setOpen] = useState(false);
  const button = useRef<HTMLButtonElement>(null);
  const close = () => {
    setOpen(false);
    button.current?.focus({ preventScroll: true });
  };
  return (
    <>
      <button type="button" className="quiet" ref={button} aria-label={label} title={label} aria-haspopup="menu" aria-expanded={open} onClick={() => setOpen(!open)}><Icon name="more" /></button>
      {open && button.current ? <List label={label} items={items} by={button.current} close={close} drop={() => setOpen(false)} /> : null}
    </>
  );
}

function List({ label, items, by, close, drop }: { label: string; items: Item[]; by: HTMLElement; close: () => void; drop: () => void }) {
  const ref = useRef<HTMLDivElement>(null);
  const [at, setAt] = useState({ left: 0, top: 0 });
  useLayoutEffect(() => {
    const b = by.getBoundingClientRect();
    const r = ref.current?.getBoundingClientRect();
    if (r) setAt({ left: Math.max(8, Math.min(b.right - r.width, innerWidth - r.width - 8)), top: b.bottom + r.height + 8 > innerHeight ? Math.max(8, b.top - r.height) : b.bottom });
    ref.current?.querySelector<HTMLElement>("button")?.focus({ preventScroll: true });
  }, [by]);
  useEffect(() => {
    const away = (e: Event) => { if (!ref.current?.contains(e.target as Node) && !by.contains(e.target as Node)) drop(); };
    addEventListener("pointerdown", away, true);
    addEventListener("scroll", away, true);
    return () => {
      removeEventListener("pointerdown", away, true);
      removeEventListener("scroll", away, true);
    };
  }, [by, drop]);
  const keys = (e: KeyboardEvent) => {
    if (e.key === "Escape" || e.key === "Tab") {
      e.preventDefault();
      e.stopPropagation();
      return close();
    }
    const all = [...(ref.current?.querySelectorAll<HTMLElement>("button") ?? [])];
    const now = all.indexOf(document.activeElement as HTMLElement);
    const next = e.key === "ArrowDown" ? now + 1 : e.key === "ArrowUp" ? now - 1 : e.key === "Home" ? 0 : e.key === "End" ? -1 : null;
    if (next === null) return;
    e.preventDefault();
    all.at(next % all.length)?.focus();
  };
  return (
    <div className="menu short" role="menu" aria-label={label} ref={ref} style={at} onKeyDown={keys}>
      {items.map((i) => <button type="button" role="menuitem" tabIndex={-1} className={i.danger ? "mi danger" : "mi"} key={i.name} onClick={() => { close(); void i.run(); }}>{i.name}</button>)}
    </div>
  );
}
