// Renders a report as a self-contained HTML page. The input is already redacted (ADR 0048).
import type { Confidence, Odds, Basis, ReportView, ShownCapture, ShownClaim, ShownName, ShownRun } from "@osint/client";
import { periodText } from "../app/actions";
import { speak, type T } from "../app/text";
import { askedWith } from "../work/Numbers";
import { said } from "../work/said";
import { graphDrawing } from "./graph";
import { html, type Html, own } from "./html";
import type { mapDrawing as draw } from "./map";
import css from "./paper.css?raw";

/** Likelihood scale with its percentages. */
export const LADDER: [Odds, string][] = [["remote", "0–5 %"], ["highly_unlikely", "5–20 %"], ["unlikely", "20–45 %"], ["even", "45–55 %"], ["likely", "55–80 %"], ["highly_likely", "80–95 %"], ["almost_certain", "95–100 %"]];
export const BASES: Basis[] = ["high", "moderate", "low"];
const LEVELS: Confidence[] = ["confirmed", "likely", "possible"];

/** Always UTC. */
const clock = (t: T) => {
  const day = new Intl.DateTimeFormat(t.lang, { dateStyle: "medium", timeStyle: "short", timeZone: "UTC" });
  return (ms: number) => `${day.format(ms)} UTC`;
};
export const nameIn = (t: T) => (n: ShownName) => n.text ?? t("paper.someone", { type: t.named("type", n.type), number: String(n.number ?? "") });

/** Likelihood scale with the chosen step marked. */
const step = (odds: Odds) => html`<svg class="ladder" viewBox="0 0 250 12" preserveAspectRatio="none" aria-hidden="true">${LADDER.map(([o], i) => html`<rect x="${i * 36}" y="${o === odds ? 0 : 3}" width="34" height="${o === odds ? 12 : 6}" fill="${o === odds ? "#1b2930" : "#cfdadf"}"/>`)}</svg>`;

const who = (t: T, c: ShownClaim) => (c.maker === "user" ? t("paper.by_author") : c.maker === "derived" ? t("paper.by_app") : (c.source ?? t("maker.source")));

function claims(t: T, list: readonly ShownClaim[], link: boolean): Html | null {
  if (!list.length) return null;
  const at = clock(t);
  return html`<table><thead><tr><th>${t("paper.says")}</th><th>${t("paper.by")}</th><th>${t("paper.sure")}</th><th>${t("paper.learned")}</th></tr></thead><tbody>${list.map((c) => html`<tr><td>${c.property === null ? t(link ? "paper.linked" : "paper.exists") : html`<b>${t.named("property", c.property)}</b>: ${said(t, c.property, c.value)}`}${periodText(t, c.period) ? html`<div class="small">${periodText(t, c.period)}</div>` : null}</td><td>${who(t, c)}${c.imported ? html`<div class="small">${t("paper.imported")}</div>` : null}${c.asked_with ? html`<div class="small">${askedWith(t, c.asked_with)}</div>` : null}${c.page ? html`<div class="mono">${c.page}</div>` : null}${c.reply ? html`<div class="mono">SHA-256 ${c.reply}</div>` : null}</td><td>${t(`confidence.${c.confidence}`)}</td><td class="time">${at(c.at)}</td></tr>`)}</tbody></table>`;
}

const captured = (t: T, c: ShownCapture) => html`<dl><dt>${t("capture.page")}</dt><dd>${c.page}</dd><dt>${t("capture.saved")}</dt><dd>${clock(t)(c.at)}, ${t(`capture.way.${c.way}`)}</dd><dt>SHA-256</dt><dd class="mono">${c.hash}</dd></dl>${c.unchanged ? html`<p class="small">${t("paper.unchanged")}</p>` : html`<p class="bad">${t("paper.altered")}</p>`}${c.picture ? html`<img src="data:image/${c.picture.format};base64,${c.picture.data}" width="${c.picture.width}" height="${c.picture.height}" alt="${t("capture.picture")}">` : null}`;

const result = (t: T, r: ShownRun) => html`<span${r.outcome === "could_not_check" ? html` class="bad"` : null}>${r.outcome ? t(`outcome.${r.outcome}`) : t("paper.running")}</span>${r.problem ? html`<div class="small">${t(`paper.why.${r.problem}`)}</div>` : null}`;

