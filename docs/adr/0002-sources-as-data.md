# 0002. Describe sources as data, without an expression language

- **Status:** accepted
- **Date:** 2026-12-29

## Why a decision is needed

Every source must be editable in every field, and defaults must equal user-made ones. That only works if a record can describe real, awkward sources without provider code.

## Decision

A source is a YAML record run by a generic runner for its kind. Values are picked with standard JSONPath (RFC 9535), including its filters, then changed by a short fixed list of functions such as `lowercase` and `split_lines`. There is no expression or scripting language in records. What does not fit uses the Script kind.

## Options considered

- **JSONPath plus fixed functions:** a public standard, cannot loop or reach the system. Chosen.
- **A small expression language:** more powerful, but more to learn, secure and keep compatible. Not needed so far.
- **jq or JavaScript in records:** a shared source would become a program.

## Evidence

`experiments/sources`, with no provider name in its Rust code:

| Source | Result |
|---|---|
| DNS | Works live |
| RDAP, including finding the right server and nested contacts | Works live; nested and hidden contacts checked on a saved reply |
| Certificate search (crt.sh) | Mapping works on a saved reply. **The live service answered 502 during the test** |
| Cert Spotter, added afterwards as a record only | Works live, no code changed |

## Consequences

- A record needs `server_lookup` (find the server from a public list) and `skip_matching` (leave out hidden contacts). Both are general, not made for one provider.
- The status code alone decides "nothing found", "bad key" or "too many requests". The runner must not need the body for that: one RDAP server closed the connection badly after a 404.
- JSONPath with filters is hard to write by hand. "Click a value to map it" (M2) matters more than we thought.
- Only four sources are proven. XML, CSV, HTML and page-by-page results are still open (M2).

We would reconsider if several useful sources need the Script kind for the same small reason. Then the kind gets one more function, for everyone.
