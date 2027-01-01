# 0019. A password protects the case and its backups

- **Status:** accepted
- **Date:** 2026-12-30

## Why a decision is needed

[Decision 0003](0003-case-password-with-sqlite3mc.md) chose the encryption library. Still open were how a password becomes a key, what else on the disk could give a case away, and what "delete" may promise.

## Decision

**The key**
- Argon2id with 64 MiB, 3 rounds and 4 lanes, the second recommendation of RFC 9106. The library's own way, PBKDF2, is much cheaper to guess on graphics cards.
- These numbers are fixed in the code and not stored in the file. A file cannot ask for weaker ones, but changing them needs a way to convert old cases.
- The random part (salt) is the first 16 bytes of the file, where SQLite keeps it anyway. A case stays one file.
- 10 to 1024 characters, no other rules. Letters that can be written in two ways, such as `й`, count as the same.
- The only cipher that is compiled in is ChaCha20-Poly1305, which also notices changed pages.

**What a password covers**
- The case file and its backups. Setting, changing or removing one writes new copies, reads them back, and only then replaces the old files, the case first.
- If the computer stops in the middle, unfinished copies are removed and leftover backups are protected at the next opening. The list of backups says which are not protected.
- **Kept replies:** a protected case reads the shared reply cache but never writes to it, and neither do source tests while it is open. Setting a password empties the cache, because it does not know which case a reply came from.
- A password for a file that has none is refused as wrong: someone may have swapped the file.

**Deleting** removes the backups, all kept replies and the case file, in this order, so that a failure leaves a case that can be deleted again. The user types the name first. The app says that data can sometimes still be recovered from the disk.

## Options considered

- **Key settings written in the file:** easier to raise later, but a changed file could then ask for weak ones or for all memory.
- **The key in the system keychain:** the case could not be moved to another computer, and would open for anyone at an unlocked one.
- **A recovery key:** one more secret to lose or leak. It can be added later without changing the file.
- **Remember in the cache which case each reply belongs to:** this would write down exactly what a password should hide.
- **Overwrite files before deleting:** does nothing reliable on SSDs and would promise too much.

## Evidence

`crates/store/tests/password.rs` (no readable text left in the file or a backup, wrong passwords, interrupted changes, other programs, leftovers), `a_case_with_a_password_leaves_no_reply_outside` and `deleting_the_open_case_*` in `crates/store/tests/runs.rs`, three steps in `tools/check-desktop.mjs`. One try of a password takes about 130 ms in a release build on the development computer.

## Consequences

- **Not covered, and said in the app:** copies made or opened earlier, exports, and traces of the old file on the disk. Disk encryption covers those.
- The names of cases, the time they changed and their size stay visible.
- An open case is readable for whoever controls the computer. The password and key can stay in memory for a while.
- A damaged start of the file looks like a wrong password. The app cannot tell them apart.
- Emptying the cache means that other cases ask their sources again.
- **We did not review the encryption code itself**, only chose and tested it. Before the library moves to a new version, compare the crate with the official release, see 0003.
- Tried on Windows only. The same tests run on Linux and macOS with the first CI run.
