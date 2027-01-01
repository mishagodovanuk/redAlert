# 0039. Two accounts are never merged, they can have one owner

- **Status:** accepted
- **Date:** 2026-12-31

## Why a decision is needed

A username search ends with many accounts, and the question is which of them belong to one person. A wrong answer ties a stranger to a case. The plan sets three levels: the same username is only "possible", profiles that point to each other are "likely", and only the user can say "confirmed". It also wants a warning for names such as `mike`.

## Decision

- **Accounts are not merged.** An account at one site is another thing than an account at another site, and an owner can change. A yes from the user adds the link "same owner as", confirmed by the user, and can be undone.
- **There are three reasons for a suggestion:** each profile lists the other, a server saw a link in both directions, or both have such a checked link with the same page. The app says "likely" at most, and less if one of the links is itself less sure.
- **The same username is no reason.** Neither is a profile that lists another one without an answer, because anybody can write a stranger's address there. Both can still be seen on the graph.
- **Suggestions stand under "Who may be the same?"** and on the account itself. "Not the same owner" is kept in the case like any other pair that the user told apart ([0033](0033-the-app-suggests-and-the-user-merges.md)). What many use is left out.
- **A warning for common usernames** stands on the username, and in the question before a lookup if the app asks one. It appears for fewer than five letters and digits, for first and family names, also with an initial or a year, and for words that many choose. It changes no confidence, because a hit for a username is only "possible" anyway.
- **The list of common names was written by hand** (`crates/engine/src/names/usernames.txt`). So there is no licence to follow, and nobody is asked.

## Options considered

- **Raise the confidence of the links by itself:** the graph would then claim something that no source said.
- **Suggest accounts with the same username:** a search on 28 sites could give 378 pairs that say nothing new.
- **Compare names, texts and pictures of profiles:** copies are how false accounts look real. Pictures are not loaded at all.
- **Count how many sites know a username:** it would need many more requests, and people who use one name everywhere would look common.

## How we know it works

Tests with the rules above are in `crates/store/tests/same.rs`, those for usernames in `crates/engine/src/names/usernames.rs`, also with random input. `tools/check-desktop.mjs` goes through both in the window, in English and Ukrainian.

## Consequences

- Friends, or a person and their company, also list each other. The app says so beside the suggestion.
- A name that is not on the list gets no warning, which does not make it rare. The list has few names from outside Europe and none in other scripts.
- The suggestion depends on profiles having been looked up on both sides.
