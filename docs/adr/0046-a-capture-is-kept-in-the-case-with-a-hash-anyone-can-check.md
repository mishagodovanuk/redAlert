# 0046. A capture is kept in the case, with a hash that anyone can check

- **Status:** accepted
- **Date:** 2026-12-31

## Why a decision is needed

Pages change and disappear. What a user saw has to stay, together with its address and time, and a later change of it has to show. Pictures are large, and what a page contains comes from outside.

## Decision

**A capture is a picture (PNG or JPEG), the text, or both, with the address, the title and the time.** It belongs to an entity. If it was saved together with a result from a page, the statements of that result lead to it.

**All of it is inside the case file.** The picture and the text go where the raw replies are, so the password, backups, undo and the export cover them without anything new. The file format is now version 7.

**The hash is made of a short text, the proof.** It names the address, the title, the time, how the capture was taken, and the SHA-256 and size of the picture and the text. The proof can be saved, so anyone can check the hash with any program that knows SHA-256. Its wording must never change: every hash given out depends on it.

**The capture is checked every time it is opened.** A part that is not what was saved is left out, and the app says that the capture was altered. An imported case keeps the hash as it was given, so a change on the way shows, too.

**What came from the page is only ever shown as a picture and as plain text.** Pictures are taken only as PNG or JPEG with at most 64 million points, because a small file can unpack to one that fills the memory. Hidden characters are removed from the text. The limits are 20 MB for a picture and 2 MB for a text.

**The app does not open the page itself.** The user pastes what they saw. The browser add-on will do that for them. A capture says which of the two it was, because an address that was typed proves less.

**The same version marks which lookups hold a whole answer.** Until now, what the user picked by hand was recognised by beginning and ending in the same moment.

## Options considered

- **Files beside the case:** a case would no longer be one file, and its password would not cover them.
- **A copy of the whole page (HTML):** it has to be made harmless before it can be shown, and still looks different later.
- **One hash of everything put together:** nobody could check it without our program.
- **A signature or an outside time stamp:** it would show more, but needs a key or a service. Later, if someone needs it.

## How we know it works

`crates/store/tests/captures.rs` alters every part of a file and expects each change to show. `crates/engine/src/capture.rs` fixes the wording of the proof. A step in `tools/check-desktop.mjs` saves a page with a script in its title and text, and opens an altered copy of the case.

## What follows from it

- The hash does not prove that the page was genuine, or that the time was right.
- Who can write to the case file can make a new hash as well. Only a copy of the proof kept elsewhere shows that. The app says so.
- Cases with many pictures become large, and so do their five backups. An export holds at most 64 MB of replies and captures together.
- A deleted capture stays in the case file until the case is deleted, like everything that can be undone ([0005](0005-claims-decide-what-is-visible.md)). Exporting the case and importing it again leaves it behind.
- An exported case has version 2, which earlier versions of the app refuse. Version 1 can still be read.
