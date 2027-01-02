# 0056. Requests are also counted for the key

- **Status:** accepted
- **Date:** 2027-01-02

## Why a decision is needed

Providers count requests for a key, not for the name of a source. The app counted them for each source alone. With two sources on one key, or a copy of a source, it showed more requests left than there were, and a large lookup ran into refusals. Nothing in the app said that the two share a limit.

## Decision

- **Every request is counted twice:** for the source and for the key it was sent with. The library keeps only when it happened, never what was looked up.
- **Each source keeps its own limits.** With a key, they are checked against all requests of that key. If sources with one key have different limits, each obeys its own, and the question before a lookup uses the strictest for all of them together.
- **Taking a request is one step.** Two lookups at the same moment cannot both take the last one.
- **A pause belongs to the key too.** If the provider answers one source with "too many requests", the others with this key wait as well.
- **Counting together is a setting of the key,** on at first. It can be turned off for providers that count for each service. Both counts always go on, so a change works at once in both directions.
- **The count follows the key.** A source that gets another key continues with the count of that key. Deleting a source keeps the count, deleting the key removes it.
- **A source without a stored key counts alone,** as before.
- **The app says who shares:** the question before a lookup and the limits of a source name the other sources that are switched on.
- **The library gets version 11.** Requests and pauses it already has are counted for the key each source uses now.

## Options considered

- **One limit at the key instead of at the source:** the user would have to enter it again, and packs could not deliver it, because keys are never in a pack.
- **Add up the counts of all sources with this key:** wrong after a source is deleted or gets another key.
- **Always count together, without a setting:** wrong for providers with separate limits for each service.

## Evidence

`apps/cli/tests/sources/keys.rs`; `requests_of_a_key_survive_a_migration_and_the_source` in `crates/library`; `quota.test.ts` in `packages/ui`; the step about sources that share a key in `tools/check-desktop.mjs`.

## Consequences

- **The count is that of this computer.** What the key is used for elsewhere is not known.
- Two keys of one account are counted apart, although the provider may count them together.
- Putting a new secret into a stored key keeps its count. For a key of another account, add a new one.
