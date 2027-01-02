# Threat model

Update this whenever a trust boundary changes. Method: STRIDE, adapted to a desktop app with no server and no accounts.

**Status words:** *in place* means built and tested. *M1*, *M2* and so on name the milestone that has to build it.

## What we protect
1. The user's API keys.
2. What the user is investigating: cases, searches and the fact that a search happened.
3. The user's computer and local network.
4. The people being looked up, from wrong conclusions.

## Who might cause harm
- A provider, or anyone who controls data it returns: a domain record or a profile text can be written by the person under investigation.
- The author of a shared source, script or case file.
- Someone who gets the laptop or a copied case.
- Someone who changes our updates or a library we use.

**Out of scope:** malware already running as the same user, a compromised operating system, and providers recording the requests they receive.

## Where trust changes

```text
 provider replies ─┐                    ┌─ case files (own or from others)
 shared sources ───┤                    ├─ source library
 update packs ─────┼─► ENGINE (Rust) ◄──┼─ system keychain
 scripts ──────────┤       ▲            └─ response cache
                           │ five commands, JSON only
 dropped files ─► second copy of the app, bytes in and a list of details out ─► ENGINE
 browser add-on ─► third copy of the app ─► named pipe, one page at a time ─► ENGINE
                        WINDOW (web view): treated as untrusted
```

## Threats

### Spoofing: pretending to be someone else
| Threat | Protection | Status |
|---|---|---|
| A source address changes and your key goes to a stranger | A key works only with approved hosts, exact host and port, checked again on redirects | In place |
| A false update replaces default sources, recipes or rules | Signed packs, no older versions, every new address shown, nothing taken without a choice ([ADR 0014](adr/0014-signed-packs-compared-field-by-field.md)) | In place; no key made yet, so no pack is accepted |
| Another program poses as our browser add-on | The browser lets in only our add-on, and the app looks at who asks again; no open network port. **Another program of the same user can still hand over a false page**, which the user sees before it is saved ([ADR 0047](adr/0047-a-browser-only-hands-a-page-over.md)) | In place |

### Tampering: changing data
| Threat | Protection | Status |
|---|---|---|
| Text from a provider runs as code in the window | Strict content policy; replies shown as text only | In place |
| A harmful case file attacks the database | Defensive mode, untrusted schema, integrity check, structure compared with ours, refused if anything differs | In place |
| A harmful exported case or table is imported | Every part checked by our own rules, all or nothing, size limits, fuzzed; it becomes a new case, or one step to undo | In place |
| A cell of an exported table runs as a formula in a spreadsheet | A `'` in front of every cell that could be one | In place |
| Search text changes a database query | Bound values; search text quoted as a phrase | In place |
| A library we use is replaced or has a known flaw | Locked versions, `cargo deny`, three-day wait for new JavaScript packages, CI actions pinned to exact commits | In place |

### Repudiation: "where did this come from?"
| Threat | Protection | Status |
|---|---|---|
| Nobody can say what a result is based on | Every claim keeps source, exact revision, time and raw reply | In place |
| A capture is changed after saving | Its hash is checked every time it is opened. It does not prove that the page was genuine, and whoever can write to the file can make a new hash. The proof can be kept elsewhere ([0046](adr/0046-a-capture-is-kept-in-the-case-with-a-hash-anyone-can-check.md)) | In place |
| A captured page tries to act inside the app | Shown only as a PNG or JPEG of limited size and as plain text | In place |
| A web page or the add-on puts something into a case | A page waits in memory until the user says what it is about; the add-on works only after a click, and knows no other word ([ADR 0047](adr/0047-a-browser-only-hands-a-page-over.md)) | In place |

