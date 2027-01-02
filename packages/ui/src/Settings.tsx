import { ApiFailure, type Browser, type BrowserState, type OnlineMap, type Route } from "@osint/client";
import { useEffect, useState } from "react";
import * as act from "./app/actions";
import { type Theme, useApp } from "./app/state";
import { useT } from "./app/text";
import { LANGUAGES, type Lang } from "./i18n";
import { Field } from "./parts/parts";

export function Settings() {
  const t = useT();
  const { lang, theme, groupAt, version } = useApp();
  return (
    <div className="pg">
      <main>
        <div className="head"><h1>{t("nav.settings")}</h1></div>
        <h2>{t("settings.look")}</h2>
        <Field label={t("settings.language")} hint={t("settings.language_hint")}>
          <select id="language" value={lang} onChange={(e) => act.setLanguage(e.target.value as Lang)}>
            {Object.entries(LANGUAGES).map(([code, name]) => <option key={code} value={code} lang={code}>{name}</option>)}
          </select>
        </Field>
        <Field label={t("settings.theme")}>
          <select value={theme} onChange={(e) => act.setTheme(e.target.value as Theme)}>
            {(["system", "light", "dark"] as const).map((x) => <option key={x} value={x}>{t(`theme.${x}`)}</option>)}
          </select>
        </Field>
        <h2>{t("view.graph")}</h2>
        <Field label={t("settings.group_at")} hint={t("settings.group_hint")}>
          <input type="number" name="group-at" min={0} max={1000} value={groupAt} onChange={(e) => { const n = e.target.valueAsNumber; if (Number.isInteger(n) && n >= 0 && n <= 1000) act.setNumber("groupAt", n); }} />
        </Field>
        <h2>{t("view.map")}</h2>
        <Maps />
        <h2>{t("browser.title")}</h2>
        <Browsers />
        <h2>{t("settings.privacy")}</h2>
        <Network />
        <p>{t("settings.no_data")}</p>
        <p className="muted">{t("settings.version", { version })}</p>
      </main>
    </div>
  );
}

/** Tile provider settings. */
function Maps() {
  const t = useT();
  const saved = useApp((s) => s.onlineMap);
  useEffect(() => { void act.readOnlineMap(); }, []);
  return saved ? <MapForm key={JSON.stringify(saved)} saved={saved} t={t} /> : null;
}
function MapForm({ saved, t }: { saved: OnlineMap; t: ReturnType<typeof useT> }) {
  const [map, setMap] = useState(act.chosenMap(saved));
  const [bad, setBad] = useState<"map.bad" | "map.bad_key" | null>(null);
  const change = (part: Partial<OnlineMap>) => setMap({ ...map, ...part });
  const save = async (next: OnlineMap) => {
    try {
      await act.setOnlineMap(next);
    } catch (e) {
      setBad(e instanceof ApiFailure && e.code === "not_allowed" ? "map.bad_key" : "map.bad");
    }
  };
  const same = (a: OnlineMap, b: OnlineMap) => a.address === b.address && a.credit === b.credit && a.credit_page === b.credit_page && a.deepest === b.deepest;
  return (
    <form id="online-map" onSubmit={(e) => { e.preventDefault(); void save({ ...map, credit_page: map.credit_page?.trim() || null }); }}>
      <label className="chk"><input type="checkbox" name="map-on" checked={map.on} onChange={(e) => change({ on: e.target.checked })} />{t("map.on")}</label>
      <p className={map.on ? "note warn" : "note"}>{t("map.on_hint")}</p>
      <Field label={t("map.address")} hint={t("map.address_hint")} error={bad ? t(bad) : undefined}>
        <input type="text" className="mono" name="map-address" autoComplete="off" spellCheck={false} value={map.address} onChange={(e) => change({ address: e.target.value })} />
      </Field>
      <Field label={t("map.credit")} hint={t("map.credit_hint")}>
        <input type="text" name="map-credit" maxLength={200} value={map.credit} onChange={(e) => change({ credit: e.target.value })} />
      </Field>
      <Field label={t("map.credit_page")}>
        <input type="text" className="mono" name="map-credit-page" autoComplete="off" spellCheck={false} value={map.credit_page ?? ""} onChange={(e) => change({ credit_page: e.target.value })} />
      </Field>
      <Field label={t("map.deepest")} hint={t("map.deepest_hint")}>
        <input type="number" name="map-deepest" min={1} max={22} required value={map.deepest || ""} onChange={(e) => change({ deepest: Math.trunc(e.target.valueAsNumber) || 0 })} />
      </Field>
      <div className="row">
        <button type="submit" className="btn main" id="save-map" disabled={map.on === saved.on && same(map, act.chosenMap(saved))}>{t("map.save")}</button>
        {same(map, act.suggested) ? null : <button type="button" className="btn" onClick={() => setMap({ ...act.suggested, on: map.on })}>{t("map.suggested")}</button>}
      </div>
      <div className="gap" />
    </form>
  );
}

