# 0038. Phone numbers are read on this computer, from the official numbering plans

- **Status:** accepted
- **Date:** 2026-12-31

## Why a decision is needed

The country and the kind of a phone number follow from the number itself, so nobody has to be asked about it. The rules for this come from Google's libphonenumber, the collection that most programs use. The question is how they get into the app, and how sure the answer is.

## Decision

- **A new kind of source, "Phone number".** It is a source record like any other, so its rules, texts and country can be edited. It sends nothing, so the app does not ask first and says that nobody learns about it.
- **The app carries the data, not the library.** `tools/make-phones.mjs` turns the official file (version 9.0.46, Apache-2.0) into `crates/kinds/data/phones.json`: 254 numbering plans, 126 KB. `crates/kinds/src/phone.rs` reads it.
- **It says how sure it is.** The country is confirmed if only one fits, likely if several share the number, and possible if the number had no country code and the source supplied it. The kind of number is likely at most, because numbers move between providers.
- **A number without a code is not guessed.** It ends with "this number has no country code", unless the user set a country in the source.
- **The number as written stays.** If it was written in another way, the full number becomes a second entity with the link "same number as".
- **For email there is one source, "Gravatar profile".** It sends a fingerprint of the address (SHA-256, a new step for values) and shows what the person made public. No source tests whether an address is registered somewhere, because that probes other people's accounts.
- **Gravatar has no value to try a key with.** It ignores a wrong key instead of refusing it, so "It works" would be untrue. The app says that the key cannot be tried, and the notes of the source say why.

## Options considered

- **The library `phonenumber`:** it drops zeros at the start when it looks for the kind, so Italian landlines come out as unknown. It also brings outdated dependencies.
- **The library `rlibphonenumber`:** young, changes very often, and contains unsafe code.
- **A web service:** it would learn every number.
- **Town and provider of a number:** the data is large, and people take numbers along. It would often be wrong.

## How we know it works

All 1,140 example numbers of the official data are read with the right kind, and with the right country among those that fit (`fixtures/phones.json`). Tests with random input make sure that no text can crash it. Made-up Gravatar replies are in `fixtures/gravatar`. Gravatar was asked for real on 31 December 2026: [result](../sources.md#phone-numbers-and-gravatar-profiles).

## Consequences

- Numbering plans change. Somebody has to run `tools/make-phones.mjs` with a newer file before a release.
- The app says nothing about who has a number, whether it is in use, or where the phone is.
- A Gravatar fingerprint is not anonymous: Gravatar recognises an address it already knows.
