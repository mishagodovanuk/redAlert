# 0048. What is left out of a report never reaches the page

- **Status:** accepted
- **Date:** 2027-01-01

## Why a decision is needed

A report leaves the computer and cannot be called back. It should show what each conclusion rests on. But evidence is full of names, addresses and screenshots of people who have nothing to do with the question. Hiding them with a style, or removing them in the window just before saving, leaves them in the file sooner or later.

## Decision

**The engine makes the report, and the window only draws it.** `report.build` answers with exactly what a reader may see. What was left out is not in that answer, so neither the preview nor the file can show it. The preview is drawn by the same code as the file.

**Leaving something out works on the whole report.** An entity that is left out becomes "Person 1 (name left out)". Its details go, screenshots of pages about it go, and it is not on the map. Its name is then looked for in every other text, also in addresses of pages, in the user's own words, and with Ukrainian word endings. `■■■` stands where it was, so the reader sees that something is missing. The report says how much was left out.

**The app suggests and the user decides.** It marks what may be personal, and what still could point to somebody who was left out, such as a username made from the name. One button leaves out all of it. Nothing is left out without the user.

**Screenshots are added one by one.** Nobody takes a name out of a picture, so none is added by itself.

**How likely and how well supported are two questions.** The user picks one of seven words, each with a fixed range of percent, and separately rates the evidence. The ranges are printed in the report. A conclusion without evidence is marked, and so is one that rests only on entries by hand, imported data or failed lookups.

**Everything that was looked up is listed,** as found, nothing found or could not check, with the time. The user cannot take single lookups off this list, only hide whom they were about.

**The file is one HTML page that can do nothing.** It holds no script, its rules forbid loading anything, and every value is escaped. Addresses in it are text and not links, so that no reader visits the page of a suspect by accident. It carries the SHA-256 of replies and saved pages.

**The draft is part of the case** and goes along in an export with notes (format 3). It is not part of undo.

## Options considered

- **PDF made by us:** a large new dependency for what every browser can do. The page has rules for printing instead.
- **Hide with a style, or black boxes over the text:** the text stays in the file. This is how names have leaked before.
- **Only remove the entity, not its name elsewhere:** the name is then still in titles of pages, in notes and in addresses.
- **Let the app write the conclusions:** it does not know what the findings mean.

## How we know it works

- `crates/engine/src/blackout.rs` has tests with random texts: what was left out is never in the result.
- `crates/store/tests/reports.rs` builds whole reports and looks for the names in everything that comes out.
- `tools/check-desktop.mjs` takes a page from the browser, cites it, leaves out a person and searches the saved file for the name.

## What follows from it

- The app does not know whom the user mentions in their own text but has not entered in the case. It says so.
- A nickname, another spelling, or the sum of harmless details can still tell who is meant. This is a help and no guarantee.
- A short or common name can make words black that mean something else. The app names the places, so that the user can rewrite the sentence.
- The hash of a reply lets whoever has the same reply recognise it.
- The HTML file is not protected. Anyone who gets it can read and change it.