/** Saved as a whole. A half-applied proxy could leak the user's address. */
function Network() {
  const t = useT();
  const [saved, setSaved] = useState<Route | null>(null);
  const [proxy, setProxy] = useState("");
  const [names, setNames] = useState("");
  const [bad, setBad] = useState(false);
  const show = (r: Route) => {
    setSaved(r);
    setProxy(r.proxy ?? "");
    setNames(r.dns_over_https ?? "");
  };
  useEffect(() => { void act.attempt(async () => show(await act.call({ op: "network.get" }))); }, []);
  const changed = (saved?.proxy ?? "") !== proxy.trim() || (saved?.dns_over_https ?? "") !== names.trim();
  const save = async () => {
    try {
      show(await act.call({ op: "network.set", args: { route: { proxy: proxy.trim() || null, dns_over_https: names.trim() || null } } }));
      setBad(false);
      act.say(proxy.trim() ? "say.proxy_on" : "say.proxy_off");
    } catch (e) {
      setBad(true);
      act.failed(e);
    }
  };
  // Loading would overwrite what was typed before it.
  if (!saved) return null;
  return (
    <form onSubmit={(e) => { e.preventDefault(); void save(); }}>
      <Field label={t("proxy.address")} hint={t("proxy.hint")} error={bad ? t("proxy.bad") : undefined}>
        <input type="text" className="mono" name="proxy" autoComplete="off" spellCheck={false} placeholder="socks5://127.0.0.1:9050" value={proxy} onChange={(e) => setProxy(e.target.value)} />
      </Field>
      <Field label={t("proxy.names")} hint={t("proxy.names_hint")}>
        <input type="text" className="mono" name="dns-over-https" autoComplete="off" spellCheck={false} placeholder="https://dns.example/dns-query" value={names} onChange={(e) => setNames(e.target.value)} />
      </Field>
      {proxy.trim() && !names.trim() ? <p className="note warn">{t("proxy.no_names")}</p> : null}
      <p className="note">{t("proxy.limits")}</p>
      <button type="submit" className="btn main" id="save-proxy" disabled={!changed}>{t("proxy.save")}</button>
      <div className="gap" />
    </form>
  );
}

/** Product names and addresses are not translated. */
const BROWSERS: Record<Browser, { name: string; page: string }> = {
  chrome: { name: "Google Chrome", page: "chrome://extensions" },
  edge: { name: "Microsoft Edge", page: "edge://extensions" }
};

/** Registers the native messaging host, only on request. */
function Browsers() {
  const t = useT();
  const [state, setState] = useState<BrowserState | null>(null);
  useEffect(() => { void act.attempt(async () => setState(await act.call({ op: "browser.get" })), (code) => code === "not_allowed"); }, []);
  if (!state) return <p>{t("browser.none")}</p>;
  const connect = (browser: Browser, on: boolean) => act.attempt(async () => setState(await act.call({ op: "browser.connect", args: { browser, on } })));
  const copy = (text: string) => act.attempt(async () => { await navigator.clipboard.writeText(text); act.say("say.copied"); });
  const on = state.browsers.filter((b) => b.connected);
  return (
    <div id="browsers">
      <p>{t("browser.about")}</p>
      {state.browsers.map(({ browser, connected }) => (
        <label className="chk" key={browser}><input type="checkbox" name={browser} checked={connected} onChange={(e) => void connect(browser, e.target.checked)} />{t("browser.connect", { name: BROWSERS[browser].name })}</label>
      ))}
      <p className="note">{t("browser.privacy")}</p>
      {on.length && !state.addon ? <p className="note warn">{t("browser.no_addon")}</p> : null}
      {on.length && state.addon ? (
        <>
          <h3>{t("browser.steps")}</h3>
          <ol>
            <li>{t("browser.step_page")} {on.map(({ browser }) => <button type="button" className="btn mono" key={browser} onClick={() => void copy(BROWSERS[browser].page)}>{BROWSERS[browser].page}</button>)}</li>
            <li>{t("browser.step_mode")}</li>
            <li>{t("browser.step_load")} <button type="button" className="btn" id="copy-addon" onClick={() => void copy(state.addon ?? "")}>{t("browser.copy_folder")}</button><br /><span className="mono wrap small">{state.addon}</span></li>
            <li>{t("browser.step_use")}</li>
          </ol>
        </>
      ) : null}
      <div className="gap" />
    </div>
  );
}
