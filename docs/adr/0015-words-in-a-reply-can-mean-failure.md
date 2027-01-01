# 0015. Words in a reply can mean that a lookup failed

- **Status:** accepted
- **Date:** 2026-12-30

## Why a decision is needed

Some sources answer every question with status 200 and put what went wrong into the reply: `{"query_status": "user_blacklisted"}`. The app only looked at the status. Such a reply has no rows, so it would have been shown as "nothing found". For a threat database that reads as "not known to be bad", which is the worst mistake this app can make.

The same sources need one field for an MD5 hash and another for a SHA-256 hash, which a record could not express either.

## Decision

Two general additions to the source record, editable like every other field:

- **`response.says`** is a list of rules: a JSONPath, a pattern, and what it means (`answer`, `nothing_found`, `bad_key`, `rate_limited`, `unavailable`, `refused`). The first rule that fits decides. **If the list is there and no rule fits, the reply is unusable**, so a new error word of a source shows as "could not check".
- **`requests[].pattern`** leaves a request out when the value does not fit. If that leaves nobody to ask, the outcome is "could not check: the source does not accept this value", not "nothing found".

The words are read before a reply is kept, so a refusal is never used again as an answer. A word that means "wrong key" counts as a refusal when no key was sent.

## Options considered

- **Only a rule for "nothing found", everything else is an answer:** shorter, but an unknown error word would again look like an empty result.
- **Conditions inside the mapping rules:** they decide what a result is, not whether there was an answer, and would have to be repeated in every rule.
- **Two sources, one for each kind of hash:** no new field, but twice the entries for the user to understand and keep up to date.

## Evidence

`words_of_a_reply_can_mean_that_something_went_wrong` and `saved_replies_become_the_right_results` in `apps/cli/tests/sources.rs`; the step "what the words of a reply mean can be edited" in `tools/check-desktop.mjs`.

## Consequences

- A record for such a source needs a few more lines. Without them it behaves as before.
- With rules, a reply is read twice: once for its words, once for its results.
- An older version of the app refuses a record with these fields instead of ignoring them.
