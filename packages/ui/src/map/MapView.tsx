import type { EntityRow, OnlineMap } from "@osint/client";
import { addProtocol, type GeoJSONSource, LngLatBounds, Map as WorldMap, setWorkerUrl, type StyleSpecification } from "maplibre-gl";
import workerUrl from "maplibre-gl/dist/maplibre-gl-worker.mjs?url";
import "maplibre-gl/dist/maplibre-gl.css";
import type { FeatureCollection } from "geojson";
import { type PointerEvent, useCallback, useEffect, useMemo, useRef, useState } from "react";
import * as act from "../app/actions";
import { get, inSight, linksIn, set, sightOf, useApp } from "../app/state";
import { type T, useT } from "../app/text";
import { type Palette, readPalette } from "../graph/icons";
import type { Lang } from "../i18n";
import { Icon, TypeIcon, useDark } from "../parts/parts";
import { useAnswer } from "../work/answer";
import { type Area, areasOf, circle, isInside, type Pin, pinsOf, type Spot, spotsOf, type Thread, threadsOf } from "./spots";
import { middles, names, shaped, shapes } from "./world";

setWorkerUrl(workerUrl);

const NOTHING: FeatureCollection = { type: "FeatureCollection", features: [] };
const DEEPEST = 11;

let onAnswer: (ok: boolean) => void = () => {};
type At = { z: number; x: number; y: number };
let onNewer: (at: At) => void = () => {};
const renewing = new Set<string>();
/** Old tiles are shown at once and checked in the background. */
async function renew(at: At) {
  const id = `${at.z}/${at.x}/${at.y}`;
  if (renewing.has(id)) return;
  renewing.add(id);
  try {
    const newer = await act.call({ op: "map.renew", args: at });
    onAnswer(true);
    if (newer) onNewer(at);
  } catch {
    onAnswer(false);
  } finally {
    renewing.delete(id);
  }
}
// Tiles are loaded through the engine, since the webview has no network access.
addProtocol("picture", async ({ url }, { signal }) => {
  const [z = 0, x = 0, y = 0] = url.slice("picture://".length).split("/").map(Number);
  try {
    const { picture, old } = await act.call({ op: "map.tile", args: { z, x, y } });
    if (!old) onAnswer(true);
    else if (!signal.aborted) void renew({ z, x, y });
    return { data: Uint8Array.from(atob(picture), (c) => c.charCodeAt(0)).buffer };
  } catch (e) {
    if (!signal.aborted) onAnswer(false);
    throw e;
  }
});
/** Re-cluster at every half zoom level. */
const stepOf = (zoom: number) => Math.floor(zoom * 2) / 2;

/** Last camera, kept while another view is open. */
let last: { name: string | undefined; center: [number, number]; zoom: number } | null = null;

