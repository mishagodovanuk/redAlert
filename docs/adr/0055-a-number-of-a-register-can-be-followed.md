# 0055. A number of a register can be followed

- **Status:** accepted
- **Date:** 2027-01-02

## Why a decision is needed

Registers know each other's numbers: Wikidata often holds the LEI and the British company number. The app showed them as text. To continue in the other register, the user had to search by name and pick from a list, although the exact number was on the screen. A company joined from two registers was looked up only by the number of the entry shown.

## Decision

- **A property named like a register holds a number of that register.** A source that looks up `lei` can use every `lei` that another source, a table, a script or the user stated. Nothing else has to be set, and no register is named in the code.
- **A company's own numbers come first:** the one it is identified by, and those of all entries joined with it. Each is asked once. What is found stays with the entry whose number was used, so separating them separates the findings.
- **Stated numbers are used only if there is no own number of that register,** and only for companies. If several are stated, they can mean different companies, so the user picks one. The lookup never does.
- **Findings are never surer than the number.** A number that is only "possible" gives results that are at most "possible". The evidence names the number and who stated it.
- **A source can say what its numbers look like** (`input.numbers`, a pattern for each register). A number of another form is never sent, and the user is told.
- **The app joins nothing.** If the register answers with an entry of its own, it is the looked-up company when it has the number that was asked for. Entries with a shared number are suggested as the same.
- **Case files get format 9 and exports format 5,** because a lookup now keeps the number it used.

## Options considered

- **Mark each rule of a source as "this is a number":** a second way to say the same, and facts entered by hand or read from a table could not be used.
- **Add the company of the other register as a second entry:** every step would leave a double that the user has to join.
- **Ask for all stated numbers:** a wrong one would mix a stranger into the company.

## Consequences

- Searching by name stays possible for companies without a number. Such a source is still in the menu. If a number is known, the menu shows it.
- Numbers of people are not followed, only their own one.
- Facts named `uk_number` and `sec_number` in older cases are not followed. Looking the company up again states them under the new names.
- Comparing two lookups compares only those made with the same number.
- Scripts are given the company's own number, as before.