### Information disclosure: leaking
| Threat | Protection | Status |
|---|---|---|
| A key reaches a log, error, case or export | Keys only in the keychain, hidden in debug output, blacked out in replies, a test that searches for them | In place |
| A script gets a key and passes it on | It gets only the key named in its source, over its input, after a yes that names it. **Where it sends the key cannot be seen** | Accepted |
| A key is pasted into an address and shared | Secret check on save, import and export; on paste with the cURL import | In place, paste M2 |
| The window sends data out by itself | It has no network access. Only the engine makes requests | In place |
| The proxy fails and the real address shows | Requests stop. They never go direct, and neither do DNS questions | In place |
| A page opened in the browser goes past the proxy | The settings say so, and the address can be copied instead | In place |
| A lookup in a sanctions list tells the provider whom you look into | The whole list is downloaded from a fixed address and searched on this computer | In place |
| A picture or map tile reveals the investigation | No automatic remote pictures; the map is part of the app. Detailed pictures are off until the user agrees; then the service learns the area. Its marks for asking again go only back to it, and are deleted with the pictures and when the proxy changes ([0027](adr/0027-detailed-map-pictures-need-a-yes.md)) | In place |
| An exported case holds more than its owner thinks | Deleted things stay out; notes and raw replies can be left out; the app says that the file is not encrypted | In place |
| A file reaches somebody else while it is read | It is read on this computer, only its bytes go to the second copy, and only picked details are stored. A later lookup of its hash does tell the source that somebody has it; shared lookups ask first | In place |
| A laptop or case copy is lost | Case password or disk encryption; temporary data in memory | In place |

### Denial of service: making the app unusable
| Threat | Protection | Status |
|---|---|---|
| A huge, deeply nested or endless reply | Limits after decompression, on depth and on time; fuzzed parsers | In place |
| Thousands of results freeze the window | Batches, a result limit, progress only when asked for | In place, measured with 10,000 entities |
| A dropped photo or document is built to break the reader | It is read by a second copy of the app that is ended after 20 seconds; limits on every unpacked piece; tested with random input ([ADR 0040](adr/0040-files-are-read-by-a-second-copy-of-the-app.md)). Its memory has no limit from outside | In place |
| A graph from a stranger claims things that are false, or is built to break the reader | Read by the same second copy, with limits for things, links and texts; shown before anything is saved; every claim is only possible and marked as imported without evidence; one step to take back ([ADR 0043](adr/0043-a-graph-from-elsewhere-is-imported-without-evidence.md)) | In place |
| A slow pattern in a source blocks the engine | A pattern library that always finishes in proportion to the text; length limits | In place |

### Elevation: getting more power than allowed
| Threat | Protection | Status |
|---|---|---|
| Code in the window reaches files or programs | Seven allowed commands: run an operation, open the page of a source, an address that a source gave, the credit page of the map service or the page with the versions of the app, say that something is unsaved, close the window. On Linux and macOS also the zoom of the window. Cases by name, never by path; no file or shell plugin; other calls refused | In place |
| A source or redirect reaches your router or local services | The resolved address is checked and used, again on each redirect; approval needed | In place |
| A dropped file takes over the program that reads it | No unsafe code of ours; that copy gets no path, case or key, and no environment. **It still has the rights of the user** | Accepted |
| A script does harm | Clear warning; it runs only as the user saw it, and any change of the command, the folder or the key asks again; it ends with its lookup ([ADR 0041](adr/0041-a-script-runs-only-as-the-user-saw-it.md)). **Scripts are not sandboxed** | Accepted |
| A shared source, a copy or an update brings a script that runs | The permission is kept outside the source and belongs to one computer; packs with scripts are refused | In place |
| Code in the window writes script files somewhere | It can only name a template. The folder comes from a dialog of the system, and existing files are never overwritten ([ADR 0058](adr/0058-templates-are-part-of-the-app.md)) | In place |
| Code in the window lets a script run | The question comes from the system, one at a time. The first button, Enter, Esc and closing it mean no | In place |
| A looked-up value becomes a command | No shell, no batch files, no placeholders in arguments; the value goes to the input of the script | In place |

