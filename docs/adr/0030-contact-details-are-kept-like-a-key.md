# 0030. Contact details are kept like a key, and register numbers are written in one way

- **Status:** accepted
- **Date:** 2026-12-30

## Why a decision is needed

Some public services want no key but refuse everybody who does not give a name and an email address with each request. These are personal data of the user, so they must not end up in a record that is shared, in a case or in a log.

Registers also write numbers in different ways. Some leave out zeros in front, and some use ids in which `a` and `A` are different people. If two spellings of one number are taken for two companies, nothing joins. If two ids are taken for one, the wrong person is looked up.

## Decision

**Contact details**
- They are an ordinary credential, placed in the `User-Agent` header by the record. They get everything a key has: the keychain, approved addresses, removal from replies, and no place in exports.
- Until the user enters them, the source says that it needs a key and asks nobody. We ship no address, and the notes say what will be sent and to whom.

**Numbers**
- A record can change the number of a rule in the same ways as a value, for example fill it up with zeros.
- Numbers become capital letters, as before. If the name of a register ends in `_exact`, letters stay as they are.

**Names without a password**
- For basic sign-in, a key without a colon is sent as the name with an empty password.

## Options considered

- **A setting for contact details, sent to all sources:** it would tell every service who asks.
- **A field in the source:** it would be exported and shared with the source.
- **A mark for exact numbers on each rule:** two rules could disagree about one register, and then the same person exists twice. In the name of the register, they cannot.
- **Keep the letters of all numbers:** people and registers write the same LEI or company number in small and capital letters.

## Evidence

Tests: `a_key_can_be_a_name_without_a_password_or_contact_details` and the saved replies in `apps/cli/tests/sources.rs`, `a_source_can_name_the_user_in_place_of_the_app` in `crates/platform`, and exact numbers in `crates/model/tests/values.rs`. The service that needs contact details was not asked for real.

## Consequences

- The app calls contact details a key. The name of the credential and the notes explain it.
- A user who makes a source for a register with exact ids has to know the ending. The editor says so beside the field.
