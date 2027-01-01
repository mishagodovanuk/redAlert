# OSINT Graph

A free, open-source desktop app for investigations with public data. Start from a domain, company, username or file hash, look it up in many sources and build a graph in which every link shows where it came from. "OSINT Graph" is a working name.

**Status: pre-alpha, no downloads yet.** Developed and tested on Windows; Linux and macOS are untested. Known gaps are in [docs/gaps.md](docs/gaps.md).

- Graph, table, map and timeline of the same case, with the evidence behind every entity and link
- Domains, IP addresses, URLs, file hashes, companies, sanctions lists, usernames, email addresses and phone numbers
- Recipes, insights, connection finder, ownership view, captures and reports
- Import and export: CSV, JSON, GraphML, PNG, graphs from Maltego
- Your own sources: edit any record, paste a cURL command, or run a script

Principles:
- Fully open source, including every lookup.
- Local: no account and no server of ours. Lookups go straight from your computer to the source.
- Built on sources you can edit in every field, without code. Yours are equal to the defaults.
- In English and Ukrainian from the first version.

## Install it

There is no public download yet. To build the installer yourself, see "Make the installers" below.

- It installs for you only and needs no administrator. **It is not signed**, so Windows may warn that it does not know the app.
- It needs WebView2, which Windows 11 has. If it is missing, the installer downloads it from Microsoft.
- **Removing the app keeps your cases and keys.** If you tick the box to delete the application data, all sources, recipes and rules you made or changed are deleted too. Export the sources first; recipes and rules cannot be exported yet.

## Build it