function style(p: Palette, lang: Lang, online: OnlineMap | null, dark: boolean): StyleSpecification {
  const source = (data: FeatureCollection) => ({ type: "geojson" as const, data });
  const name = (id: string, country: boolean, size: number, colour: string, font: string) => ({
    id, type: "symbol" as const, source: "names",
    filter: ["all", ["==", ["get", "country"], country], [">=", ["zoom"], ["get", "zoom"]]] as never,
    layout: { "text-field": ["get", "name"] as never, "text-font": [font], "text-size": size, "text-max-width": 8, "symbol-sort-key": ["get", "rank"] as never, "text-padding": 6 },
    paint: { "text-color": colour, "text-halo-color": p.panel, "text-halo-width": 1.4 }
  });
  const thread = (sure: string, dash?: number[]) => ({
    id: `threads-${sure}`, type: "line" as const, source: "threads", filter: ["==", ["get", "sure"], sure] as never,
    paint: { "line-color": p.muted, "line-width": 1.6, "line-opacity": 0.8, ...(dash && { "line-dasharray": dash }) }
  });
  const chosen = (yes: string, no: string) => ["case", ["get", "chosen"], yes, no] as never;
  return {
    version: 8,
    sources: { world: source(shapes), names: source(names(lang)), areas: source(NOTHING), threads: source(NOTHING), pins: source(NOTHING),
      ...(online && { pictures: { type: "raster" as const, tiles: ["picture://{z}/{x}/{y}"], tileSize: 256, maxzoom: online.deepest } }) },
    layers: [
      { id: "sea", type: "background", paint: { "background-color": p.sea } },
      { id: "land", type: "fill", source: "world", paint: { "fill-color": p.panel } },
      { id: "borders", type: "line", source: "world", paint: { "line-color": p.edge, "line-width": 0.7 } },
      name("cities", false, 11, p.muted, "Segoe UI"),
      name("countries", true, 12.5, p.ink, "Segoe UI Semibold"),
      // Above the built-in map, which stays visible where tiles are missing.
      ...(online ? [{ id: "pictures", type: "raster" as const, source: "pictures", paint: { "raster-fade-duration": 0, ...(dark && { "raster-brightness-min": 1, "raster-brightness-max": 0.08, "raster-hue-rotate": 180, "raster-saturation": -0.4 }) } }] : []),
      { id: "areas", type: "fill", source: "areas", paint: { "fill-color": chosen(p.thread, p.action), "fill-opacity": 0.16 } },
      { id: "edges", type: "line", source: "areas", paint: { "line-color": chosen(p.thread, p.action), "line-width": 1.4, "line-dasharray": [3, 2] } },
      thread("confirmed"), thread("likely", [5, 3]), thread("possible", [1, 3]),
      // Invisible, reserves space so that map labels don't cover the pins.
      { id: "room", type: "symbol", source: "pins", layout: { "icon-image": "room", "icon-offset": [0, 12], "icon-allow-overlap": true } }
    ]
  };
}

const areaShapes = (areas: readonly Area[]): FeatureCollection => {
  const countries = new Map(areas.flatMap((a) => (a.is === "country" ? [[a.code, a.chosen] as const] : [])));
  return {
    type: "FeatureCollection",
    features: [
      ...shapes.features.flatMap((f) => (countries.has(f.properties?.code) ? [{ ...f, properties: { chosen: countries.get(f.properties?.code) } }] : [])),
      ...areas.flatMap((a) => (a.is === "circle" ? [{ type: "Feature" as const, geometry: { type: "Polygon" as const, coordinates: [circle(a.at, a.km)] }, properties: { chosen: a.chosen } }] : []))
    ]
  };
};
const threadShapes = (threads: readonly Thread[]): FeatureCollection => ({
  type: "FeatureCollection",
  features: threads.map((l) => ({ type: "Feature", geometry: { type: "LineString", coordinates: [[...l.from.at], [...l.to.at]] }, properties: { sure: l.confidence } }))
});

