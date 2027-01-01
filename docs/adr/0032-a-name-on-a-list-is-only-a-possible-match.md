# 0032. A name on a list is only a possible match, and says why

- **Status:** accepted
- **Date:** 2026-12-30

## Why a decision is needed

Names are written in many ways: Олексій is Oleksii, Oleksiy or Alexey. Lists add aliases, swap first and last names and write "OOO" or "LLC". A strict comparison misses listed people. A loose one accuses people who only share a name, which does real harm.

## Decision

- **Compare words, not whole names.** Letters are brought to one form, Cyrillic becomes Latin, legal forms and patronymics count little, and each word is compared by spelling, by sound and by groups of given names that belong together. The order of words does not matter.
- **Rare words count more.** A word that many entries of the list have says little.
- **Limits that no spelling can get over.** The name of a person alone gives at most 92 percent, a common name 84, a single word 82, and nothing gives more than 99. Only the birth date or country in the case can lift a match further, and they can also push it down.
- **Always say why.** Each match keeps a line with the percentage, the reasons and both names. The app shows it in the language of the user.
- **The listed one is a separate entity,** linked with "possible match" and the confidence "possible". The app never merges the two. A note beside it says that this is not a compliance check.
- **The threshold is in the record** (`least`, 80 by default), so the user can change it for each list.

## Options considered

- **One general measure, such as Jaro-Winkler, on the whole name:** misses other spellings and swapped names, and finds short names everywhere.
- **A trained model:** better in some cases, but it cannot say why, and the app would grow a lot.
- **A verdict such as "sanctioned":** states as a fact what only a person can decide.

## Evidence

Tests in `crates/engine/src/names/tests.rs` and the made-up lists in `fixtures/lists/`. On the real lists we tried only invented and very common names, and looked only at the percentages. None got more than 89 percent for a person.

## Consequences

- Some listed people will be missed: names in Arabic, Chinese and other scripts are compared only as the list writes them in Latin or Cyrillic letters.
- Common names give several weak matches. The user has to compare birth dates and the official entry.
- How common a name is, is known only within the list, not in the world.
