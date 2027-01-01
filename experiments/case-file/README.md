# Case file experiment

`node run.mjs` downloads SQLite3 Multiple Ciphers 2.8.0, checks its checksum, compiles it and runs the same trial with and without a password. It needs Rust, Node, a C compiler and, on Linux, `unzip`. Results: [decision 0003](../../docs/adr/0003-case-password-with-sqlite3mc.md).

Without the download, `cargo run --release -- <work folder>` runs only the part without a password.