type Drawn = ReturnType<typeof draw>;

export function paper(v: ReportView, map: Drawn = null): Html {
  const t = speak(v.language);
  const at = clock(t);
  const named = nameIn(t);
  const both = { confirmed: t("confidence.confirmed"), likely: t("confidence.likely"), possible: t("confidence.possible") };
  const graph = v.graph && graphDrawing(v.graph, t("paper.graph"), named, (r) => t.named("relation", r), both);
  const section = (title: string, ...rest: Parameters<typeof html>[1][]) => html`<section><h2>${title}</h2>${rest}</section>`;
  const odds = v.conclusions.some((c) => c.odds);
  const bases = v.conclusions.some((c) => c.basis);
  const sure = new Set(v.evidence.flatMap((e) => e.said.map((c) => c.confidence)));
  const replies = v.evidence.some((e) => e.said.some((c) => c.reply));
  const pages = v.evidence.some((e) => e.exhibit.is === "capture");

  return html`<article class="paper" lang="${v.language}">
<header><h1>${v.title || t("paper.untitled")}</h1><p class="by">${v.author ? html`${v.author}, ` : null}${at(v.at)}</p>
${v.summary ? html`<p class="answer">${v.summary}</p>` : null}
${v.left_out ? html`<p class="gone">${t("paper.left_out", { count: v.left_out })}</p>` : null}</header>
${v.conclusions.length ? section(t("paper.conclusions"), v.conclusions.map((c) => html`<div class="says"><p class="text">${c.text}</p><div class="beside">
${c.odds ? html`<p><b>${t(`odds.${c.odds}`)}</b>, ${LADDER.find(([o]) => o === c.odds)?.[1]}</p>${step(c.odds)}` : html`<p>${t("paper.observed")}</p>`}
${c.basis ? html`<p>${t(`basis.${c.basis}`)}${c.why ? html`: ${c.why}` : null}</p>` : c.why ? html`<p>${c.why}</p>` : null}
${c.standing === "nothing" ? html`<p class="lacks">${t("paper.nothing")}</p>` : c.standing === "only_words" ? html`<p class="lacks">${t("paper.only_words")}</p>` : null}
${c.evidence.length ? html`<p>${t("paper.evidence_of")} ${c.evidence.map((n, i) => html`${i ? ", " : null}<a href="#e${n}">${n}</a>`)}</p>` : null}
${c.gone ? html`<p class="lacks">${t("paper.gone", { count: c.gone })}</p>` : null}</div></div>`)) : null}
${v.open ? section(t("paper.open"), html`<p class="text">${v.open}</p>`) : null}
${v.purpose || v.out_of_scope ? section(t("paper.purpose"), v.purpose ? html`<p class="text">${v.purpose}</p>` : null, v.out_of_scope ? html`<h3>${t("paper.out_of_scope")}</h3><p class="text">${v.out_of_scope}</p>` : null) : null}
${graph ? section(t("paper.graph"), html`<figure>${graph}</figure>`) : v.graph && v.graph.count ? section(t("paper.graph"), html`<p>${t("paper.graph_large", { count: v.graph.count })}</p>`) : null}
${map && v.map ? section(t("paper.map"), html`<figure>${map.drawing}</figure><ol class="pins">${map.pins.map((p) => html`<li><b>${p.number}</b>${p.places.map((x, i) => {
    const place = v.map?.[x.index];
    return place ? html`${i ? "; " : null}${named(place.name)}${x.precision ? html` <span class="small">(${t(`map.precision.${x.precision}`)})</span>` : null}` : null;
  })}</li>`)}</ol>`) : null}
${v.evidence.length ? section(t("paper.evidence"), v.evidence.map((e) => {
    const x = e.exhibit;
    const [kind, title] = x.is === "entity" ? [t.named("type", x.name.type), named(x.name)] : x.is === "link" ? [t("paper.link"), `${named(x.from)} – ${t.named("relation", x.relation)} – ${named(x.to)}`] : x.is === "capture" ? [t("capture.one"), x.capture.title || x.capture.page] : [t("paper.lookup"), x.run.source];
    return html`<section class="exhibit" id="e${e.number}"><h3><span class="no">${e.number}</span><span>${title} <span class="kind">${kind}</span></span></h3>
${x.is === "capture" ? html`<p>${t("paper.about", { name: named(x.about) })}</p>${captured(t, x.capture)}` : x.is === "run" ? html`<dl><dt>${t("paper.looked_up")}</dt><dd>${x.run.about ? named(x.run.about) : t("paper.deleted")}</dd><dt>${t("paper.when")}</dt><dd>${at(x.run.at)}</dd><dt>${t("paper.result")}</dt><dd>${result(t, x.run)}</dd></dl>` : claims(t, e.said, x.is === "link")}
${e.more ? html`<p class="small">${t("paper.more", { count: e.more })}</p>` : null}${e.left_out ? html`<p class="small">${t("paper.facts_left_out", { count: e.left_out })}</p>` : null}</section>`;
  })) : null}
${v.checked.length ? section(t("paper.checked"), html`<p>${t("paper.checked_text")}</p><table><thead><tr><th>${t("paper.when")}</th><th>${t("paper.source")}</th><th>${t("paper.looked_up")}</th><th>${t("paper.result")}</th></tr></thead><tbody>${v.checked.map((r) => html`<tr><td class="time">${at(r.at)}</td><td>${r.source}${r.asked_with ? html`<div class="small">${askedWith(t, r.asked_with)}</div>` : null}${r.page ? html`<div class="mono">${r.page}</div>` : null}</td><td>${r.about ? named(r.about) : t("paper.deleted")}</td><td>${result(t, r)}</td></tr>`)}</tbody></table>`) : null}
${v.sources.length ? section(t("paper.sources"), html`<table><thead><tr><th>${t("paper.source")}</th><th>${t("paper.origin")}</th><th>${t("paper.lookups")}</th><th>${t("paper.first")}</th><th>${t("paper.last")}</th></tr></thead><tbody>${v.sources.map((s) => html`<tr><td>${s.name}</td><td>${s.origin}</td><td>${t.number(s.lookups)}</td><td class="time">${at(s.first)}</td><td class="time">${at(s.last)}</td></tr>`)}</tbody></table>`) : null}
${section(t("paper.reading"), odds ? html`<h3>${t("paper.odds")}</h3><p>${t("paper.odds_text")}</p><dl>${LADDER.toReversed().map(([o, chance]) => html`<dt>${t(`odds.${o}`)}</dt><dd>${chance}</dd>`)}</dl>` : null,
    bases ? html`<h3>${t("paper.basis")}</h3><p>${t("paper.basis_text")}</p><dl>${BASES.map((b) => html`<dt>${t(`basis.${b}`)}</dt><dd>${t(`basis.${b}_text`)}</dd>`)}</dl>` : null,
    sure.size ? html`<h3>${t("paper.levels")}</h3><dl>${LEVELS.map((l) => html`<dt>${t(`confidence.${l}`)}</dt><dd>${t(`paper.level.${l}`)}</dd>`)}</dl>` : null,
    replies || pages ? html`<p>${t("paper.hashes")}</p>` : null,
    html`<p>${t("paper.footer")}</p>`)}
</article>`;
}

/** Country shapes are only loaded if there is a map. */
export async function mapOf(v: ReportView): Promise<Drawn> {
  return v.map?.length ? (await import("./map")).mapDrawing(v.map, speak(v.language)("paper.map")) : null;
}

/** The CSP of the page blocks scripts and all external content. */
export const file = (v: ReportView, map: Drawn): string => html`${own("<!doctype html>\n")}<html lang="${v.language}"><head><meta charset="utf-8"><meta http-equiv="Content-Security-Policy" content="default-src 'none'; img-src data:; style-src 'unsafe-inline'"><meta name="viewport" content="width=device-width"><meta name="referrer" content="no-referrer"><title>${v.title || speak(v.language)("paper.untitled")}</title><style>body{margin:0}${own(css)}</style></head><body>${paper(v, map)}</body></html>
`.text;
export { css };
