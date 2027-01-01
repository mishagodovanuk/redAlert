// Builds the Windows installer with its SHA-256 checksum in target/installer/out. Doesn't publish anything.
//
// Usage: node tools/release.mjs
//
// The Tauri CLI downloads NSIS on the first run.
import { spawnSync } from "node:child_process";
import { createHash } from "node:crypto";
import { mkdirSync, readFileSync, readdirSync, rmSync, writeFileSync } from "node:fs";
import os from "node:os";
import path from "node:path";

const root = path.join(import.meta.dirname, "..");
const target = path.join(root, "target/installer");
const stop = (why) => { console.error(why); process.exit(1); };
if (process.platform !== "win32") stop("this builds the Windows installer, so it needs Windows");
const git = (...a) => spawnSync("git", a, { cwd: root, encoding: "utf8" }).stdout.trim();

if (spawnSync(process.execPath, [path.join(root, "tools/notices.mjs"), "--check"], { stdio: "inherit" }).status !== 0) stop("the licence notices are out of date");

const env = { ...process.env, CARGO_TARGET_DIR: target };
// Drop the test key and personal build flags.
for (const k of ["OSINT_CHECK_KEY", "RUSTFLAGS", "CL", "_CL_"]) delete env[k];
// Remap paths, otherwise local folder names end up in the binary.
const home = os.homedir();
env.CARGO_ENCODED_RUSTFLAGS = [`--remap-path-prefix=${home}=~`, `--remap-path-prefix=${root}=.`].join("\x1f");
// Same for C code (MSVC). Quoted because of spaces.
env.CC_SHELL_ESCAPED_FLAGS = "1";
env.CFLAGS = `'/d1trimfile:${home}\\'`;

const bundle = path.join(target, "release/bundle/nsis");
rmSync(bundle, { recursive: true, force: true });
const cli = path.join(root, "node_modules/@tauri-apps/cli/tauri.js");
if (spawnSync(process.execPath, [cli, "build"], { cwd: path.join(root, "apps/desktop"), stdio: "inherit", env }).status !== 0) stop("the build failed");

// Must not appear in a release binary.
const exe = readFileSync(path.join(target, "release/osint-desktop.exe"));
const holds = (text) => exe.includes(Buffer.from(text, "latin1")) || exe.includes(Buffer.from(text, "utf16le"));
if (holds("remote-debugging-port")) stop("the program can be driven from outside");
for (const h of [home, home.replaceAll("\\", "/")]) if (holds(h)) stop("the program names folders of this computer");
// Not available on a clean Windows.
if (/vcruntime140(_1)?\.dll/i.test(exe.toString("latin1"))) stop("the program needs the Visual C++ runtime");

const [name, more] = readdirSync(bundle).filter((f) => f.endsWith(".exe"));
if (!name || more) stop("expected exactly one installer");
const data = readFileSync(path.join(bundle, name));
// Download hosts replace spaces in file names, which breaks the checksum file.
const file = name.replaceAll(" ", "-");
const out = path.join(target, "out");
rmSync(out, { recursive: true, force: true });
mkdirSync(out, { recursive: true });
const sum = createHash("sha256").update(data).digest("hex");
writeFileSync(path.join(out, file), data);
writeFileSync(path.join(out, `${file}.sha256`), `${sum}  ${file}\n`);
console.log(`\n${path.join(out, file)}\n${(data.length / 1048576).toFixed(1)} MB, SHA-256 ${sum}`);
console.log(`made from ${git("rev-parse", "--short", "HEAD")}${git("status", "--porcelain") ? " WITH CHANGES THAT ARE NOT COMMITTED: do not publish this one" : ""}`);
