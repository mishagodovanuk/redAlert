// Signs the default sources, recipes and rules as an update pack.
//
// node tools/pack.mjs key <new file>               create a password protected signing key
// node tools/pack.mjs make <key file> <pack file>   build a pack
//
// Never commit the key file. It allows changing the sources of all users.
import { createPrivateKey, createPublicKey, generateKeyPairSync, sign } from "node:crypto";
import { existsSync, readdirSync, readFileSync, writeFileSync } from "node:fs";
import path from "node:path";
import { createInterface } from "node:readline/promises";
import { fileURLToPath } from "node:url";

const root = path.join(import.meta.dirname, "..");
const about = path.join(root, "sources/updates.json");
const CONTEXT = "osint default sources 1\n"; // same as in crates/library/src/pack.rs

/** Key from a fixed seed, for tests only. */
export const testKey = (byte) => createPrivateKey({ key: Buffer.concat([Buffer.from("302e020100300506032b657004220420", "hex"), Buffer.alloc(32, byte)]), format: "der", type: "pkcs8" });
/** Public key as embedded in the app. */
export const publicPart = (key) => createPublicKey(key).export({ format: "der", type: "spki" }).subarray(-32).toString("base64");
/** Pack format: signature, newline, signed JSON. */
export function pack(content, key) {
  const body = JSON.stringify(content);
  return `${sign(null, Buffer.from(CONTEXT + body), key).toString("base64")}\n${body}`;
}
/** Default records of a folder by id. */
function records(folder) {
  const files = readdirSync(path.join(root, folder), { recursive: true }).filter((f) => f.endsWith(".yaml")).toSorted();
  return Object.fromEntries(files.map((f) => [path.basename(f, ".yaml"), readFileSync(path.join(root, folder, f), "utf8").replaceAll("\r\n", "\n")]));
}
export const sources = () => records("sources");
export const recipes = () => records("recipes");
export const rules = () => records("rules");

/** Sources that are added disabled. */
export const off = () => JSON.parse(readFileSync(path.join(root, "sources/off.json"), "utf8"));

async function password(question) {
  if (!process.stdin.isTTY) throw new Error("run this in a terminal: it asks for a password");
  const io = createInterface({ input: process.stdin, output: process.stdout });
  const answer = io.question(question);
  io._writeToOutput = () => {}; // no echo
  const text = await answer;
  io.close();
  console.log();
  return text;
}

const inside = (file) => !path.relative(root, path.resolve(file)).startsWith("..") && !path.isAbsolute(path.relative(root, path.resolve(file)));

async function main([what, key, out]) {
  if (what === "key" && key) {
    if (inside(key)) throw new Error("keep the key outside of the project folder");
    if (existsSync(key)) throw new Error(`${key} exists already`);
    const passphrase = await password("New password: ");
    if (passphrase.length < 12) throw new Error("use at least 12 characters");
    if (await password("Again: ") !== passphrase) throw new Error("these were different");
    const { privateKey } = generateKeyPairSync("ed25519");
    writeFileSync(key, privateKey.export({ format: "pem", type: "pkcs8", cipher: "aes-256-cbc", passphrase }), { flag: "wx", mode: 0o600 });
    return console.log(`Keep ${key} and a copy of it safe.\nAdd this to "keys" in sources/updates.json: ${publicPart(privateKey)}`);
  }
  if (what === "make" && key && out) {
    const { number, made, keys } = JSON.parse(readFileSync(about, "utf8"));
    const secret = createPrivateKey({ key: readFileSync(key), passphrase: await password("Password: ") });
    if (!keys.includes(publicPart(secret))) throw new Error("no app trusts this key: it is not in sources/updates.json");
    const all = { sources: sources(), recipes: recipes(), rules: rules() };
    writeFileSync(out, pack({ number, made, ...all, off: off() }, secret), { flag: "wx" });
    const counts = Object.entries(all).map(([name, of]) => `${Object.keys(of).length} ${name}`);
    return console.log(`pack ${number} of ${made} with ${counts.join(", ")}: ${out}`);
  }
  throw new Error("usage: pack.mjs key <new file> | pack.mjs make <key file> <pack file>");
}

if (process.argv[1] === fileURLToPath(import.meta.url)) {
  await main(process.argv.slice(2)).catch((e) => {
    console.error(e.message);
    process.exit(1);
  });
}
