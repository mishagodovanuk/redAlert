# 0054. A date is only as exact as it is known

- **Status:** accepted
- **Date:** 2027-01-02

## Why a decision is needed

Registers, lists and people often know only the month or year. Such dates were not read at all, so they were missing in the timeline and the rules. Turning `2019` into 1 January 2019 would show a day that nobody stated.

## Decision

- **A date is a day, a month or a year.** An end of a period is kept as the widest range it can mean, together with how exactly it is known: a start in 2019 from the first moment of the year, an end in 2019 to the last. It is shown, exported and reported as `2019`, never as a day.
- **Read are** `2019`, `2019-03`, `03/2019`, `March 2019` and the Ukrainian month names. A year alone counts only where a date is expected: in the fields and columns for dates, and in properties that are known to be dates. Elsewhere it can be a port.
- **`03/04/2019` is refused with the reason,** because it means two different days. So are days and months that do not exist.
- **Showing asks "may it be?", concluding asks "must it be?"** The time filter keeps whatever may belong to the chosen time. A rule about days apart fires only if it holds for every possible day. A connection whose steps only may overlap says "perhaps". Birth dates `1971` and `1971-03-12` fit, which proves nothing.
- **In the timeline** an event of an unknown day is drawn pale in every bar it may belong to. Ends of a period that are known only to the month or year fade out.
- **Case files get format 8 and exports format 4.** Dates of older cases stay exact days. Nothing is rewritten.

## Options considered

- **Keep the text and read it when needed:** every filter in the database would have to read texts.
- **Keep the middle of the range:** it is a day that nobody stated, and comparing would need the range anyway.
- **Guess the order of day and month from the language of the app:** a wrong guess looks like evidence.

## Consequences

- Older versions of the app refuse these cases and exports and say why.
- Periods from sources that hand over the first or last day of a year as if it were known still look exact. The record of such a source has to ask for the precision, as the one for Wikidata now does.
- A decade or "about 2019" is not read.
