# 0040. Files are read by a second copy of the app, and the user picks what is kept

- **Status:** accepted
- **Date:** 2026-12-31

## Why a decision is needed

A photo or document can say where, when, with what and by whom it was made. The files come from strangers, so one of them may be built to break the program that reads it. What they say is also personal: a place can be somebody's home. And anybody can change it.

## Decision

- **A process of its own.** The app starts itself again with `--read-file`. That copy gets the bytes on its input and answers with a list of details. It gets no path, no case, no key and no environment. It is ended after 20 seconds, and its answer is limited. If it fails, the file can still be added with its name and hash.
- **Limits inside the reader too:** 50 MB for a file, 20 MB for each unpacked piece, 200 MB in all, 500 details, 50 pictures in a document.
- **Nothing in a file is run, drawn or loaded.** Only the parts that hold details are read: EXIF, XMP and IPTC of pictures, properties, comments and tracked changes of Office files, and the description of a PDF.
- **Reading saves nothing.** The user sees the details and picks. Only those go into the case, also as evidence. The file itself is never stored.
- **Everything read from inside is "possible".** Name, size, type and hash are "confirmed", because the app sees them itself.
- **The file becomes an entity known by its SHA-256 and shown by its name.** People and companies belong to that one file: the same name in another file is another person until the user says otherwise. A picture in a document is a file of its own.
- **Names such as "Admin" are shown but not picked.** So are long texts and numbers that only help to compare files.
- **No details is normal,** and the app says so. It never says that somebody removed them.
- **The window reads the dropped file and hands over its content.** So it needs no right to open files on the computer.

## Options considered

- **ExifTool:** it knows far more formats, but it is a large Perl program that would have to be shipped or installed. It can come as a script in M6.
- **Reading inside the app:** a broken file could end the app and lose what is not saved.
- **A limit for memory and rights of the second copy:** Windows offers it only through calls that our rule against unsafe code forbids. The library we looked at limits only the memory in use at a time, which is no real limit. See the gaps.
- **Libraries for ZIP and PDF:** they do much more than is needed here. The few parts we need are small, and are tested with random input. EXIF is read with `kamadak-exif`.
- **Keeping all details:** simpler, but the case would hold data about people that nobody needs.

## How we know it works

`crates/files/tests/files.rs` reads made-up files, damages them at random, and starts readers that break, hang, flood and talk nonsense. `apps/cli/tests/files.rs` goes the whole way through the real program. `fuzz/fuzz_targets/files.rs` feeds random input. `tools/check-desktop.mjs` drops files on the real window.

## Consequences

- The second copy has the rights of the user. It guards against broken files. It is no cage for a file that takes over the program.
- Times of cameras mostly have no time zone. The timeline takes them as UTC, so they can be hours off. The app marks them when it shows the file.
- Old Office files, video and sound are not read.
