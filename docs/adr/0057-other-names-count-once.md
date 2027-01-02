# 0057. Other names count once, and letters we cannot read are said

- **Status:** accepted
- **Date:** 2027-01-02
- **Adds to:** [0032](0032-a-name-on-a-list-is-only-a-possible-match.md)

## Why a decision is needed

Only the main name of a person was compared with a list, not a maiden name or a second spelling. Cyrillic was the only other script that could be compared with Latin. A name in Greek or Arabic letters ended with "nothing found", which looks like an all-clear.

## Decision

- **All names in the case are compared, and the best one counts.** These are the main name, the facts `name` and `other_name`, and the names of entries the user joined. Names never add up, and all limits of 0032 stay. At most 20 are compared, the surest first.
- **The reason names the one that fitted.** If the case has that name only as "possible", the match says so and loses five points.
- **Greek, Georgian and Armenian are turned into Latin** by fixed tables: ELOT 743 for Greek, the national system for Georgian, the spelling of passports for Armenian. The letters that Kazakh, Tajik and Azerbaijani add are covered, too. The tables are our own work, so nothing had to be licensed.
- **Arabic, Persian, Hebrew, Chinese, Japanese, Korean and other scripts are not turned into Latin.** They are compared only with the same letters.
- **The app says so.** If none of the sure names can be read, the lookup ends with "could not be compared in full" and counts as "could not check", or as "partly done" if something was found. The message asks for the Latin spelling as another name. With it the lookup is complete.

## Options considered

- **Arabic and Hebrew by their consonants,** because short vowels are not written: in our list of 77 groups of given names, 21 groups can no longer be told from another one without vowels, Hassan from Hussein among them. In 52 groups the spellings of one name fall apart. It would accuse the wrong people and still miss the right ones.
- **Chinese with a dictionary of sounds:** many names share one sound without its tone, and the order of names differs. The dictionary would be large, and its licence would have to be checked.
- **A service that transliterates:** would learn who is looked up.
- **Report every name that cannot be read,** also when another one can: people from Wikidata often have names in many scripts, so almost every lookup would end with a warning.

## Evidence

Measured with 17 invented people, each written in their own letters and as a list would write them. Of the 15 in Greek, Georgian and Armenian letters none could be found before, because no letter was shared. Now all 17 are found, within five points of the Latin spelling, and none of them matches another one. Tests: `crates/engine/src/names/tests.rs` and `apps/cli/tests/sources/lists.rs`.

Searching 36,000 names takes about 0.03 seconds for one name and 0.8 for twenty.

## Consequences

- More names mean more weak matches, each with its reason.
- Georgian and Armenian legal forms are known only in their short form.
- Georgian writes pairs of sounds with letters of their own that Latin does not tell apart, so a few different names look the same.
- A list that gives a name only in Arabic or Chinese letters is not found by its Latin spelling.
