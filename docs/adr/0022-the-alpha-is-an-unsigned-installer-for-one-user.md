# 0022. The alpha is an unsigned installer for one user

- **Status:** accepted
- **Date:** 2026-12-30

## Why a decision is needed

People outside the project need a way to install the app on Windows. It has to work on a clean computer, say honestly what it is, and name the work of others that it contains.

## Decision

**One installer, made on the computer of the project owner**
- `pnpm release` builds it with NSIS, which Tauri supports. It installs for the current user only and needs no administrator.
- It speaks English and Ukrainian, like the app.
- It is not signed. The guide and the README say that Windows may warn, and a SHA-256 checksum is made next to it.
- The script publishes nothing. It names the commit, and says so if something was not committed.

**The script refuses to hand out a program that**
- has the debugging port of the check copy;
- names folders of the computer it was built on;
- needs the Visual C++ runtime, which a clean Windows does not have.

**The app names what it is built with**
- `tools/notices.mjs` collects the licence texts of everything in the Windows program into one file, which "Help" shows. `pnpm check:rules` fails when it is out of date.
- A package without a licence file stops the script until somebody adds the text by hand (`tools/licences/`).

**The sample case is an ordinary exported case**
- It is made by `tools/sample-case.mjs`, once per language, with names and addresses reserved for examples. The app imports it like any other case.
- So it needs no code of its own, and a test imports it.

## Options considered

- **MSI:** needs an administrator for most setups and brings nothing the alpha needs.
- **Only a ZIP file with the program:** no entry in the start menu, no way to remove it, and no help if WebView2 is missing.
- **Sign it now:** a certificate costs money and shows a name in public. The plan leaves that to the project owner before v1.0.
- **Bring WebView2 along:** Windows 11 has it. It would make the installer much larger.
- **Build it in CI:** there is no public repository yet.

## Consequences

- **A checksum proves that a download is complete, not who made it.** Whoever can change the installer in its download place can change the checksum too.
- If WebView2 is missing, the installer downloads it from Microsoft. That is the only time it goes online.
- Removing the app keeps cases, because they are in the documents, and keys, because they are in the credential manager of Windows. If "Delete the application data" is ticked, the library goes too, with all sources and recipes the user made or changed.
- There is no "Check for updates" yet. It needs a public address and the signing key for packs, and both are up to the project owner.
- Linux and macOS builds would need their own list of licences.
