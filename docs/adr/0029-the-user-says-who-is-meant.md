# 0029. The user says who is meant before anything is saved

- **Status:** accepted
- **Date:** 2026-12-30

## Why a decision is needed

Company and people registers answer a name with a list, and many entries on it have nothing to do with the one the user means. Adding the whole list fills the case with strangers. Adding the first one accuses the wrong company. Registers also give each company a number, but a number means something only in its own register.

## Decision

**Searching by name**
- A request of a source can be marked `choose`: it searches by name. Any source can use it, default or not.
- A normal lookup never runs such a request. If only a name is known, it stops before asking anybody and says "Choose one first". Recipes and lookups of several entities do the same.
- For one entity the app shows the candidates with everything the source says about them. Nothing is in the case until the user picks.
- "This is the one" joins the picked entry with the name and looks it up at once. "Add separately" keeps one or several without joining them. "None of these" is kept as a lookup that found nothing.
- Picking is one step to undo. The reply is kept as evidence, but only statements about the picked ones are read from it.

**Numbers**
- A request can name its `register`. It then runs only for companies and people whose number is from that register, and `{{input.number}}` can be used only in such a request. A British company number is never sent to another register, where it could belong to somebody else.

## Options considered

- **Add all candidates and let the user delete the rest:** most of them are strangers, and what is deleted stays in the file until the case is deleted.
- **Pick the best match automatically:** the same name is not the same company. The app never joins by name.
- **A separate kind of source for registers:** a second editor for the same requests and mapping.
- **Keep unpicked candidates as "possible":** they would still show up in searches, exports and reports.

## Evidence

One test in `apps/cli/tests/sources.rs` covers searching, picking, joining, refusing wrong picks, and undoing. `crates/engine/src/candidates.rs` tests that only what belongs to the picked ones is kept. One step in `tools/check-desktop.mjs` does it in the window against a made-up register. The first source, GLEIF, was tried once for real, only on the register's own company.

## Consequences

- The whole reply is evidence, so the names of unpicked companies are in the case file as part of it. They are not entities and are not found by the search.
- Only the last list can be picked from. Closing the case forgets it.
- A company joined from two registers was looked up only by the number of the entry that is shown. Since [0055](0055-a-number-of-a-register-can-be-followed.md) the numbers of all parts are used.
- Existing sources that used `{{input.number}}` have to name the register. The editor points at the field.
