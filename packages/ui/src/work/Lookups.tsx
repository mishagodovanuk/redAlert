// All lookups of the case, including those without results.
import type { Outcome, RunRow } from "@osint/client";
import { useState } from "react";
import * as act from "../app/actions";
import { useApp } from "../app/state";
import { useT } from "../app/text";
import { OutcomeTag, TypeIcon } from "../parts/parts";
import { useAnswer } from "./answer";
import { askedWith } from "./Numbers";

const PAGE = 50;
const OUTCOMES: Outcome[] = ["found", "nothing_found", "partly_done", "could_not_check"];

async function read(outcome: Outcome | null, pages: number): Promise<{ runs: RunRow[]; more: boolean }> {
  const runs: RunRow[] = [];
  for (let i = 0; i < pages; i++) {
    // oxlint-disable-next-line no-await-in-loop -- each page starts where the previous one ended
    const next = await act.call({ op: "run.list", args: { before: runs.at(-1)?.id ?? null, limit: PAGE, outcome } });
    runs.push(...next);
    if (next.length < PAGE) return { runs, more: false };
  }
  return { runs, more: true };
}

export function Lookups() {
  const t = useT();
  const [outcome, setOutcome] = useState<Outcome | null>(null);
  const [pages, setPages] = useState(1);
  // A lookup without results does not change the case.
  const done = useApp((s) => s.jobs.filter((j) => j.state === "done").length);
  const answer = useAnswer(() => read(outcome, pages), `${outcome} ${pages} ${done}`);
  const list = answer === "failed" ? null : answer;
  return (
    <div id="info" className="ways" aria-busy={!answer}>
      <h2>{t("lookups.title")}</h2>
      <p className="small muted">{t("lookups.text")}</p>
      <div className="scope">
        <label>{t("lookups.show")}{" "}
          <select name="outcome" value={outcome ?? ""} onChange={(e) => { setOutcome((e.target.value || null) as Outcome | null); setPages(1); }}>
            <option value="">{t("lookups.all")}</option>
            {OUTCOMES.map((o) => <option key={o} value={o}>{t(`outcome.${o}`)}</option>)}
          </select>
        </label>
      </div>
      {answer === "failed" ? <p className="note warn" role="alert">{t("lookups.failed")}</p> : null}
      {list && !list.runs.length ? <p className="muted">{t("lookups.none")}</p> : null}
      {list?.runs.length ? <ul id="lookups">{list.runs.map((r) => <Lookup key={r.id} r={r} />)}</ul> : null}
      {list?.more ? <button type="button" className="btn" id="more-lookups" onClick={() => setPages(pages + 1)}>{t("lookups.more")}</button> : null}
    </div>
  );
}

function Lookup({ r }: { r: RunRow }) {
  const t = useT();
  const entity = useApp((s) => s.entities.get(r.entity));
  const readOnly = useApp((s) => s.info?.read_only ?? true);
  const known = useApp((s) => s.sources.some((x) => x.id === r.source && x.enabled));
  const unchecked = r.outcome === null || r.outcome === "could_not_check";
  return (
    <li className="jobrow" data-run={r.id}>
      <div className="row">
        {r.outcome ? <OutcomeTag of={r.outcome} /> : <span className="tag warn">{t("lookups.unfinished")}</span>}
        <b className="grow clip">{r.source_name}</b>
        {entity && known && unchecked && !readOnly ? <button type="button" className="quiet" onClick={() => void act.lookUp([r.source], [entity.id], true, r.asked_with?.number)}>{t("jobs.retry")}</button> : null}
      </div>
      {entity ? <button type="button" className="lrow" onClick={() => void act.visit(entity.id)}><TypeIcon type={entity.type} /><span className="clip">{entity.display}</span></button>
        : <p className="small muted">{t("lookups.gone")}</p>}
      <p className="small muted">{t.moment(r.started)}{r.withdrawn ? `, ${t("lookups.withdrawn")}` : ""}</p>
      {r.asked_with ? <p className="small muted wrap">{askedWith(t, r.asked_with)}</p> : null}
      {r.problem ? <p className="small">{t(`problem.${r.problem}`)}</p> : null}
    </li>
  );
}