### Harm to people
| Threat | Protection | Status |
|---|---|---|
| Hidden details of a photo show where a private person lives | Nothing is kept unless the user picks it, and nothing leaves the computer; the guide warns. The app cannot prevent misuse | In place |
| Forged details of a file are taken as proof | Everything read from inside a file is "possible", and the app says that anybody can change it | In place |
| The wrong person is linked | Confidence on every link, same-origin check, no automatic merging | In place |
| Somebody is said to have an account that is not theirs, or that does not exist | A hit is asked again for a made-up name and dropped if that is found too, refusals are "could not check", the result is at most "possible" by default ([0035](adr/0035-a-found-account-is-asked-for-twice.md)) | In place |
| Somebody is taken for a sanctioned person with a similar name | Always a separate entity with a "possible match", never more than 92 percent for a name alone, the reasons shown, a note beside it ([0032](adr/0032-a-name-on-a-list-is-only-a-possible-match.md)) | In place |
| An old or broken list clears somebody | A new list counts only if it was read to the end; a search in an old one ends as "could not check" | In place |
| "Could not check" is read as "nothing found" | Four separate run outcomes with a reason, kept in the case; reports list what was not checked | In place |
| A report tells strangers about people who have nothing to do with the question | The engine leaves out what the user picks, in every text, before the page is made; the app marks what may be personal; screenshots only one by one ([0048](adr/0048-what-is-left-out-of-a-report-never-reaches-the-page.md)). A nickname or the sum of details can still tell who is meant | In place, with limits |
| A guess is read as a fact in a report | Conclusions without evidence are marked, and words for likelihood have printed ranges | In place |
| The app is used to harass someone | Public data only, no leaked passwords, no login bypass, careful default list. Open source cannot prevent misuse | Ongoing |

## Network, keys and parsers
- **The window may do little more than call our API and ask to open a page.** It names the source, the claim or the value, never the address. This makes misuse harder but not impossible: code that ran in the window could first change a source or the map service through our API. What keeps such code out is the strict content policy. Only `http` and `https` pages open, and the address goes to the system as data, not through a command line.
- **The proxy code was reviewed as an attacker would.** Found and fixed: behind a proxy, a shared source could reach names such as `localhost` or `router.lan` without approval. What remains: a public name that leads into the network of the proxy, see [ADR 0009](adr/0009-one-route-for-every-request.md).
- **The request, key and library code was reviewed as an attacker would.** Found and fixed: a redirect could copy a key out of an approved address, and a failed key change could leave the old key paired with new addresses.
- **A shared source can name one of your credentials.** It still reaches only addresses you approved for it. Imported sources arrive disabled, and their preview names the credential and the addresses.
- **A shared recipe asks only sources that you already have,** with their own warnings, limits and approvals. Nothing starts by importing it, and a rule only reads the open case ([0052](adr/0052-recipes-and-rules-are-kept-and-shared-like-sources.md)).
- **The add-on's channel, the script question and the opened addresses were reviewed as an attacker would.** Found and fixed: an address such as `https://known.example@other.example/` was opened although it reads like another site, several script questions could be open at once, a few invisible characters were left in the question, and one failed connection ended the channel until the next start.
- **The parsers are fuzzed** with `pnpm fuzz`: replies in every format, pasted cURL commands, source records, values, dates, paths, templates and the undo steps of a case. It found one mistake, now fixed: a certificate number with a hidden character got a value that could not be read back. Not fuzzed: SQLite, and the libraries for HTTP, TLS and DNS, which have their own tests.
- **The library shows which sources were asked in the last 24 hours, and when.** It never says what was looked up.
- **An "approved" key can still be misused by the approved host.** Approval says where a key goes, not what happens there.
- **Large replies cost several times their size in memory.** The limit is per source, 10 MB by default.
- **The window names cases, never paths.** Names that could leave the case folder are refused, and a restore accepts only a backup from our own list.
- **Case files and backups are encrypted only if the case has a password** (ADR 0019). The app says so where the password is set.
- **Kept replies are not encrypted either.** Their file names no source and no search, but the replies themselves can reveal both. The desktop app keeps it outside the documents folder, and it can be deleted at any time. A case with a password never writes to it.
- **Undo steps in a case file are data on a fixed list of tables,** so a stranger's file cannot make undo run SQL.

