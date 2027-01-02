import type { LinkRow, Period } from "@osint/client";
import { type PointerEvent, useEffect, useMemo, useRef, useState } from "react";
import * as act from "../app/actions";
import { inGraph, linksIn, sightOf, useApp } from "../app/state";
import { type T, useT } from "../app/text";
import { Icon } from "../parts/parts";
import { fromField, toField } from "./CaseAsks";
import { certain, counts, dayOf, EARLIEST, endOfDay, LATEST, moments, type Range, span, steps } from "./time";

const HEIGHT = 46;
/** Minimum bar width including the gap, as a click target. */
const STEP = 9;
/** Space per date label. */
const LABEL = 84;
/** Height and number of the bars for what is selected. */
const LANE = 7;
const LANES = 6;

/** Timeline with a range filter for all views. */
export function Timeline() {
  const t = useT();
  const inside = useApp(inGraph);
  const { links, dates, range, began, confirmedOnly } = useApp();
  const sight = useApp(sightOf);
  const [zoom, setZoom] = useState<{ from: number; to: number } | null>(null);
  const reading = useApp((s) => s.finding?.is === "events" && s.findingOpen && s.panels.right);
  const list = useMemo(() => moments(inside, new Set(linksIn(inside, { links, confirmedOnly }).map((l) => l.id)), dates ?? []), [inside, links, confirmedOnly, dates]);
  const whole = useMemo(() => span(list), [list]);
  const view = zoom ?? whole;
  const near = (r: Range | null) => (r && whole ? { from: Math.max(EARLIEST, r.from ?? whole.from), to: Math.min(LATEST, r.to ?? whole.to) } : null);
  const closer = near(range);
  const selected = useApp((s) => s.selected);
  const line = useApp((s) => s.line);
  const periods = useMemo(() => {
    const [one] = !line && selected.size === 1 ? selected : [];
    const touches = (l: LinkRow | undefined) => l !== undefined && (l.from === one || l.to === one);
    const of = (dates ?? []).filter((d) => (d.link === null ? one !== undefined && d.entity === one : line ? line.includes(d.link) : touches(links.get(d.link))));
    return [...new Map(of.map((d) => [JSON.stringify(d.period), d.period])).values()].slice(0, LANES);
  }, [dates, line, links, selected]);
  const canZoom = closer !== null && closer.to > closer.from && (closer.from !== view?.from || closer.to !== view?.to);
  const missing = sight && (sight.undated.size || sight.undatedLinks.size)
    ? t(range ? "time.undated_faded" : "time.undated", { entities: t("many.entities", { count: sight.undated.size }), links: t("many.links", { count: sight.undatedLinks.size }) })
    : null;
  return (
    <section id="time" aria-label={t("time.title")} aria-busy={!dates}>
      <div className="row">
        <h2>{t("time.title")}</h2>
        <DayField name="time-from" label={t("time.from")} value={range?.from ?? null} set={(from) => act.setRange({ from, to: from !== null && range?.to != null && range.to < from ? endOfDay(from) : range?.to ?? null })} />
        <DayField name="time-to" label={t("time.to")} value={range?.to ?? null} set={(day) => {
          const to = day === null ? null : endOfDay(day);
          act.setRange({ from: to !== null && range?.from != null && range.from > to ? dayOf(to) : range?.from ?? null, to });
        }} />
        <select name="time-mode" aria-label={t("time.mode")} value={began ? "began" : "true"} onChange={(e) => act.setRange(range, e.target.value === "began")}>
          <option value="true">{t("time.mode_true")}</option>
          <option value="began">{t("time.mode_began")}</option>
        </select>
        {range ? <button type="button" className="quiet" onClick={() => act.setRange(null)}>{t("time.all")}</button> : null}
        {canZoom ? <button type="button" className="quiet" onClick={() => setZoom(closer)}>{t("time.zoom")}</button> : null}
        {zoom ? <button type="button" className="quiet" onClick={() => setZoom(null)}>{t("time.zoom_out")}</button> : null}
        <span className="ends">
          <button type="button" className="quiet" aria-pressed={reading} onClick={() => (reading ? act.selectNothing() : act.work({ is: "events" }))}>{t("time.list")}</button>
          <button type="button" className="quiet" aria-label={t("time.close")} title={t("time.close")} onClick={() => void act.showTimeline(false)}><Icon name="close" /></button>
        </span>
      </div>
      {!dates ? <p className="muted">{t("time.reading")}</p> : view ? <Chart t={t} list={list} view={view} range={range} periods={periods} /> : <p className="muted">{t("time.nothing")}</p>}
      {missing ? <p className="small muted" id="undated">{missing}</p> : null}
    </section>
  );
}

