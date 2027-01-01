# 0041. A script runs only as the user saw it, and it is not sandboxed

- **Status:** accepted
- **Date:** 2026-12-31

## Why a decision is needed

What the other kinds of sources cannot do, a program of the user can. But a program has all the rights of the user, and a source can come from anybody. So the app needs a way to talk to programs, and a rule for which ones may start.

## Decision

- **A script is a source like any other,** with its program, arguments and folder as editable fields. The same list, editor, test, limits, evidence and undo.
- **It talks in lines of JSON** over its input and output. Unknown messages and fields are ignored, so that newer scripts still work. The protocol stays experimental until version 1.0 (`docs/scripts.md`).
- **The value and the key are never on the command line.** There, a value could turn into an option, and other programs could read the key. Placeholders in arguments are refused. The key is sent only after the script has said that it is ready.
- **No shell.** The program is started directly. Batch files are refused, because Windows runs them with a shell. A bare name is looked for only in complete folders of `PATH`, never in the current one.
- **The permission belongs to a mark:** the full path of the program with its content, the arguments, the folder, the content of every file in it, and the name of the key. It is worked out again before every start. Any difference means that the script does not run until the user agrees again.
- **The question comes from the system, not from the page.** If a hostile text ever ran in the page, it could press every button there, but not this one. The first button, Enter, Esc and the cross all mean no. It shows the whole command, and says so if that is too long.
- **The permission is not a part of the source.** So an import, a copy, an update or a restored source never has one. Packs with scripts are refused. An export leaves out the folder, which often holds the name of the user.
- **It cannot outlive its lookup.** On Windows the script and all it starts are in a job that ends as a whole, elsewhere in a process group. It gets 5 minutes at most, a limit for its output, and few settings of the system.
- **It is not sandboxed, and the app says so** in the editor and in the question.

## Options considered

- **A sandbox:** each system has another one, and most scripts need files and the internet anyway. A half-closed one would promise too much. WebAssembly would be safe, but few existing OSINT tools run in it.
- **Asking inside the page:** simpler and nicer to look at, but the page is the part that shows texts from strangers.
- **Watching only the main file:** a script loads others, so a change in those would go unnoticed.
- **Starting one process for many values:** faster, but a crash or a slip would reach other lookups.
- **`rfd` for the question** and **`process-wrap` for the job:** both need calls to the system that our rule against unsafe code forbids in our own crates.

## How we know it works

- A script of our own crashes, hangs, floods, sends nonsense, ignores `cancel` and leaves a helper behind. Only its own lookup fails, and nothing of it goes on.
- The mark changes with every file, argument, program and key. A source that is imported, copied, changed or restored may not run.
- What a script writes is one more target of the tests with random input.
- The window check answers the real question of the system: closing it and its first button mean no.

## What follows from it

- Results appear only when the script has ended.
- Between the look at the files and the start there is a short moment in which another program could change them. Such a program already has the rights of the user.
- Python itself and packages outside the folder can change unnoticed.
- Links in the folder are refused, so a virtual environment has to lie elsewhere.