## Reports, captures and the browser add-on
- **A report is a page made of texts from strangers.** Every value is escaped, no script is in it, and its own rules forbid loading anything. Addresses are text, not links.
- **Whoever gets a report can change it.** The hashes in it prove something only together with the case file.
- **What the add-on sends is read like a reply from a stranger.** Its messages have a limit, an unknown word is refused, and they are fuzzed. It learns nothing about cases, not even whether one is open.
- **The user's own page can hold more than they want to save,** for example their name on a site where they are signed in. The add-on takes no typed text, and the page is shown in full before it is saved.
- **The way from a real browser through the registry was never tried** ([gaps](gaps.md)).
- **Another account on the same Windows computer can see that the app is open** and keep the pipe of the add-on busy for a while. It cannot send a page or read one.

## Scripts
- **What a script writes is read like a reply from a stranger,** also if the user wrote it: it passes on what others say. Its output is limited, its key is blacked out, and its lines are fuzzed.
- **There is a short moment between looking at the files and starting the script.** Another program could change them then. That program already has the rights of the user, so it gains nothing.
- **The app cannot say what a script contacts.** The question before a lookup says that, and that the proxy does not cover it.

## Packs, passwords and imports
- **The check for a newer version believes the release page.** A false one can hide a version or name one that does not exist, but the app opens only its own address and installs nothing ([0050](adr/0050-the-app-names-a-newer-version-but-never-installs-it.md)).
- **A source can name an address that leads somewhere else.** The app opens it only after showing it in full, never with a name before an `@`, which reads like another site, and only if the source itself gave it: a typed or imported address is refused by the engine, so injected content cannot choose what the browser opens ([0051](adr/0051-an-address-from-a-source-opens-after-a-look.md)).
- **The key that signs packs is the most valuable secret of the project.** Whoever has it and its password can offer changed sources, recipes and rules to every user. It stays outside the repository and is never given to a build service.
- **A signed pack is still checked like a stranger's file:** records with a flaw, a secret or an unknown version are left out and named.
- **Only the copy for `check:desktop` trusts a test key.** Its private part is public. That copy must never be shared, for this reason too.
- **A password protects a lost file, not a taken-over computer.** While a case is open, its text, password and key are in memory. Names, sizes and times of cases are always visible.
- **Setting a password does not clean the disk.** The old, readable file is replaced, but its data can stay on the disk until something else is written there. The same holds for deleting. The app says both.
- **The web view kept what was typed into fields** in a file of its own, outside of every case. Found while reviewing the case password, and switched off (`generalAutofillEnabled`).
- **Password and encryption code comes from others:** `argon2` and SQLite3 Multiple Ciphers. We chose and tested them, we did not review them.
- **A refusal must not look like "nothing found".** Sources that report problems with status 200 need rules for their words (ADR 0015). An unknown word counts as "could not check".
- **Some sources share what they are asked.** VirusTotal adds looked-up domains and addresses to data that others can see. The record says so, and the app marks it, asks before the lookup and leaves it out when several sources are asked at once (ADR 0016). The command line does not ask. The warning is only as good as the record.
- **A stand-in is not asked if more people would notice** than with the source the user chose.
- **The page to get a key comes from the record,** so a shared source could name a false one. The address is shown before it opens, and the window cannot open any other.
- **An imported case is only as reliable as its sender.** It can claim that a source said something it never said. The dialog says so, but later the evidence looks like any other (ADR 0020).
- **A result from a page is what the user says they read** (ADR 0021). The app did not fetch the page and proves nothing about it. Its address is shown as text only, so an address in a stranger's case cannot be opened by mistake.
- **The installer is not signed** (ADR 0022). Nobody can prove that a copy from elsewhere is ours, and the checksum beside it only shows a damaged download. The release script refuses a program with a debugging port or with folder names of the computer that built it.

## The window
- **Checked in the real window** by `tools/check-desktop.mjs`: other commands are refused, the internet is blocked, injected scripts do not run.
- **The same check needs a debugging port,** which gives full control of the window. It exists only in a separate copy in `target/check`, never in the normal app. Never share that copy.
- **Development mode has a weaker content policy** because the live-reload tool needs it. Judge security only on a built app.
- **One command for everything** keeps the window's rights small, but every operation must check its own input.
