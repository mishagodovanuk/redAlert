# 0050. The app names a newer version, but never installs it

- **Status:** accepted
- **Date:** 2027-01-01

## Why a decision is needed

Without any word from the app, people stay on old versions with known flaws. An app that updates itself, or asks by itself, runs code from the internet and tells a server when it is used.

## Decision

- **"Check for a newer version" in Help** asks the list of releases once. The app never asks on its own.
- **It shows only the version and the day.** The button beside it opens the page with all releases in the browser. Its address is part of the app and never comes from a reply.
- **Test versions are offered only to people who use one.**
- **Both addresses are in `sources/updates.json`,** next to the address of the source packs. No address of a host is in the Rust code.
- The request goes the same way as all others, so a proxy that fails stops it.

## Options considered

- **Updates that install themselves:** need a signing key that is at hand for each release, and a mistake reaches everybody. They can come later, with signed packages.
- **A signed file that names the newest version:** protects against a false "you have the newest", but needs the key for each release as well.
- **Ask once at each start:** tells the host when and where the app is used.

## Consequences

- Whoever controls the release page can hide a new version or name one that does not exist. They cannot make the app run or open anything else.
- The host learns the IP address and the version of the app, because every request names it.
