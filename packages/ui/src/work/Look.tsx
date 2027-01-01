import type { Confidence } from "@osint/client";
import { useState } from "react";
import * as act from "../app/actions";
import { set, useApp } from "../app/state";
import { type T, useT } from "../app/text";
import { dyeOf } from "../graph/icons";
import { type ColourBy, type Colouring, COLOURS, type Group, type SizeBy, SIZES } from "../graph/views";
import { Icon } from "../parts/parts";

function nameOf(t: T, by: ColourBy, g: Group): string {
  if (by === "confidence") return t(`confidence.${g.key as Confidence}`);
  if (g.tint === "mixed" || g.tint === "none") return t(`look.${g.tint}.${by === "tag" ? "tag" : "source"}`);
  return g.name ?? t("look.you");
}

/**
 * Node colour and size. The legend stays visible when the options are collapsed. Clicking an entry selects
 * its group.
 */
export function Look({ dark, colours, most }: { dark: boolean; colours: Colouring | null; most: number | null }) {
  const t = useT();
  const { colourBy, sizeBy } = useApp();
  const [open, setOpen] = useState(false);
  return (
    <section id="look" aria-label={t("look.hint")}>
      <button type="button" className="quiet" id="look-button" aria-expanded={open} title={t("look.hint")} onClick={() => setOpen(!open)}>{t("look.title")}<Icon name={open ? "minus" : "plus"} /></button>
      {open ? (
        <>
          <label>{t("look.colour")}
            <select name="colour-by" value={colourBy} onChange={(e) => void act.setColour(e.target.value as ColourBy)}>{COLOURS.map((c) => <option key={c} value={c}>{t(`look.colour.${c}`)}</option>)}</select>
          </label>
          <label>{t("look.size")}
            <select name="size-by" value={sizeBy} onChange={(e) => set({ sizeBy: e.target.value as SizeBy })}>{SIZES.map((c) => <option key={c} value={c}>{t(`look.size.${c}`)}</option>)}</select>
          </label>
        </>
      ) : null}
      {most === null ? null : <p className="small muted">{t(`look.size.${sizeBy}`)}. {t("look.largest", { count: most })}</p>}
      {colours ? (
        <ul aria-label={t("look.legend")}>
          {colours.groups.map((g) => {
            const colour = dyeOf({ of: colourBy === "confidence" ? "sure" : "group", tint: g.tint }, { dark, ink: "var(--ink)", muted: "var(--muted)" });
            return (
              <li key={g.key}>
                <button type="button" className="quiet" title={t("look.pick")} onClick={() => act.select(g.members)}>
                  <span className="dye" style={colour ? { background: colour, borderColor: colour } : undefined} aria-hidden="true" />
                  <span className="clip">{nameOf(t, colourBy, g)}</span>
                  <span className="num muted">{t.number(g.members.length)}</span>
                </button>
              </li>
            );
          })}
        </ul>
      ) : null}
      {colourBy === "tag" && colours?.groups.every((g) => g.tint === "none") ? <p className="small muted">{t("look.no_tags")}</p> : null}
    </section>
  );
}
