import { type RefObject, useEffect, useState } from "react";

/** List virtualisation. */
export function useWindowed(box: RefObject<HTMLElement | null>, count: number, height: number): { from: number; to: number } {
  const [view, setView] = useState({ top: 0, tall: 600 });
  useEffect(() => {
    const el = box.current;
    if (!el) return;
    const see = () => setView((v) => {
      const top = Math.floor(el.scrollTop / height) * height;
      return v.top === top && v.tall === el.clientHeight ? v : { top, tall: el.clientHeight };
    });
    see();
    el.addEventListener("scroll", see, { passive: true });
    const size = new ResizeObserver(see);
    size.observe(el);
    return () => {
      el.removeEventListener("scroll", see);
      size.disconnect();
    };
  }, [box, height]);
  const from = Math.max(0, Math.floor(view.top / height) - 8);
  return { from: Math.min(from, count), to: Math.min(count, from + Math.ceil(view.tall / height) + 16) };
}
