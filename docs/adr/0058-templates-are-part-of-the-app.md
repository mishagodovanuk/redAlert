# 0058. Script templates are part of the app, and the system asks for the folder

- **Status:** accepted
- **Date:** 2027-01-02

## Why a decision is needed

The helper, the template and the examples of [0042](0042-the-python-helper-is-one-file-in-the-folder.md) were only in the project. Whoever installed the app had an empty field for a program and no script to start from. Saving them from the app means that the app writes program files to a place in the user's folders.

## Decision

- **The files are built into the program** from `scripts/python`. Nothing is downloaded, and there is no second copy in the project that could differ.
- **The window names a template and no folder.** The folder comes from a dialog of the system, through the same port as the permission. So code in the window cannot choose where files are written.
- **All files or none, and never over an existing one.** The app checks the names first, creates files only if they are new, and removes its own again if one fails.
- **The answer is a source that is not saved.** It fills in the form. The user's name for it and the chosen key stay. It is allowed by nobody: the question of [0041](0041-a-script-runs-only-as-the-user-saw-it.md) comes as for every script.
- **Python is looked for, not started.** The app takes the first usual name found in `PATH`. Windows has a `python` that only leads to the store; it counts only if a package of Python is beside it.

## Options considered

- **A download from the project:** always the newest, but it needs the internet, trust in one more address, and a check of what arrives.
- **Files beside the program in the installer:** they would have to be copied by hand, and differ in place on every system.
- **Starting `python --version`:** would also tell the version, but runs a program that nobody has allowed.

## What follows from it

- A new file in a template folder has to be added to `crates/plugins/src/template.rs`. A test and `pnpm check:scripts` fail until it is.
- Python older than 3.9 is only noticed when the script runs.
- On macOS, `python3` can be a stand-in that offers to install the developer tools. The app takes it for Python.
