// Tests the Python helper, its examples and the message schema. Needs Python 3.9 or newer.
//
// node tools/check-scripts.mjs
// node tools/check-scripts.mjs --copy   copy the helper into the examples first
import { spawnSync } from "node:child_process";
import { copyFileSync, existsSync, mkdtempSync, readdirSync, readFileSync, rmSync } from "node:fs";
import { tmpdir } from "node:os";
import path from "node:path";
import { Ajv2020 } from "ajv/dist/2020.js";

const root = path.join(import.meta.dirname, "..");
const scripts = path.join(root, "scripts/python");
const read = (file) => JSON.parse(readFileSync(path.join(root, file), "utf8"));
const problems = [];

const helper = path.join(scripts, "template/osint_script.py");
if (process.argv.includes("--copy")) {
  for (const f of readdirSync(scripts)) {
    const copy = path.join(scripts, f, "osint_script.py");
    if (existsSync(copy) && copy !== helper) copyFileSync(helper, copy);
  }
}

// The app has these files built in.
const builtIn = readFileSync(path.join(root, "crates/plugins/src/template.rs"), "utf8");
for (const folder of ["template", "own-table", "page-title"]) {
  for (const f of readdirSync(path.join(scripts, folder), { withFileTypes: true })) {
    if (f.isFile() && !builtIn.includes(`"${folder}" / "${f.name}"`)) problems.push(`${folder}/${f.name} is not built into the app`);
  }
}

const ajv = new Ajv2020({ allErrors: false, strict: true, allowUnionTypes: true });
const schema = read("docs/scripts.schema.json");
ajv.addSchema(schema, "s");
const fits = (part, message) => ajv.validate(`s#/$defs/${part}`, message);

const { good, last, bad } = read("fixtures/scripts/messages.json");
for (const m of [...good, ...last]) if (!fits("from_script", m)) problems.push(`the schema refuses ${JSON.stringify(m)}: ${ajv.errorsText()}`);
for (const m of bad) if (fits("from_script", m)) problems.push(`the schema accepts ${JSON.stringify(m)}`);
const question = { type: "run", input: { type: "company", value: "A", register: "gb", number: "1" }, params: { a: "b" }, limit: 5, key: "k" };
for (const m of [{ type: "hello", protocol: 1 }, question, { type: "cancel" }]) if (!fits("from_app", m)) problems.push(`the schema refuses ${JSON.stringify(m)}: ${ajv.errorsText()}`);

const python = ["python3", "python"].find((p) => spawnSync(p, ["--version"]).status === 0);
if (!python) throw new Error("install Python 3.9 or newer");
const folder = mkdtempSync(path.join(tmpdir(), "osint-scripts-"));
try {
  const said = path.join(folder, "said.jsonl");
  const tests = spawnSync(python, ["-B", "-m", "unittest", "discover", path.join(scripts, "tests")], { cwd: root, stdio: "inherit", env: { ...process.env, SCRIPT_MESSAGES: said } });
  if (tests.status !== 0) problems.push("the tests of the Python helper failed");
  const lines = readFileSync(said, "utf8").split("\n").filter(Boolean);
  if (lines.length < 100) problems.push(`the tests said only ${lines.length} messages`);
  for (const l of lines) if (!fits("from_script", JSON.parse(l))) problems.push(`the helper says what the schema refuses: ${l}`);
  if (problems.length === 0) console.log(`the schema fits ${good.length + last.length + bad.length} examples and ${lines.length} messages of the helper`);
} finally {
  rmSync(folder, { recursive: true, force: true });
}

if (problems.length > 0) {
  console.error(problems.join("\n"));
  process.exit(1);
}