/** Date input. Ignores incomplete years while typing. */
function DayField({ name, label, value, set }: { name: string; label: string; value: number | null; set: (day: number | null) => void }) {
  const text = toField(value);
  const [draft, setDraft] = useState(text);
  useEffect(() => setDraft(text), [text]);
  return (
    <label>{label}{" "}
      <input type="date" name={name} value={draft} min={toField(EARLIEST)} max={toField(LATEST)}
        onChange={(e) => {
          setDraft(e.target.value);
          const day = fromField(e.target.value);
          if (day !== null && day >= EARLIEST && day <= LATEST) set(day);
        }}
        onBlur={(e) => {
          if (!e.target.value && !e.target.validity.badInput) { if (value !== null) set(null); }
          else setDraft(text);
        }} />
    </label>
  );
}

const told = (t: T, of: { sure: number; perhaps: number } | undefined) =>
  [of?.sure || !of?.perhaps ? t("time.things", { count: of?.sure ?? 0 }) : null, of?.perhaps ? t("time.perhaps", { count: of.perhaps }) : null].filter(Boolean).join(", ");

const between = (t: T, from: number, to: number) => act.periodText(t, { from, to: dayOf(to) }) ?? "";

/** One period. Ends known only to the month or year fade out. */
function Lane({ of, y, x, width }: { of: Period; y: number; x: (ms: number) => number; width: number }) {
  const inner = certain(of);
  const at = (ms: number | null | undefined, open: number) => (ms == null ? open : Math.max(0, Math.min(width, x(ms))));
  const [first, last] = [at(of.from, 0), at(of.to, width)];
  const [from, to] = [at(inner.from, 0), at(inner.to, width)];
  const bar = (left: number, right: number, name: string, least = 0) => (right - left + least > 0 ? <rect className={name} x={left} width={Math.max(least, right - left)} y={y} height={LANE - 3} /> : null);
  // Start and end in the same month or year: nothing is certain in between.
  if (from > to) return <g className="lane">{bar(first, last, "soft", 3)}</g>;
  return <g className="lane">{bar(first, from, "starts")}{bar(from, to, "firm", 3)}{bar(to, last, "stops")}</g>;
}

