Saved replies for the default sources, one folder per source. They copy the form of real replies, but every name in them is made up. Tests read them, so no test needs the internet.

`cases.json` says for each reply what is looked up and what must come out of it. `sent` checks the bodies of the requests, if a case names it. `searches.json` says in the same way whom a source that searches by name must offer. A new source needs a few lines there and no Rust: something found, nothing found, and at least one failure.

`graphs/` holds made-up graphs in the formats of Maltego, written by `tools/make-files.mjs` like the files in `files/`.

`scripts/messages.json` holds good and bad messages of a script. The app and `docs/scripts.schema.json` must agree on each.
