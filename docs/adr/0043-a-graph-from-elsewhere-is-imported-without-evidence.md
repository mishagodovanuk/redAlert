# 0043. A graph from elsewhere is imported as possible and without evidence

- **Status:** accepted
- **Date:** 2026-12-31

## Why a decision is needed

Whoever moves from Maltego wants to bring their graphs along. Such a file holds what somebody drew. It does not say where a value is from, so it must not look like something this app has found out. The formats are not documented either.

## What Maltego writes

- **`.mtgx`** is a ZIP archive with GraphML in `Graphs/`. Each node and edge holds an element of Maltego with its type and properties.
- **`.graphml`** is the same without the archive. Maltego's "Export Graph as XML" makes it in the variant "Maltego GraphML".
- **`.mtgl`**, how newer versions save, holds search indexes of Apache Lucene without any description.

This comes from support articles of Maltego and from three public programs that write or read these files, not from a specification.

## Decision

- **`.mtgx` and Maltego's GraphML are read.** Elements are found by their names, not by the keys, which differ from file to file. A `.mtgl` file, a file with a password and GraphML of others are recognised, and the app says what to do in Maltego.
- **The file is read by the second copy of the app** ([0040](0040-files-are-read-by-a-second-copy-of-the-app.md)), with a limit for things, links, texts and time.
- **Everything is `possible` and marked "Imported, no evidence".** One line in the list of lookups stands for the file, so its claims can be told from others and taken back together. Only the file itself, with its name, size and hash, is certain, and it becomes an entity like any other file.
- **Known types become ours. Others keep their own name,** such as `phrase`, so nothing is dropped only because we have no type for it.
- **A value that does not fit its type is kept too,** with the type that it clearly has, or else as text, such as `phone_text`. The preview lists each of them.
- **Two people with one name in a graph stay two.** Its author kept them apart. The app can suggest that they are the same, and the user decides.
- **The words on a link become its relation.** The description of a link becomes a note of the entity where it starts, because links have no notes here.
- **The drawing is kept as a graph of its own,** if the user wants it. The main graph gives new entities a place as always.
- **Nothing is saved before the preview,** and all of it is one step to undo.

## Options considered

- **Reading `.mtgl`:** it would mean rebuilding a reader for an index format and guessing its fields, with every new version able to break it.
- **Claims of the user, as for a table ([0020](0020-json-is-a-whole-case-csv-is-a-table.md)):** then nobody could later tell an imported claim from one the user checked and wrote down.
- **Leaving unknown types out:** simpler, but links through them would break.

## How we know it works

- Made-up files in `fixtures/graphs`, built from what the public programs write, come in through the real program with links, notes and places, and leave with one undo.
- Every single byte of them may be changed without harm, and the reader is a target of the fuzzer.
- **Not known:** whether a file saved by a real Maltego holds something else. Nobody here has one (F63 in [gaps.md](../gaps.md)).

## What follows from it

- Importing a newer copy of the same graph adds people and companies a second time, because a name alone does not say who somebody is.
- Bookmarks, colours, line styles, pictures and attached files are not taken over.
