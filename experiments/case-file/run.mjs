// Runs the case file experiment with encryption on Windows, Linux or macOS.
//
// Usage: node run.mjs [folder containing a.zip]
import { execFileSync } from "node:child_process";
import { createHash } from "node:crypto";
import { mkdirSync, readFileSync, rmSync, writeFileSync } from "node:fs";
import path from "node:path";

const URL_ZIP = "https://github.com/utelle/SQLite3MultipleCiphers/releases/download/v2.8.0/sqlite3mc-2.8.0-sqlite-3.54.1-amalgamation.zip";
const SHA256 = "426d5f6c1800f6da21bb2f6b8c1ec8f7cd219b48bc4d54319859e5c345444c0f";
const here = import.meta.dirname;
const work = path.join(here, "target/sqlite3mc");
rmSync(work, { recursive: true, force: true }); // only written by this script
for (const d of ["src", "lib", "cases"]) mkdirSync(path.join(work, d), { recursive: true });

const bytes = process.argv[2] ? readFileSync(path.join(process.argv[2], "a.zip")) : Buffer.from(await (await fetch(URL_ZIP)).arrayBuffer());
const sum = createHash("sha256").update(bytes).digest("hex");
if (sum !== SHA256) throw new Error(`unexpected checksum ${sum}`);
const zip = path.join(work, "a.zip");
writeFileSync(zip, bytes);
const run = (cmd, args, env = {}) => execFileSync(cmd, args, { cwd: here, stdio: "inherit", env: { ...process.env, ...env } });
if (process.platform === "linux") run("unzip", ["-q", zip, "-d", path.join(work, "src")]);
else run(process.platform === "win32" ? "C:\\Windows\\System32\\tar.exe" : "tar", ["-xf", zip, "-C", path.join(work, "src")]);

const [src, lib] = [path.join(work, "src"), path.join(work, "lib")];
run("cargo", ["run", "-q", "--release", "--locked", "--manifest-path", "native/Cargo.toml", "--", src, lib]);
run("cargo", ["run", "-q", "--release", "--locked", "--no-default-features", "--features", "cipher", "--", path.join(work, "cases")], {
  SQLITE3_LIB_DIR: lib, SQLITE3_INCLUDE_DIR: src, SQLITE3_STATIC: "1", CARGO_TARGET_DIR: path.join(here, "target/cipher")
});