/** World map, offline unless the user has enabled online tiles. */
export function MapView() {
  const t = useT();
  const dark = useDark();
  const entities = useApp(inSight);
  const links = useApp((s) => s.links);
  const confirmedOnly = useApp((s) => s.confirmedOnly);
  const gone = useApp((s) => sightOf(s)?.outLinks);
  const undated = useApp((s) => (s.range ? sightOf(s)?.undated : undefined));
  const selected = useApp((s) => s.selected);
  const name = useApp((s) => s.info?.name);
  const found = useAnswer(() => act.call({ op: "case.places" }), "places");
  const box = useRef<HTMLDivElement>(null);
  const [map, setMap] = useState<WorldMap | null>(null);
  const [broken, setBroken] = useState(false);
  const [step, setStep] = useState(1);
  const [bounds, setBounds] = useState<LngLatBounds | null>(null);
  const [showLinks, setShowLinks] = useState(true);
  const [lasso, setLasso] = useState(false);
  const saved = useApp((s) => s.onlineMap);
  const online = saved?.on ? saved : null;
  const [silent, setSilent] = useState(false);
  useEffect(() => {
    void act.readOnlineMap();
    onAnswer = (ok) => setSilent(!ok);
    return () => { onAnswer = () => {}; };
  }, []);

  const rows = useMemo(() => linksIn(entities, { links, confirmedOnly }).filter((l) => !gone?.has(l.id)), [entities, links, confirmedOnly, gone]);
  const spots = useMemo(() => (found && found !== "failed" ? spotsOf(found.items, middles, entities, new Set(rows.map((l) => l.id))) : null), [found, entities, rows]);
  const pins = useMemo(() => pinsOf(spots ?? [], step), [spots, step]);
  const near = useMemo(() => (bounds ? pins.filter((p) => bounds.contains([...p.at] as [number, number])) : []), [pins, bounds]);
  const nowhere = useMemo(() => {
    if (!spots) return [];
    const placed = new Set(spots.map((s) => s.entity));
    return [...entities.keys()].filter((id) => !placed.has(id));
  }, [spots, entities]);

  useEffect(() => {
    if (!box.current) return;
    let made: WorldMap;
    try {
      made = new WorldMap({
        container: box.current, style: style(readPalette(), t.lang, online, dark), attributionControl: false, renderWorldCopies: false,
        dragRotate: false, pitchWithRotate: false, touchPitch: false, maxPitch: 0, maxZoom: online ? Math.max(DEEPEST, online.deepest) : DEEPEST, locale: { "Map.Title": t("view.map") },
        center: [15, 30], zoom: 1, fadeDuration: 0, ...(last?.name === name && last)
      });
    } catch {
      setBroken(true);
      return;
    }
    setSilent(false);
    // Tile errors are shown below the map.
    made.on("error", (e) => { if ((e as { sourceId?: string }).sourceId !== "pictures") console.error(e.error); });
    made.touchZoomRotate.disableRotation();
    made.keyboard.disableRotation();
    const look = () => {
      const { lng, lat } = made.getCenter();
      last = { name, center: [lng, lat], zoom: made.getZoom() };
      setStep(stepOf(made.getZoom()));
      setBounds(padded(made));
    };
    made.on("zoom", () => setStep(stepOf(made.getZoom())));
    made.on("moveend", look);
    made.on("resize", look);
    made.on("load", () => { made.addImage("room", { width: 100, height: 54, data: new Uint8Array(100 * 54 * 4) }); look(); setMap(made); });
    made.on("click", () => act.selectNothing());
    onNewer = (at) => { if (made.getSource("pictures")) made.refreshTiles("pictures", [at]); };
    return () => { onNewer = () => {}; setMap(null); made.remove(); };
  }, [dark, t, name, online]);

  // Fit the whole case on first view.
  const has = Boolean(spots?.length);
  const fitted = useRef(last?.name === name ? name : null);
  useEffect(() => {
    if (!map || !spots || !has || fitted.current === name) return;
    fitted.current = name ?? null;
    fit(map, spots, false);
  }, [map, spots, has, name]);

  const areas = useMemo(() => areaShapes(areasOf(spots ?? [], shaped, selected)), [spots, selected]);
  const threads = useMemo(() => threadShapes(showLinks ? threadsOf(pins, rows) : []), [pins, rows, showLinks]);
  useEffect(() => { map?.getSource<GeoJSONSource>("areas")?.setData(areas); }, [map, areas]);
  useEffect(() => {
    map?.getSource<GeoJSONSource>("pins")?.setData({ type: "FeatureCollection", features: near.map((p) => ({ type: "Feature", geometry: { type: "Point", coordinates: [...p.at] }, properties: {} })) });
  }, [map, near]);
  useEffect(() => { map?.getSource<GeoJSONSource>("threads")?.setData(threads); }, [map, threads]);

  const choose = useCallback((inside: (pin: Pin) => boolean, add: boolean) => {
    act.select([...new Set(near.filter(inside).flatMap((p) => p.members))], add);
    setLasso(false);
  }, [near]);

  if (broken) return <div className="over v" role="status"><div><h2>{t("map.broken_title")}</h2><p>{t("map.broken")}</p></div></div>;
  return (
    <div className="v" id="map">
      <div className="mapbox" ref={box} />
      {map ? <Pins map={map} pins={near} entities={entities} selected={selected} undated={undated} /> : null}
      {map && lasso ? <Lasso map={map} onDone={choose} onCancel={() => setLasso(false)} /> : null}
      <div className="mapbar" role="toolbar" aria-label={t("map.label")}>
        <button type="button" className="quiet" aria-label={t("map.closer")} title={t("map.closer")} onClick={() => map?.zoomIn()}><Icon name="plus" /></button>
        <button type="button" className="quiet" aria-label={t("map.farther")} title={t("map.farther")} onClick={() => map?.zoomOut()}><Icon name="minus" /></button>
        <button type="button" className="quiet" id="map-fit" disabled={!has} onClick={() => map && spots && fit(map, spots, true)}>{t("map.fit")}</button>
        <button type="button" className="quiet" id="map-lasso" aria-pressed={lasso} title={t("map.lasso_hint")} disabled={!has} onClick={() => setLasso(!lasso)}>{t("map.lasso")}</button>
        <button type="button" className="quiet" id="map-links" aria-pressed={showLinks} onClick={() => setShowLinks(!showLinks)}>{t("map.links")}</button>
        <button type="button" className="quiet" id="map-online" aria-pressed={online !== null} title={t("map.online_hint")} disabled={!saved} onClick={act.toggleOnlineMap}>{t("map.online")}</button>
        {nowhere.length ? <button type="button" className="quiet" id="map-nowhere" title={t("map.nowhere_hint")} onClick={() => act.select(nowhere)}>{t("map.nowhere", { count: nowhere.length })}</button> : null}
        {found && found !== "failed" && found.more ? <span className="muted">{t("map.more", { count: found.more })}</span> : null}
      </div>
      {found === "failed" ? <p className="maphint" role="status">{t("map.failed")}</p> : spots && !has && entities.size ? <p className="maphint" role="status">{t("map.empty")}</p> : null}
      {online && silent ? <p className="mapsilent" role="status">{t("map.silent")} <button type="button" className="btn" onClick={() => { setSilent(false); map?.refreshTiles("pictures"); }}>{t("map.again")}</button></p> : null}
      <p className="mapfrom small muted">
        {!online ? <span title={t("map.from_hint")}>{t("map.from")}</span>
          : online.credit_page ? <button type="button" className="link" title={online.credit_page} onClick={() => act.openCredit(online.credit_page ?? "")}>{online.credit}</button> : online.credit}
      </p>
    </div>
  );
}