function Chart({ t, list, view, range, periods }: { periods: readonly Period[]; t: T; list: ReturnType<typeof moments>; view: { from: number; to: number }; range: Range | null }) {
  const box = useRef<HTMLDivElement>(null);
  const [width, setWidth] = useState(0);
  const [over, setOver] = useState<number | null>(null);
  const [drag, setDrawn] = useState<[number, number] | null>(null);
  // The release can arrive before the last move is rendered.
  const dragged = useRef<[number, number] | null>(null);
  const setDrag = (to: [number, number] | null) => { dragged.current = to; setDrawn(to); };
  useEffect(() => {
    const el = box.current;
    if (!el) return;
    const size = new ResizeObserver(() => setWidth(el.clientWidth));
    size.observe(el);
    return () => size.disconnect();
  }, []);

  const { edges } = useMemo(() => steps(view.from, view.to, Math.max(2, Math.min(120, width / STEP))), [view.from, view.to, width]);
  const bins = useMemo(() => counts(list, edges), [list, edges]);
  const start = edges[0] as number;
  const end = edges.at(-1) as number;
  const x = (ms: number) => ((ms - start) / (end - start)) * width;
  const at = (i: number) => edges[i] as number;
  const highest = Math.max(1, ...bins.map((b) => b.sure + b.perhaps));

  const binAt = (e: PointerEvent) => {
    const r = e.currentTarget.getBoundingClientRect();
    const ms = start + ((e.clientX - r.left) / r.width) * (end - start);
    let i = 0;
    while (i < bins.length - 1 && ms >= at(i + 1)) i++;
    return i;
  };
  const chosen = (a: number, b: number): Range => ({ from: at(Math.min(a, b)), to: at(Math.max(a, b) + 1) - 1 });
  const shown = drag ? chosen(...drag) : range;
  const lit = (i: number) => !shown || ((shown.from === null || at(i + 1) > shown.from) && (shown.to === null || at(i) <= shown.to));
  const release = (e: PointerEvent) => {
    if (!dragged.current) return;
    const r = chosen(dragged.current[0], binAt(e));
    setDrag(null);
    // Clicking the selected bar clears the range.
    act.setRange(range?.from === r.from && range.to === r.to ? null : r);
  };

  const ticks = useMemo(() => steps(view.from, view.to, Math.max(1, width / LABEL)), [view.from, view.to, width]);
  const marks = ticks.edges.filter((ms) => ms >= start && x(ms) <= width - 30);
  const name = (ms: number, i: number) => {
    const year = (v: number | undefined) => (v === undefined ? null : new Date(v).getUTCFullYear());
    const how: Intl.DateTimeFormatOptions = ticks.unit === "year" ? { year: "numeric" } : ticks.unit === "month" ? { month: "short", year: "numeric" } : { day: "numeric", month: "short", ...(year(ms) !== year(marks[i - 1]) && { year: "numeric" }) };
    return new Intl.DateTimeFormat(t.lang, { ...how, timeZone: "UTC" }).format(ms);
  };
  const point = drag ? null : over;
  return (
    <div className="chart" ref={box}>
      <svg width={width} height={HEIGHT + 18} role="img" aria-label={t("time.chart", { when: between(t, view.from, view.to), count: list.length })}
        onPointerDown={(e) => { if (e.button === 0) { e.currentTarget.setPointerCapture(e.pointerId); const i = binAt(e); setDrag([i, i]); } }}
        onPointerMove={(e) => { const i = binAt(e); setOver(i); const from = dragged.current; if (from && from[1] !== i) setDrag([from[0], i]); }}
        onPointerUp={release} onPointerCancel={() => setDrag(null)} onPointerLeave={() => setOver(null)}>
        {shown ? <rect className="chosen" x={Math.max(0, x(shown.from ?? start))} width={Math.max(0, Math.min(width, x((shown.to ?? end) + 1)) - Math.max(0, x(shown.from ?? start)))} y={0} height={HEIGHT} /> : null}
        {over !== null ? <rect className="over-bin" x={x(at(over))} width={Math.max(1, x(at(over + 1)) - x(at(over)))} y={0} height={HEIGHT} /> : null}
        {bins.map(({ sure, perhaps }, i) => {
          if (!sure && !perhaps) return null;
          const tall = (n: number) => (n ? Math.max(4, (n / highest) * (HEIGHT - 4)) : 0);
          const [h, soft] = [tall(sure), perhaps ? Math.max(tall(sure) + 4, tall(sure + perhaps)) : 0];
          const room = x(at(i + 1)) - x(at(i));
          const w = Math.max(2, Math.min(24, room - 2));
          const place = { x: x(at(i)) + (room - w) / 2, width: w, rx: 1.5 };
          const off = lit(i) ? "" : " off";
          return <g key={at(i)}>{soft ? <rect className={`bar perhaps${off}`} {...place} y={HEIGHT - soft} height={soft} /> : null}{h ? <rect className={`bar${off}`} {...place} y={HEIGHT - h} height={h} /> : null}</g>;
        })}
        {periods.length ? <defs>{["in", "out"].map((way) => <linearGradient key={way} id={`fade-${way}`} x1={way === "in" ? 0 : 1} x2={way === "in" ? 1 : 0}><stop offset="0" stopOpacity={0.1} /><stop offset="1" /></linearGradient>)}</defs> : null}
        {periods.map((p, i) => <Lane key={JSON.stringify(p)} of={p} y={2 + i * LANE} x={x} width={width} />)}
        <line x1={0} x2={width} y1={HEIGHT + 0.5} y2={HEIGHT + 0.5} />
        {marks.map((ms, i) => <g key={ms}><line x1={x(ms)} x2={x(ms)} y1={HEIGHT} y2={HEIGHT + 4} /><text x={x(ms) + 3} y={HEIGHT + 15}>{name(ms, i)}</text></g>)}
      </svg>
      {point !== null && bins[point] !== undefined || drag ? (
        <p className="tip" style={x(at(drag ? drag[1] : point ?? 0)) > width / 2 ? { right: width - x(at(drag ? drag[1] : point ?? 0)) + 6 } : { left: x(at((drag ? drag[1] : point ?? 0) + 1)) + 6 }}>
          {drag ? between(t, chosen(...drag).from as number, chosen(...drag).to as number) : `${between(t, at(point as number), at((point as number) + 1) - 1)}: ${told(t, bins[point as number])}`}
        </p>
      ) : null}
    </div>
  );
}
