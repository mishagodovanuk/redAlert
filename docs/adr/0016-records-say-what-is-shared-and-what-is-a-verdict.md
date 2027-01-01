# 0016. A record says what is shown to others and what is a verdict

- **Status:** accepted
- **Date:** 2026-12-30

## Why a decision is needed

Some sources publish what they are asked about. Looking up a domain there can warn its owner. "Passive" does not cover this, because the target itself is not contacted. Until now only the notes of the source said so.

Scores such as "12 programs call it malicious" were listed among plain facts such as the registrar. They are opinions, they get old, and two sources never mean the same by a number.

The app also could not tell where to get a key, or whether a key works. All of this has to work for sources of the user as well, and no provider may be named in the code.

## Decision

Four fields in the source record, editable like every other:

- **`shares`**: the types whose values others can see after a lookup. The app marks such a source in the menu, leaves it out of "all of them", and asks before the lookup.
- **`mapping[].verdict`**: this property is the judgement of the source. The mark is **saved with the claim in the case** (version 3 of the case file), so it does not depend on the library. The app shows the last verdict of each source by itself, with its date. **There is no combined score.** A look without a result is listed too, with the note that it does not mean "safe".
- **`auth.sign_up`**: the page where people get a key. The app shows the address and asks before opening it.
- **`auth.sample`**: a harmless value to try a key with. A type in `shares` is refused here.

**A stand-in never tells more people than the first source.** If a source is down and its replacement is active or shares the value, the replacement is not asked, because the user agreed only to the first one.

## Options considered

- **A third kind of contact, next to passive and active:** simpler, but one source can share domains and not file hashes.
- **A fixed list of property names that count as verdicts:** no change to the case file, but sources of the user would be second class.
- **Reading the mark from the library when showing a case:** wrong as soon as the source is edited or deleted, or the case is opened elsewhere.

## Evidence

`a_verdict_is_marked_and_the_last_look_of_each_source_is_known`, `a_step_of_an_older_case_can_still_be_taken` and `a_stand_in_never_tells_more_people_than_the_source_would` in `crates/store`; the steps about keys, warnings and verdicts in `tools/check-desktop.mjs`.

## Consequences

- Older cases are backed up and upgraded when they are opened. An older version of the app then refuses them. Scores saved before this stay among the facts until they are looked up again.
- The warning is only as good as the record. For a source that shares silently, nothing warns.
- A link can not be a verdict yet, such as "identified as Emotet". It is shown under the links.