/** Viewport plus a margin, so pins don't pop in. */
function padded(map: WorldMap): LngLatBounds {
  const { clientWidth: w, clientHeight: h } = map.getContainer();
  return new LngLatBounds(map.unproject([-w / 4, h * 1.25]), map.unproject([w * 1.25, -h / 4]));
}

function fit(map: WorldMap, spots: readonly Spot[], moving: boolean) {
  const all = new LngLatBounds();
  for (const s of spots) all.extend([...s.at] as [number, number]);
  map.fitBounds(all, { padding: { top: 50, bottom: 90, left: 80, right: 80 }, maxZoom: 6, animate: moving });
}

function told(t: T, pin: Pin, entities: ReadonlyMap<number, EntityRow>): string {
  const shown = pin.members.slice(0, 5).map((id) => entities.get(id)?.display ?? "");
  const more = pin.members.length - shown.length;
  return `${shown.join(", ")}${more ? `, ${t("map.and_more", { count: more })}` : ""}. ${precisionOf(t, pin)}`;
}
function precisionOf(t: T, pin: Pin): string {
  const all = new Set(pin.spots.map((s) => s.precision));
  const [only] = all;
  return t(all.size > 1 ? "map.precision.mixed" : `map.precision.${only ?? "unknown"}`);
}

function nearWhat(t: T, pin: Pin): string {
  const [first] = pin.spots;
  if (first?.precision !== "country") return t(first?.precision === "region" ? "map.near.region" : "map.near.city");
  const countries = new Set(pin.spots.map((s) => s.country));
  const names = new Intl.DisplayNames(t.lang, { type: "region", fallback: "none", style: "short" });
  return countries.size === 1 && first.country ? t("map.near.country", { country: names.of(first.country) ?? first.country }) : t("map.precision.mixed");
}

