// Actions on whole sources.
import { ApiFailure, type Problem, type SourceRecord, type SourceRow } from "@osint/client";
import { attempt, call, failed, forget, go, loadSources, say } from "../app/actions";
import { get, set, type SourceStatus } from "../app/state";
import { documents } from "./record";

export function statusOf(s: SourceRow, keys: ReadonlySet<string>): SourceStatus {
  if (!s.enabled) return "off";
  if (s.credential && !s.key_optional && !keys.has(s.credential)) return "needs_key";
  return s.test_passed === null ? "untested" : s.test_passed ? "tested" : "failing";
}

export type KeyTest = { is: "works" | "wrong" | "unclear"; source: string; problem: Problem | null };

/**
 * Tests a key with the sample value of one of its sources. Any answer proves the key, including "nothing
 * found". Tries the next source on an outage. `undefined` if none gave an answer.
 */
export async function tryKey(users: { id: string; record: SourceRecord }[]): Promise<KeyTest | null> {
  let last: KeyTest | null = null;
  for (const { id, record } of users) {
    const sample = record.auth?.sample;
    if (!sample) continue;
    const { outcome, problem } = await call({ op: "source.test", args: { source: id, record, type: sample.type, value: sample.value, params: null } });
    const is = problem === "bad_key" ? "wrong" : outcome === "could_not_check" ? "unclear" : "works";
    last = { is, source: record.name, problem };
    if (is !== "unclear") break;
  }
  return last;
}

/** Changes sources and refreshes the library, also after a partial failure. */
export async function change(what: () => Promise<unknown>): Promise<boolean> {
  forget();
  const ok = await attempt(what);
  await attempt(loadSources);
  return ok;
}

export const enable = (ids: string[], on: boolean) =>
  change(async () => { for (const source of ids) await call({ op: "source.enable", args: { source, on } }); });

export const favourite = (source: string, on: boolean) =>
  attempt(async () => {
    await call({ op: "source.favourite", args: { source, on } });
    set((s) => ({ sources: s.sources.map((x) => (x.id === source ? { ...x, favourite: on } : x)) }));
  });

/** Restored sources are disabled, except for those in `on`. */
export async function restore(ids: string[], on: ReadonlySet<string> = new Set()): Promise<boolean> {
  const ok = await change(async () => {
    for (const source of ids) {
      await call({ op: "source.restore", args: { source } });
      if (on.has(source)) await call({ op: "source.enable", args: { source, on: true } });
    }
  });
  if (ok) say(on.size ? "say.restored" : "say.restored_off", { count: ids.length });
  return ok;
}

export async function remove(ids: string[]): Promise<boolean> {
  const on = new Set(get().sources.filter((s) => s.enabled && ids.includes(s.id)).map((s) => s.id));
  const ok = await change(async () => { for (const source of ids) await call({ op: "source.delete", args: { source } }); });
  if (ok) say("say.source_deleted", { count: ids.length }, { undo: () => restore(ids, on) });
  return ok;
}

export function purge(ids: string[], then: () => unknown): void {
  const run = async () => {
    await change(async () => { for (const source of ids) await call({ op: "source.purge", args: { source } }); });
    then();
  };
  set({ ask: { is: "confirm", title: "purge.title", text: "purge.text", yes: "purge.yes", values: { count: ids.length }, danger: true, run } });
}

export async function duplicate(id: string, name: string): Promise<void> {
  await change(async () => {
    const { row } = await call({ op: "source.duplicate", args: { source: id, name } });
    say("say.duplicated");
    go("sources", row.id);
  });
}

/** Only changes categories, so earlier key confirmations remain valid. */
export const recategorise = (ids: string[], next: (categories: string[]) => string[]) =>
  change(async () => {
    for (const source of ids) {
      const { row, record } = await call({ op: "source.get", args: { source } });
      const before = record.categories ?? [];
      const categories = [...new Set(next(before))];
      if (categories.join("\n") !== before.join("\n")) await call({ op: "source.update", args: { source, base: row.revision, record: { ...record, categories }, no_secret: true } });
    }
  });

export async function loadDefaults(): Promise<void> {
  await change(async () => {
    const count = await call({ op: "source.defaults" });
    say(count ? "say.defaults" : "say.no_defaults", { count });
  });
}

/** Exports sources as YAML. Asks if one may contain a key. */
export async function share(ids: string[], show: (text: string) => void, sure = false): Promise<void> {
  const texts: string[] = [];
  for (const source of ids) {
    try {
      texts.push(await call({ op: "source.export", args: { source, no_secret: sure } }));
    } catch (e) {
      if (!(e instanceof ApiFailure) || e.code !== "holds_secret") return failed(e);
      const name = get().sources.find((s) => s.id === source)?.name ?? source;
      return set({ ask: { is: "confirm", title: "share.secret_title", text: "share.secret_text", yes: "share.secret_yes", values: { name, fields: e.flaws.map((f) => f.field).join(", ") }, danger: true, run: () => share(ids, show, true) } });
    }
  }
  show(texts.map((t) => t.trimEnd()).join("\n---\n") + "\n");
}

export type Imported = { name: string; id: string | null; hosts: string[]; credential: string | null; failure: ApiFailure | null };

/** Imports sources one by one, disabled. */
export async function take(text: string): Promise<Imported[]> {
  const out: Imported[] = [];
  let n = 0;
  for (const part of documents(text)) {
    n++;
    try {
      const { row, record } = await call({ op: "source.import", args: { text: part } });
      const { hosts, credential } = await call({ op: "source.preview", args: { record } });
      out.push({ name: row.name, id: row.id, hosts, credential, failure: null });
    } catch (e) {
      if (!(e instanceof ApiFailure)) throw e;
      out.push({ name: /^name:\s*(.+)$/m.exec(part)?.[1]?.trim() ?? `#${n}`, id: null, hosts: [], credential: null, failure: e });
    }
  }
  await attempt(loadSources);
  return out;
}

/** Downloads a text file through the webview. */
export function download(name: string, text: string | Blob, type = "application/yaml"): void {
  const url = URL.createObjectURL(new Blob([text], { type }));
  const a = Object.assign(document.createElement("a"), { href: url, download: name });
  a.click();
  setTimeout(() => URL.revokeObjectURL(url), 10_000);
}
