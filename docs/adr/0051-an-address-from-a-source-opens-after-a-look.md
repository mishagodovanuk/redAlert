# 0051. An address from a source opens after a look

- **Status:** accepted
- **Date:** 2027-01-01

## Why a decision is needed

A match on a list of sanctions names its official entry, and the user has to read it before believing the match. Until now the app opened only the pages of a source, built from its record. An address from a reply is written by somebody else and can lead anywhere.

## Decision

- **A property with a web address gets "Open in browser"** if a source gave it in a lookup.
- **The app shows the full address first** and says that it came from the source.
- **The interface passes only the number of the claim.** The engine finds the address and refuses typed, imported and derived values, and all that do not start with `http://` or `https://`.

## Options considered

- **Open any address shown:** injected content could then put case data into an address and have it opened.
- **Only addresses on the site of the source:** lists often name entries elsewhere, such as the journal with the decision, so most would not open.
- **Copy only, as before:** safe, but people skip the step that matters most.

## Consequences

- A hostile source can still name a hostile page. The user sees the address and decides.
- Addresses the user typed are still copied by hand.
