# 0047. A browser only hands a page over

- **Status:** accepted
- **Date:** 2027-01-01

## Why a decision is needed

Most of our sources are links that open in the browser. What the user sees there should get into the case with one click. But a browser is full of code from strangers, and an add-on is a new way into the app.

## Decision

**The add-on can only hand over the page in front, and only after a click.** It sends the address, the title, a picture of what is visible, and the text or the selected part. It knows two words: "are you there?" and "take this page". It never learns which cases, entities or sources exist.

**Nothing is saved until the user says in the app what the page is about.** Until then the page is only in memory: at most 20 pages and 100 MB together. Closing the app asks first. The app suggests an entity by the address of the page, but never chooses one by itself.

**No network port is opened.** The browser starts a second copy of our program (native messaging). That copy hands one message to the open app through a named pipe, or a Unix socket, and ends. The name of the pipe is random and stands in a file in the user's own data folder. Only this user can write to the pipe.

**A browser is connected only when the user turns it on in Settings.** This writes one entry for that browser, and turning it off removes it. The entry lets in a single add-on, ours. Its id comes from a public key in its manifest, so it is the same on every computer. The private half was not kept: this id is only for the add-on that is loaded from the folder.

**The add-on asks for three rights:** the page in front after a click (`activeTab`), reading it (`scripting`), and talking to our app (`nativeMessaging`). No access to all pages, no history, no storage, no internet. `tools/check-rules.mjs` refuses more.

**The app trusts nothing of it.** Address, sizes, picture and text go through the same checks as a pasted page ([0046](0046-a-capture-is-kept-in-the-case-with-a-hash-anyone-can-check.md)). The time is the clock of the app when the page arrived.

## Options considered

- **A small web server in the app:** every web page and every program on the computer could knock at it, and it would need a password of its own.
- **The add-on shows the cases and the entities:** one step less for the user, but then a flaw in the browser could read a case.
- **The app opens the page itself:** it would not be the page that the user saw, for example after signing in, and it would show the user's address to the site a second time.
- **Saving the page with all its files:** see ADR 0046.

## How we know it works

- `tools/check-addon.mjs` loads the add-on into the installed Chrome and Edge with an empty profile, and clicks it on real pages, in both languages. The app is a stand-in there.
- `tools/check-desktop.mjs` starts the program as a browser would and hands pages to the open app: harmless, hostile, too new, and from another add-on.
- `crates/browser` tests the way between them, and `fuzz/fuzz_targets/browser.rs` its messages.
- **Never tried:** the whole way with a browser that really was connected through the registry. That needs an entry in the user's own browser.

## What follows from it

- The add-on is not in the stores. The user has to turn on "Developer mode" and load a folder. A version from a store gets another id, which then has to be let in as well.
- The picture shows only the visible part of the page.
- If the app is open twice, the one opened last gets the pages.
- Another program of the same user can hand over a false page. It has the rights of the user anyway, and nothing is saved without the user.
- A copy of the app that has its own folder (`OSINT_CASES`) writes its entries beside its cases, where no browser looks.
