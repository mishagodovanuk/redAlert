# 0042. The Python helper is one file that lies in the folder of the script

- **Status:** accepted
- **Date:** 2026-12-31

## Why a decision is needed

Most OSINT tools are written in Python. The protocol of [0041](0041-a-script-runs-only-as-the-user-saw-it.md) is simple, but each author would have to get the same things right: a stray `print` breaks it, stopping needs a thread, and an error that is swallowed looks like "nothing found".

## Decision

- **One file without dependencies,** `osint_script.py`, is copied beside the script. So it is part of what the user allowed, and a new version of it asks again. Python 3.9 or newer is enough.
- **A lookup is a function with a decorator** that yields `Entity`, `Link` and `Property`. The helper gives out the ids.
- **Only messages reach the app.** The helper keeps the output for itself and turns everything that is printed, also by other programs, into notes.
- **A failure is never silent.** Errors that are not caught are reported with the file and line of the author, known ones of web requests with the right code. An address is never repeated, because it can hold a key.
- **Mistakes of the author fail at once, odd data does not.** A wrong type name or a missing value raises an error in the line where it happens. An address or date that cannot be read is left out by the app, as for every other source.
- **Every script can be tried in a terminal** with `--try`, without the app and without a permission.
- **The messages are published as a JSON Schema,** `docs/scripts.schema.json`. The app does not use it: its own reader decides.

## Options considered

- **A package on PyPI:** easier to update, but it would lie outside the folder, where changes go unnoticed. It would also have to be published and guarded for good. It can still come later.
- **A schema made from the Rust types:** the reader takes many things that no author should rely on, such as a number as an id written as yes or no. A schema written by hand can say what is promised.
- **A complete class for each type,** such as `Domain` or `Company`: nicer to complete in an editor, but users can add types, and every new type would need a new helper.

## How we know it works

- The tests start real scripts as the app does: with stray prints, helpers of their own, mistakes, broken text, too many results, and scripts that ignore being stopped.
- One list of good and bad messages, `fixtures/scripts/messages.json`, is read by the app and by the schema. Everything the helper says in its tests is checked against the schema too.
- The template and both examples are imported, allowed and run through the app in its tests. The code in the guide is run as well.

## What follows from it

- The examples hold copies of the helper. `node tools/check-scripts.mjs --copy` renews them, and the check fails if they differ.
- Whoever has an older copy keeps it until they replace the file. So the protocol has to stay friendly to old helpers.
