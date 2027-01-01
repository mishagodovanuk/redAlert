import type { SourceRecord } from "@osint/client";
import { expect, test } from "vitest";
import { asKind, blank, compare, covers, differences, documents, KINDS, linesOf, nameIn, read, same, sameName, tabOf, tabsOf, takeSecret, textIn, whole, write } from "./record";

// Engine format, without empty fields.
const bare = {
  schema: 1, name: "Mine", kind: "http", contact: "passive", input: { types: ["domain"] },
  requests: [{ id: "main", url: "https://a.example/{{input.value}}", headers: { "X-Api-Key": "abc123" } }],
  mapping: [{ each: "$", value: "$.a", property: "a" }]
} as unknown as SourceRecord;

test("missing fields are filled in, and that is no change", () => {
  const r = whole(bare);
  expect(r.requests[0]).toMatchObject({ method: "get", query: {}, types: [], take: {} });
  expect(r.mapping[0]).toMatchObject({ change: [], confidence: "likely" });
  expect(r.response.bad_key).toEqual([401, 403]);
  expect(r.response.says).toEqual([]);
  expect(r.limits).toMatchObject({ parallel: 1, results: 500 });
  expect(whole(r)).toEqual(r);
  expect(same(bare, r)).toBe(true);
  expect(same(bare, { ...r, website: null })).toBe(true);
  expect(same(bare, { ...r, name: "Other" })).toBe(false);
});

test("name servers and sign-in are kept as they are", () => {
  const r = { ...bare, dns: { records: ["A"] }, auth: { credential: "K" } } as unknown as SourceRecord;
  expect(whole(r).dns).toEqual({ records: ["A"], servers: [] });
  expect(whole(r).auth).toEqual({ credential: "K", place: "header", optional: false });
  const two = write(whole(r), "dns.servers", ["192.0.2.1"]);
  expect(whole(two).dns).toEqual({ records: ["A"], servers: ["192.0.2.1"] });
});

test("a null inside a JSON body is a value", () => {
  const a = write(whole(bare), "requests[0].body", { json: { x: null } });
  expect(same(a, write(a, "requests[0].body", { json: {} }))).toBe(false);
});

test("fields are read and written by the names the engine uses", () => {
  const r = whole(bare);
  const next = write(r, "requests[0].url", "https://b.example/");
  expect(read(next, "requests[0].url")).toBe("https://b.example/");
  expect(read(r, "requests[0].url")).toBe("https://a.example/{{input.value}}");
  expect(next.mapping).toBe(r.mapping);
  expect(read(r, "auth.name")).toBeUndefined();
  expect(covers("requests[0].query", "requests[0].query.a.b")).toBe(true);
  expect(covers("requests[1]", "requests[10].url")).toBe(false);
});

test("every field has a tab that is shown", () => {
  expect(tabOf("requests[0].url")).toBe("request");
  expect(tabOf("fallback")).toBe("limits");
  expect(tabOf("contact")).toBe("general");
  expect(tabOf("mapping[2].each")).toBe("mapping");
  for (const kind of KINDS) {
    const tabs = tabsOf(kind);
    for (const f of Object.keys(blank(kind)).filter((k) => read(blank(kind), k) && !["response", "limits", "mapping", "requests"].includes(k))) expect(tabs).toContain(tabOf(f));
  }
});

test("another kind and back loses nothing", () => {
  const r = whole(bare);
  const [link, parked] = asKind(r, "link", {});
  expect(link).toMatchObject({ kind: "link", requests: [], mapping: [], link: "https://" });
  const [dns, more] = asKind(link, "dns", parked);
  expect(dns.mapping).toEqual(r.mapping);
  expect(same(asKind(dns, "http", more)[0], r)).toBe(true);
});

test("a new list has all it needs, and turning a source into one keeps the rest", () => {
  const list = blank("list", "Mine");
  expect(list).toMatchObject({ requests: [{ url: "https://" }], list: { compare: "name", names: [{ each: "$", value: "$.name", means: "name" }], least: 80 }, response: { format: "csv" } });
  expect(whole(list)).toEqual(list);
  expect(tabsOf("list")).toContain("list");
  expect(tabsOf("http")).not.toContain("list");
  const [turned, parked] = asKind(whole(bare), "list", {});
  expect(turned).toMatchObject({ list: { compare: "value" }, mapping: whole(bare).mapping });
  expect(same(asKind(turned, "http", parked)[0], whole(bare))).toBe(true);
  const sent = { ...bare, kind: "list", list: { names: [{ value: "$.a" }] } } as unknown as SourceRecord;
  expect(whole(sent).list).toEqual({ entries: [], compare: "name", types: {}, least: 80, names: [{ each: "$", value: "$.a", means: "name" }] });
});

