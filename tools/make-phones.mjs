// Generates the phone numbering plans from libphonenumber (https://github.com/google/libphonenumber,
// Apache-2.0).
//
// Usage: node tools/make-phones.mjs <PhoneNumberMetadata.xml> <version>
//
// Writes crates/kinds/data/phones.json and the example numbers in fixtures/phones.json.
import { readFileSync, writeFileSync } from "node:fs";
import path from "node:path";

const [file, version] = process.argv.slice(2);
if (!file || !/^\d+\.\d+\.\d+$/.test(version ?? "")) throw new Error("usage: node tools/make-phones.mjs <PhoneNumberMetadata.xml> <version>");
const root = path.join(import.meta.dirname, "..");
const xml = readFileSync(file, "utf8").replace(/<!--[^]*?-->/g, "").replace(/<!DOCTYPE[^]*?\]>/, "");

/** Order matters, a number can match several types. */
const TYPES = { premiumRate: "premium_rate", tollFree: "toll_free", sharedCost: "shared_cost", voip: "voip", personalNumber: "personal", pager: "pager", uan: "company", voicemail: "voicemail", fixedLine: "fixed_line", mobile: "mobile" };

const attribute = (text, name) => new RegExp(`(?:^|\\s)${name}="([^"]*)"`).exec(text)?.[1];
const pattern = (text) => text?.replace(/\s+/g, "");
const inside = (text, tag) => new RegExp(`<${tag}(?:\\s[^>]*)?>([^]*?)</${tag}>`).exec(text)?.[1];
/** Expands "[5-7],9". */
const lengths = (text) => text.split(",").flatMap((p) => {
  const m = /^\[(\d+)-(\d+)\]$/.exec(p);
  return m ? Array.from({ length: m[2] - m[1] + 1 }, (_, i) => Number(m[1]) + i) : [Number(p)];
}).filter((n) => n > 0);

const plans = [];
const examples = [];
for (const [, head, body] of xml.matchAll(/<territory\s([^>]*)>([^]*?)<\/territory>/g)) {
  const id = attribute(head, "id");
  const code = attribute(head, "countryCode");
  if (!/^([A-Z]{2}|001)$/.test(id) || !/^\d{1,3}$/.test(code)) throw new Error(`unexpected territory ${id} ${code}`);
  const types = [];
  for (const [tag, name] of Object.entries(TYPES)) {
    const about = inside(body, tag);
    if (!about) continue;
    const digits = lengths(attribute(/<possibleLengths\s([^>]*)>/.exec(about)?.[1] ?? "", "national") ?? "");
    if (!digits.length) throw new Error(`${id} ${tag} has no lengths`);
    types.push([name, digits, pattern(inside(about, "nationalNumberPattern"))]);
    const example = inside(about, "exampleNumber")?.trim();
    if (example) examples.push([`+${code}${example}`, id === "001" ? null : id, name]);
  }
  const prefix = attribute(head, "nationalPrefix");
  plans.push({
    code,
    ...(id !== "001" && { country: id }),
    ...(attribute(head, "mainCountryForCode") === "true" && { main: true }),
    ...(attribute(head, "leadingDigits") && { starts: pattern(attribute(head, "leadingDigits")) }),
    abroad: pattern(attribute(head, "internationalPrefix")) ?? "00",
    ...((attribute(head, "nationalPrefixForParsing") ?? prefix) && { trunk: pattern(attribute(head, "nationalPrefixForParsing") ?? prefix) }),
    ...(attribute(head, "nationalPrefixTransformRule") && { becomes: attribute(head, "nationalPrefixTransformRule") }),
    any: pattern(inside(inside(body, "generalDesc"), "nationalNumberPattern")),
    types
  });
}
if (plans.length < 240) throw new Error(`only ${plans.length} plans`);
// Main country of a shared calling code first, as in libphonenumber.
const order = plans.toSorted((a, b) => a.code.localeCompare(b.code) || Number(b.main ?? false) - Number(a.main ?? false) || (a.country ?? "").localeCompare(b.country ?? ""));
const lines = (all) => `[\n${all.map((x) => JSON.stringify(x)).join(",\n")}\n]`;
writeFileSync(path.join(root, "crates/kinds/data/phones.json"), `{"from": "libphonenumber ${version}, Apache-2.0", "plans": ${lines(order)}}\n`);
writeFileSync(path.join(root, "fixtures/phones.json"), `${lines(examples)}\n`);
console.log(`${plans.length} plans, ${examples.length} examples`);
