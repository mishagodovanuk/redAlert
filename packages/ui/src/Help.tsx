import { useState } from "react";
import type { Release } from "@osint/client";
import * as act from "./app/actions";
import { useApp } from "./app/state";
import { useT } from "./app/text";
import en from "./i18n/guide.en.md?raw";
import uk from "./i18n/guide.uk.md?raw";
import { Guide } from "./parts/guide";

export function Help() {
  const t = useT();
  const version = useApp((s) => s.version);
  const [notices, setNotices] = useState<string | null>(null);
  const toggle = async () => setNotices(notices === null ? (await import("./notices.txt?raw")).default : null);
  return (
    <div className="pg">
      <main id="help">
        <div className="head"><h1>{t("nav.help")}</h1></div>
        <Guide text={t.lang === "uk" ? uk : en} />
        <h2>{t("help.about")}</h2>
        <p>{t("help.free", { version })}</p>
        <Newer />
        <p>{t("help.data")}</p>
        <button type="button" className="btn" id="show-notices" aria-expanded={notices !== null} onClick={() => void act.attempt(toggle)}>{t(notices === null ? "help.show" : "help.hide")}</button>
        {notices === null ? null : <pre id="notices" tabIndex={0} lang="en">{notices}</pre>}
        <div className="gap" />
      </main>
    </div>
  );
}

/** Looks for a newer version of the app, only on request. */
function Newer() {
  const t = useT();
  // `null` if this is the newest one.
  const [found, setFound] = useState<Release | null>();
  const [busy, setBusy] = useState(false);
  const look = async () => {
    setBusy(true);
    await act.attempt(async () => setFound(await act.call({ op: "app.newer" })));
    setBusy(false);
  };
  return (
    <>
      <p>
        <button type="button" className="btn" id="check-newer" disabled={busy} onClick={() => void look()}>{t("newer.check")}</button>{" "}
        <button type="button" className="btn" id="open-releases" onClick={() => void act.openReleases()}>{t("newer.open")}</button>
      </p>
      <p className="note">{t("newer.hint")}</p>
      <p role="status" id="newer">
        {found === undefined ? null : found ? t(found.day ? "newer.found_day" : "newer.found", { version: found.version, day: found.day ? t.day(Date.parse(`${found.day}T12:00`)) : "" }) : t("newer.none")}
      </p>
    </>
  );
}