/** Pins are HTML buttons, for keyboard and screen reader support. */
function Pins({ map, pins, entities, selected, undated }: { map: WorldMap; pins: readonly Pin[]; entities: ReadonlyMap<number, EntityRow>; selected: ReadonlySet<number>; undated: ReadonlySet<number> | undefined }) {
  const t = useT();
  const box = useRef<HTMLDivElement>(null);
  useEffect(() => {
    const place = () => {
      const all = box.current?.children ?? [];
      pins.forEach((pin, i) => {
        const { x, y } = map.project([...pin.at] as [number, number]);
        (all[i] as HTMLElement | undefined)?.style.setProperty("transform", `translate(${Math.round(x)}px, ${Math.round(y)}px)`);
      });
    };
    place();
    map.on("move", place);
    return () => { map.off("move", place); };
  }, [map, pins]);
  return (
    <div className="pins" ref={box}>
      {pins.map((pin) => {
        const types = new Set(pin.members.map((id) => entities.get(id)?.type ?? ""));
        const [type] = types;
        const [first] = pin.members;
        const chosen = pin.members.filter((id) => selected.has(id)).length;
        const exact = pin.spots.some((s) => s.precision === "exact");
        const vague = !exact && pin.spots.every((s) => s.precision !== null);
        const dim = undated && pin.members.every((id) => undated.has(id));
        return (
          <button type="button" key={pin.key} title={told(t, pin, entities)} aria-label={told(t, pin, entities)} aria-pressed={chosen === pin.members.length ? true : chosen ? "mixed" : false}
            className={`pin ${exact ? "exact" : vague ? "vague" : "unknown"}${dim ? " undated" : ""}`}
            onClick={(e) => act.select(pin.members, e.ctrlKey || e.metaKey || e.shiftKey)}
            onDoubleClick={() => map.easeTo({ center: [...pin.at] as [number, number], zoom: Math.min(DEEPEST, map.getZoom() + 2) })}
            onContextMenu={(e) => {
              e.preventDefault();
              if (!pin.members.every((id) => get().selected.has(id))) act.select(pin.members);
              set({ menu: { x: e.clientX, y: e.clientY, ids: [...get().selected] } });
            }}>
            <span className="mark"><TypeIcon type={types.size === 1 ? (type ?? "") : "location"} />{pin.members.length > 1 ? <b className="num">{t.number(pin.members.length)}</b> : null}</span>
            <span className="name">
              {pin.members.length === 1 && first !== undefined ? <span className="clip">{entities.get(first)?.display}</span> : null}
              {vague ? <span className="muted">{nearWhat(t, pin)}</span> : null}
            </span>
          </button>
        );
      })}
    </div>
  );
}

/** Lasso selection, based on the visible pins. */
function Lasso({ map, onDone, onCancel }: { map: WorldMap; onDone: (inside: (pin: Pin) => boolean, add: boolean) => void; onCancel: () => void }) {
  const t = useT();
  const [line, setLine] = useState<[number, number][]>([]);
  // The release can arrive before the last move is rendered.
  const drawn = useRef<[number, number][]>([]);
  const draw = (points: [number, number][]) => { drawn.current = points; setLine(points); };
  useEffect(() => {
    const stop = (e: KeyboardEvent) => { if (e.key === "Escape") { e.stopPropagation(); onCancel(); } };
    window.addEventListener("keydown", stop, true);
    return () => window.removeEventListener("keydown", stop, true);
  }, [onCancel]);
  const at = (e: PointerEvent<Element>): [number, number] => {
    const r = e.currentTarget.getBoundingClientRect();
    return [e.clientX - r.left, e.clientY - r.top];
  };
  return (
    <>
      <svg className="lasso" role="img" aria-label={t("map.lasso_hint")}
        onPointerDown={(e) => { e.currentTarget.setPointerCapture(e.pointerId); draw([at(e)]); }}
        onPointerMove={(e) => { if (drawn.current.length) draw([...drawn.current, at(e)]); }}
        onPointerUp={(e) => {
          const around = [...drawn.current, at(e)];
          // A click without dragging resets the lasso.
          if (around.length < 4) return draw([]);
          onDone((pin) => { const { x, y } = map.project([...pin.at] as [number, number]); return isInside(around, [x, y]); }, e.ctrlKey || e.metaKey || e.shiftKey);
        }}>
        <polygon points={line.map((p) => p.join()).join(" ")} />
      </svg>
      <p className="maphint" role="status">{t("map.lasso_hint")}</p>
    </>
  );
}