test("a new site check says which account it found, and only as possible", () => {
  const site = blank("site", "Mine");
  expect(site).toMatchObject({ input: { types: ["username"] }, site: { page: "https://", missing_texts: [], moved_is_missing: false }, mapping: [{ type: "account", confidence: "possible" }, { property: "site", from: "account" }] });
  expect(whole(site)).toEqual(site);
  expect([tabOf("site.page"), tabOf("site.nobody"), tabOf("site.missing_texts[0]")]).toEqual(["request", "response", "response"]);
  const [turned, parked] = asKind(whole(bare), "site", {});
  expect(turned.requests).toEqual(whole(bare).requests);
  expect(same(asKind(turned, "http", parked)[0], whole(bare))).toBe(true);
});

test("a comparison names each field that differs", () => {
  const next = write(write(whole(bare), "requests[0].url", "https://b.example/"), "limits.per_second", 2);
  expect(compare(bare, next)).toEqual([
    { field: "requests[0].url", before: "https://a.example/{{input.value}}", after: "https://b.example/" },
    { field: "limits.per_second", before: null, after: "2" }
  ]);
});

test("a key moves out of a header, and only from where it is clear", () => {
  const moved = takeSecret(whole(bare), "requests[0].headers.X-Api-Key");
  expect(moved).toMatchObject({ secret: "abc123", auth: { place: "header", name: "X-Api-Key" } });
  expect(JSON.stringify(moved?.record)).not.toContain("abc123");
  const bearer = write(whole(bare), "requests[0].headers", { Authorization: "Bearer abc.def" });
  expect(takeSecret(bearer, "requests[0].headers.Authorization")).toMatchObject({ secret: "abc.def", auth: { place: "bearer", name: null } });
  expect(takeSecret(whole(bare), "requests[0].url")).toBeNull();
  expect(takeSecret(write(bearer, "requests[0].headers", { K: "a{{input.value}}" }), "requests[0].headers.K")).toBeNull();
});

test("texts fall back to English, and files hold several sources", () => {
  expect(textIn({ en: "a", uk: "б" }, "uk")).toBe("б");
  expect(textIn({ en: "a" }, "uk")).toBe("a");
  expect(textIn("x", "uk")).toBe("x");
  expect(documents("# shared\n---\nname: A\n---\r\nname: B\nx: a---b\n---\n")).toHaveLength(2);
});

test("a script has no mapping, gets its key with the value, and gives another kind back what it had", () => {
  const script = blank("script", "Mine");
  expect(script).toMatchObject({ script: { program: "", arguments: [], folder: null }, limits: { timeout_seconds: 300, retries: 0 }, mapping: [], requests: [] });
  expect(whole(script)).toEqual(script);
  expect(tabsOf("script")).not.toContain("mapping");
  const keyed = { ...whole(bare), auth: { credential: "K", place: "query", name: "key", optional: true } } as SourceRecord;
  const [turned, parked] = asKind(keyed, "script", {});
  expect(turned.auth).toMatchObject({ credential: "K", place: "header", name: null });
  const [back] = asKind({ ...turned, auth: { ...turned.auth, credential: "Other" } } as SourceRecord, "http", parked);
  expect(back.auth).toEqual({ credential: "Other", place: "query", name: "key", optional: true });
  expect(back.mapping).toEqual(keyed.mapping);
  expect(whole({ ...bare, kind: "script", script: { program: "python" } } as unknown as SourceRecord).script).toEqual({ program: "python", arguments: [], folder: null });
});

test("arguments keep their order, their spaces and what is there twice", () => {
  expect(linesOf("-v\r\n-v\n\n two words \n")).toEqual(["-v", "-v", " two words "]);
});

test("versions of recipes and rules are compared by field", () => {
  const old = { name: "A", steps: [{ sources: ["dns"], most: 10 }], dates: null };
  expect(differences(old, { ...old })).toEqual([]);
  expect(differences(old, { name: "A", steps: [{ sources: ["dns", "rdap"], most: 5 }] })).toEqual([
    { field: "steps[0].most", before: "10", after: "5" },
    { field: "steps[0].sources[1]", before: null, after: "rdap" }
  ]);
});

test("the same name is noticed in any language", () => {
  expect(sameName("Domain overview", " domain OVERVIEW")).toBe(true);
  expect(sameName({ en: "Same address", uk: "Та сама адреса" }, "та сама адреса")).toBe(true);
  expect(sameName({ en: "A", uk: "Б" }, { en: "B", uk: "В" })).toBe(false);
  expect(nameIn("input: []\nname:  Mine \nx: [")).toBe("Mine");
  expect(nameIn("PNG")).toBeUndefined();
});
