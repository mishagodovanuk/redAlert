# 0008. The engine decides where keys and requests may go

- **Status:** accepted
- **Date:** 2026-12-29

## Why a decision is needed

Every address in a source can be edited, and sources can come from strangers. A changed address must not carry a key away or reach into the local network.

## Decision

- A key is stored in the system keychain and belongs to a **credential** with a list of approved addresses (scheme, host and port). A source only names the credential.
- A runner asks the engine for the key again for every address, also after each redirect. Without approval it gets none. A redirect that carries the key inside its own address is refused.
- Keys go only over HTTPS, or to a plain address on this computer.
- Replies are searched for the key in all its usual forms before anything else sees them, and it is replaced by `***`.
- The network adapter never follows a redirect itself. It connects only to the address it has checked, and refuses local ones unless the user approved exactly that address for that source.
- Without a working keychain, keys are kept until the program ends, and the app says so. `OSINT_KEYS=session` asks for this.

## Options considered

- **An encrypted file for keys:** works everywhere, but needs a password of its own or stores its key beside it.
- **Checking addresses only when a source is saved:** misses redirects, names that change where they lead, and files edited by hand.
- **One approval for all local addresses:** simpler, but one careless click would open the router to every source.

## Evidence

`apps/cli/tests/sources.rs` searches every file for a key that a source sent back. `crates/platform/tests/web.rs` tries eleven ways to write a local address against a real server. The review of this change found that a redirect could copy a key from the address of an approved host. That is fixed and has a test.

## Consequences

- Blacking out can damage a reply that happens to contain the key as ordinary text. Keys shorter than 8 characters are refused for this reason.
- A key that a source returns in a changed form, such as reversed, is not recognised.
- The way requests leave this computer is decided in [0009](0009-one-route-for-every-request.md).