You need [Rust](https://rustup.rs), Node 26 and pnpm 12, a C compiler (SQLite is built from source), plus the [system packages for Tauri](https://v2.tauri.app/start/prerequisites/). Rust picks its exact version from `rust-toolchain.toml`.

```sh
pnpm install
pnpm tauri dev                               # the desktop app
cargo run -p osint-cli -- '{"op":"app.info"}'   # the same engine without a window
```

## Try the app

1. To look around first, press "Open the sample case". Everything in it is made up. "Help" has a short guide.
2. Name a case of your own and enter a starting point, such as `example.com`.
3. Right-click the node and choose a source. **This goes out to the internet.**
4. Select a result. "Evidence" shows who said it, when, and the reply it came from.
5. Sources under "Open a page" open in your browser. Come back and press "Add result" to keep what you read there. The star beside a source puts it at the top of the menu.
6. Open "Sources" to change any source or to make your own, and test it before you save.
7. Press "Report" to write down what you conclude, attach the evidence, leave out people who do not matter for it, and save it all as one HTML file.

`Ctrl K` finds any entity, source or action. The language, the theme and a proxy are in "Settings". Cases are kept in `Documents/OSINT Graph`.

A case can have a password, which encrypts its file and its backups. **A lost password cannot be recovered.** Without one, anybody who can open the file can read it, so turn on disk encryption. What a password does not cover is in [ADR 0019](docs/adr/0019-a-password-protects-the-case-and-its-backups.md).

"Export" saves a case as JSON, its entities, links or facts as CSV, the open graph as GraphML for programs such as Gephi, or a picture of it as PNG. "Import" adds a CSV table to the open case, after a preview. A case saved as JSON comes back from the start screen as a new case. **Exported files are not encrypted** ([ADR 0020](docs/adr/0020-json-is-a-whole-case-csv-is-a-table.md)).

## Try the command line

[first-case.jsonl](apps/cli/first-case.jsonl) holds one operation per line. In Command Prompt, or any Linux or macOS shell:

```sh
cargo run -q -p osint-cli -- --cases target/try < apps/cli/first-case.jsonl
```

Each line gets one answer. The case is kept in `target/try`; use another folder to run it again. Every operation is described in [crates/api/src/lib.rs](crates/api/src/lib.rs).

In Windows PowerShell 5, use `cmd /c` for the line above, and write the quotes as `'{\"op\":\"app.info\"}'`.

## Try a real lookup

[first-lookup.jsonl](apps/cli/first-lookup.jsonl) asks DNS, RDAP and crt.sh about `example.com`. **It goes out to the internet.**

```sh
cargo run -q -p osint-cli -- --cases target/lookup < apps/cli/first-lookup.jsonl
```

crt.sh is often slow, so this can take a few minutes. If it is down, Cert Spotter answers instead and the result says so. What each source allows is in [docs/sources.md](docs/sources.md).

Keys go into the keychain of your system. Set `OSINT_KEYS=session` to keep them only until the program ends. Send `credential.add`, and every operation with the password of a case, from a file or a pipe, not as an argument: other programs on the computer can see arguments, and your shell remembers them.

The proxy of your system is ignored. Set one in the settings of the app, or with `network.set`. If it stops working, requests stop too and never go out directly.

## Check it

```sh
pnpm build                                   # first: the desktop crate needs the built UI
cargo fmt --all --check
cargo clippy --workspace --all-targets --all-features
cargo test --workspace --all-features        # also regenerates the TypeScript types
cargo deny check
pnpm typecheck && pnpm lint && pnpm test
pnpm check:rules                             # crate boundaries, no provider names in Rust, licence list up to date
pnpm check:scripts                           # the Python helper, its examples and the schema of the messages
pnpm check:desktop                           # uses the real window like a person would, Windows only; leave the questions it opens alone
pnpm check:addon                             # the browser add-on in the installed Chrome and Edge, with an empty profile
pnpm check:desktop --load                    # also measures a case with 10,000 entities
pnpm check:live                              # asks the real sources about names made for testing; run it rarely
node tools/check-live.mjs shots "DNS,RDAP"    # the same for some sources only, with pictures in the folder shots
```

After changing code that reads data from outside, also feed it random and broken input. This needs nightly Rust, and only for this:

```sh
rustup toolchain install nightly --profile minimal
cargo install cargo-fuzz --locked
pnpm fuzz                                    # one minute, or: pnpm fuzz 600
```

An input that breaks something is kept in `fuzz/artifacts`. Turn it into a normal test with the fix.

To let a program of your own add results, see [Write a source in Python](docs/scripts-python.md), or [docs/scripts.md](docs/scripts.md) for other languages.

To see what changed in the directory that most link sources come from ([details](docs/sources.md#osint-framework)):

```sh
node tools/import-osint-framework.mjs        # shows the changes, --write saves them
node tools/import-sherlock.mjs               # the same for the sites that can check a username
```

To renew the numbering plans for phone numbers, download the file named in [the notes](docs/sources.md#phone-numbers-and-gravatar-profiles):

```sh
node tools/make-phones.mjs <file> <version>  # writes crates/kinds/data/phones.json and fixtures/phones.json
```

The photos and documents that the reader of files is tested with are made up, too. This writes them again:

```sh
node tools/make-files.mjs                    # writes fixtures/files and fixtures/graphs
```

To see whether the username checks that are switched on from the start still work ([last result](docs/sources.md#sherlock)). It asks each site about one account of a project and about a name that nobody has, about 85 requests in total:

```sh
node tools/check-sites.mjs --count           # asks nobody
node tools/check-sites.mjs                   # writes target/sites.json
node tools/check-sites.mjs "GitHub,Trello"   # only these sites
```

To ask every linked page once whether it still exists ([last result](docs/link-check.md)). **It contacts about 650 sites**, so run it rarely:

```sh
node tools/check-links.mjs --count           # asks nobody
node tools/check-links.mjs                   # writes target/links.json
```

To offer newer default sources to installed apps ([how it works](docs/adr/0014-signed-packs-compared-field-by-field.md)). Run both in a terminal, they ask for a password:

```sh
node tools/pack.mjs key ../osint-signing.pem                    # once; keep the file secret and make a copy
node tools/pack.mjs make ../osint-signing.pem ../newest.pack    # after raising "number" and "made" in sources/updates.json
```

## Make the installers

```sh
pnpm release
```

It builds the installers for the system it runs on: NSIS on Windows, deb and AppImage on Linux, dmg on macOS. They are in `target/installer/out` with their SHA-256 checksums, and nothing is published. The first run downloads the packaging tools. Linux also needs `patchelf`, `file` and `xdg-utils`.

A pushed tag such as `v0.1.0-alpha.1` builds all of them on GitHub and makes a draft release.

The version is in `Cargo.toml`. Two files that the app shows are made by scripts. After changing what the app is built with, or the format of cases, make them again:

```sh
node tools/notices.mjs                       # licences of everything in the app
node tools/sample-case.mjs                   # the sample case in both languages
```

Why it is done this way is in [ADR 0022](docs/adr/0022-the-alpha-is-an-unsigned-installer-for-one-user.md) and [ADR 0049](docs/adr/0049-installers-are-built-on-github-from-a-tag.md).

## Find your way

| Folder | Holds |
|---|---|
| `crates/` | The engine and its adapters |
| `addon/` | The add-on for Chrome and Edge |
| `apps/` | Shells: desktop and command line |
| `sources/` | The default sources, as data |
| `recipes/` | The default recipes, chains of lookups, as data |
| `rules/` | The default rules that say what is worth checking, as data |
| `fixtures/` | Made-up replies and files for tests |
| `packages/` | The TypeScript client and the React UI |
| `docs/` | [Decisions](docs/adr/README.md), [terms of the sources](docs/sources.md), [threat model](docs/threat-model.md), [related projects](docs/references.md), [known gaps](docs/gaps.md) |
| `fuzz/` | Random input for the parsers |
| `experiments/` | Throwaway trials behind the decisions |

## Responsible use

Use it only with public data and for lawful purposes. A result is a lead, not proof, especially when it is about a person.

## Licence

[Apache-2.0](LICENSE)
