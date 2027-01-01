# 0014. Default sources are updated with signed packs, compared field by field

- **Status:** accepted
- **Date:** 2026-12-29

## Why a decision is needed

Default sources change: addresses move, limits differ, new ones appear. A false update could send lookups, or an approved key's requests, to a stranger. A true one must not undo the user's own edits, and nothing in the library may treat a default differently from the user's own source.

## Decision

- A pack is one text file. The first line is an Ed25519 signature, the rest is JSON with a number, a day and all records as YAML. Nothing after the first line is parsed before the signature is right. The signed text starts with a fixed phrase, so a signature made for something else never fits.
- The public keys and the download address are in `sources/updates.json` and built into the app. The private key belongs to the person who runs the project, outside the repository, and is protected by a password. `tools/pack.mjs` makes the key and the packs.
- A pack with a lower number than the newest known one is refused. The accepted pack is kept in the library and its signature is checked again on every use.
- The library remembers each default as it was handed out. An update compares three versions: handed out, now, and new. If the user changed nothing, the whole record is offered. If the user edited the source, only single fields are offered. Deleted defaults are not offered.
- Nothing is taken without a choice. New addresses are marked. A key still goes only to addresses that were approved for it ([0008](0008-the-engine-decides-where-keys-go.md)).
- Defaults are handed out without asking only to a new library. Later ones are offered as updates.

## Options considered

- **Trust HTTPS and the hosting site:** whoever takes over the account can change the sources of everyone.
- **Sign each record:** an attacker could mix old and new records, and one number would no longer order them.
- **Merge inside lists and mappings:** can create a source that nobody wrote or tested. Whole fields are easier to judge.
- **A new library for signatures:** not needed, `aws-lc-rs` is already in the app for TLS.

## Evidence

`apps/cli/tests/updates.rs`: changed text, wrong key, older pack, unsafe redirects, edited, deleted and disabled sources, and choices that are refused as a whole. It also reads a pack signed by the tool. `tools/check-desktop.mjs` shows, chooses and takes updates in the real window.

## Consequences

- **No key exists yet.** Until one is made and its public part is built into an app, that app accepts no pack at all.
- If the key is lost, apps that are already installed cannot take further packs until they are updated. If it is stolen, a new app version must drop it. Two public keys can be trusted at once to change over.
- A person must raise `number` and `made` for each pack.
- When scripts arrive (M6), a pack must refuse them or deliver them switched off.
