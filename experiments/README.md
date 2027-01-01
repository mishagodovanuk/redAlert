# Experiments

Prototypes behind three early decisions. Not used by the app.

| Folder | Question | Answer | Run |
|---|---|---|---|
| `graph` | Is sigma.js fast enough? | [0001](../docs/adr/0001-graph-with-sigma-4.md) | `pnpm install && pnpm build && node run-webview.mjs` (Windows) |
| `sources` | Can a record describe real sources? | [0002](../docs/adr/0002-sources-as-data.md) | `cargo run` with a record and a value; see the top of `src/main.rs` |
| `case-file` | Can a case have a password and still be searched? | [0003](../docs/adr/0003-case-password-with-sqlite3mc.md) | `node run.mjs` |
