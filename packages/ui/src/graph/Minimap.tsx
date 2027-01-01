import { type PointerEvent, useEffect, useRef } from "react";
import type { Handle } from "./GraphView";
import { readPalette } from "./icons";

export function Minimap({ handle, look, label }: { handle: Handle; look: string; label: string }) {
  const ref = useRef<HTMLCanvasElement>(null);
  const map = useRef({ x: 0, y: 0, k: 1 });

  useEffect(() => {
    const c = ref.current;
    const g = c?.getContext("2d");
    if (!c || !g) return;
    const p = readPalette();
    let queued = 0;
    let drawn = 0;
    const draw = () => {
      queued = 0;
      drawn = performance.now();
      const scale = devicePixelRatio || 1;
      const [w, h] = [c.clientWidth, c.clientHeight];
      if (c.width !== w * scale || c.height !== h * scale) {
        c.width = w * scale;
        c.height = h * scale;
      }
      const dots = handle.dots();
      const v = handle.visible();
      let [x1, y1, x2, y2] = [Infinity, Infinity, -Infinity, -Infinity];
      for (const d of dots) {
        x1 = Math.min(x1, d.x); x2 = Math.max(x2, d.x);
        y1 = Math.min(y1, d.y); y2 = Math.max(y2, d.y);
      }
      g.setTransform(scale, 0, 0, scale, 0, 0);
      g.fillStyle = p.canvas;
      g.fillRect(0, 0, w, h);
      if (!dots.length) return;
      const k = Math.min(0.5, (w - 24) / Math.max(1, x2 - x1), (h - 24) / Math.max(1, y2 - y1));
      const m = { k, x: (x1 + x2) / 2 - w / 2 / k, y: (y1 + y2) / 2 - h / 2 / k };
      map.current = m;
      const r = dots.length > 2000 ? 1 : 2;
      for (const d of dots) {
        g.fillStyle = d.lit ? p.thread : d.colour;
        const s = d.lit ? r + 1.5 : r;
        g.fillRect((d.x - m.x) * k - s / 2, (d.y - m.y) * k - s / 2, s, s);
      }
      g.strokeStyle = p.ink;
      g.lineWidth = 1.5;
      // Clamp the frame when the view is larger than the map.
      const within = (n: number, most: number) => Math.min(most - 1, Math.max(1, n));
      const [left, top] = [within((v.x - m.x) * k, w), within((v.y - m.y) * k, h)];
      g.strokeRect(left, top, within((v.x + v.w - m.x) * k, w) - left, within((v.y + v.h - m.y) * k, h) - top);
    };
    // Redraw large graphs less often, to keep dragging smooth.
    const later = () => {
      if (queued) return;
      const wait = Math.max(0, 60 - (performance.now() - drawn));
      queued = window.setTimeout(() => requestAnimationFrame(draw), wait);
    };
    draw();
    const size = new ResizeObserver(later);
    size.observe(c);
    const stop = handle.watch(later);
    return () => {
      stop();
      size.disconnect();
      clearTimeout(queued);
    };
  }, [handle, look]);

  const go = (e: PointerEvent<HTMLCanvasElement>) => {
    if (e.buttons !== 1) return;
    const r = e.currentTarget.getBoundingClientRect();
    const m = map.current;
    handle.centre({ x: m.x + (e.clientX - r.left) / m.k, y: m.y + (e.clientY - r.top) / m.k });
  };
  return <canvas ref={ref} className="mini" role="img" aria-label={label} onPointerDown={go} onPointerMove={go} />;
}
