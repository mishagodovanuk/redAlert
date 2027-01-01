# 0003. Protect cases with SQLite3 Multiple Ciphers, not SQLCipher

- **Status:** accepted and built on Windows. Linux and macOS wait for the first CI run
- **Date:** 2026-12-29

## Why a decision is needed

A case can hold sensitive research, so M2 offers a password per case. Search must keep working and the app must still be easy to build.

## Decision

Use SQLite3 Multiple Ciphers (MIT) through `rusqlite` when a case has a password. M1 uses ordinary bundled SQLite and keeps opening a case behind the store crate, so the change stays in one place.

**As built in M2:** every database uses this one SQLite, with or without a password. `crates/sqlite` compiles it from the crate `sqlite3mc-src`, which is pinned to one version. Keys and cipher are in [0019](0019-a-password-protects-the-case-and-its-backups.md).

## Options considered

- **SQLCipher:** the best known. On Windows it needs OpenSSL built from source, which needs a full Perl. The build failed with the Perl that comes with Git. Every contributor would face this.
- **SQLite3 Multiple Ciphers:** one C file, no OpenSSL. Chosen.
- **Encrypting single fields:** breaks search and leaves the structure readable.
- **No password, only disk encryption:** the fallback if Linux or macOS fails.

## Evidence

`experiments/case-file`, 10,000 entities and 20,000 links, one run on Windows:

| | Plain | With password |
|---|---|---|
| Write everything | 282 ms | 385 ms |
| Open | 3 ms | 47 ms |
| Read the whole graph | 13 ms | 16 ms |
| One search | about 0.05 ms | about 0.05 ms |

Also checked: a wrong or missing password is refused, the content cannot be read in the file or its backup, a second program can read during a write, and Ukrainian search works in both.

## Consequences

- Building needs only a C compiler. The source is pinned by version and checksum.
- **The crate is made by one person, not by the project itself.** Its C file and headers of version 208.0.0 were compared with the official release 2.8.0 and are identical (SHA-256 of the C file: `c4da88e0004855f7c081dd59c2fbbed4bfa8feadb4363339e5b6c58b78dbac19`). Repeat this before moving to another version.
- **This SQLite is a little older** than the one `rusqlite` brings: 3.54.1 instead of 3.55.0. New fixes reach us only with a release of SQLite3 Multiple Ciphers.
- We depend on a smaller project than SQLCipher and must follow its releases for SQLite security fixes ourselves.
- `rusqlite` has no ready option for it, so we have a small build step of our own.
- Temporary data must stay in memory (`temp_store=MEMORY`), or it could reach the disk unprotected.
- A lost password cannot be recovered. The app says so first.
- We have not reviewed the encryption itself.
