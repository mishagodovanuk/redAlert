# Known gaps

What is missing, unproven or only half done. Delete a line when it is fixed.

**When:** *publish* = before the alpha is public. *v1* = before version 1.0. *later* = good to have.

## 1. Before the release

| # | What | Why | When |
|---|---|---|---|
| O1 | Install the app from the installer on a clean Windows computer, use it, remove it | The installer itself was never run, only the program inside it | publish |
| O3 | Make the key that signs source updates (`node tools/pack.mjs key`) and keep a copy | It must never be on a build service. Until it exists, no app accepts a pack | publish |
| O4 | Someone who speaks Ukrainian natively and knows the field reads all texts | The texts were never proofread by somebody who knows the field | publish |
| O5 | Try the five sources with real free keys, entered in the app | URLhaus, ThreatFox, MalwareBazaar, VirusTotal and AbuseIPDB were tested with made-up replies only | publish |
| O6 | Open one page from the menu and see that the browser shows it | The automatic check never opens the real browser | publish |
| O7 | Five people outside the project finish a real task | Nobody outside the project has used the app yet | publish |
| O8 | The final name, after a look at trademarks | "OSINT Graph" is a working name. A later change also moves folders and the app identifier | publish |
| O9 | Decide on certificates for signing | They cost money and show a name in public. Until then Windows warns | v1 |

## 2. Sources

| # | What | When |
|---|---|---|
| S1 | **Wayback Machine:** no full lookup has ever succeeded, because the service was overloaded and then refused us. Try again once with `pnpm check:live`; do not work around a refusal | publish |
| S2 | **Terms not read:** VirusTotal and the Wayback Machine, because their pages came without text. Read them in a browser | publish |
| S3 | **URLhaus:** compare fields for dates, status, threat, tags, file type and malware name with its documentation, which was down | publish |
| S4 | **abuse.ch:** the word for a wrong key, and ThreatFox's word for "nothing found", are guesses. An unknown word shows as "could not check" | publish |
| S5 | **Sign-up addresses** of VirusTotal and AbuseIPDB refuse automatic requests. Open them once by hand | publish |
| S6 | **AbuseIPDB:** how it names content networks is a guess, so its "used by many" mark may be missing | publish |
| S7 | **RIPEstat:** decide whether to send its identifier (`sourceapp`) and tell the RIPE NCC | publish |
| S17 | **IP location (GeoLite2):** the data belongs to MaxMind and comes through RIPEstat. Read the licence of MaxMind once more, and ask if unsure, before shipping it switched on | publish |
| S8 | **AbuseIPDB terms** forbid copying its data. Ask them what that means for a published report | v1 |
| S9 | **72 linked pages gave no clear answer** and stayed ([list](link-check.md)). Look at them by hand | publish |
| S10 | **4 repositories have new owners** (iocextract, SLASH, ThreatIngestor, Unfurl) and 10 moved pages kept their old address. Decide one by one | publish |
| S11 | The link check cannot see whether a tool still does its job, only that a page answers. 67 sites refuse programs | later |
| S12 | Pages can be checked only by developers. An optional check in the app is planned | v1 |
| S13 | Descriptions of the imported pages are in English only | later |
| S14 | Sources that share one key are counted separately, so the app can show more left than there is | v1 |
| S15 | The warning before shared lookups and the "used by many" mark are only as good as the record. Ordinary shared hosting gets a hint, not a mark | v1 |
| S19 | **Wikidata:** its rules ask for a contact address of the app (F15), and the limits of its new query service are not final. Read both again | publish |
| S20 | **UK Companies House and SEC EDGAR:** never tried for real, because they need a key or contact details. No page about reusing the data of Companies House was found | publish |
| S18 | **GLEIF:** the limit of its service could not be read, because its documentation needs a browser. Look there and compare with the record | publish |
| S22 | **Bluesky profile:** the pages about limits and rules for developers could not be read. Look at them in a browser, and at the privacy statement of GitHub | publish |
| S23 | **Gravatar:** read the second half of the terms of Automattic. Its rules for apps want a privacy policy that is easy to find; the guide in the app has one section on it, and a public page does not exist yet | publish |
| S21 | **Sanctions lists:** the terms of the UN list could not be read, no page about reusing the OFAC list was found, and the page describing the EU file is gone. Look at all three in a browser | publish |
| S16 | Community sources: no `CONTRIBUTING.md`, no form for a proposal and no automatic check of one yet | publish |

## 3. Not tested

| # | What | When |
|---|---|---|
| T2 | A slower laptop | publish |
| T3 | Linux and macOS: the app compiles there, but nobody has used it. The tests and the installers run only on GitHub so far | publish for Linux, v1 for macOS |
| T4 | A screen reader | publish |
| T5 | The installer's own pages in Ukrainian, installing over an older version, and removing the app | publish |
| T6 | Importing a real Maltego export as CSV | v1 |
| T7 | The encryption libraries were chosen and tested, not reviewed. Compare `sqlite3mc-src` with the official release before moving it ([0003](adr/0003-case-password-with-sqlite3mc.md)) | each update |

## 4. Promised, not built yet

| # | What | When |
|---|---|---|
| F1 | Updates of the default sources have no download address yet. They need the signing key (O3) first. Until then they can only come with a new version of the app | publish |
| F2 | Installers for Linux and macOS are built ([0049](adr/0049-installers-are-built-on-github-from-a-tag.md)) but were never installed. There is none for Intel Macs | publish, v1 |
| F80 | The AppImage cannot be connected to a browser, and may pass its own library paths to programs it opens, such as the browser | v1 |
| F3 | A list of all lookups of a case, also those that found nothing or could not check. The engine has it (`run.list`), the window does not show it | v1 |
| F4 | Recipes and rules have no trash, no history and no export, and packs do not bring new ones | v1 |
| F5 | A proxy that needs a password | later |
| F6 | More than one link type or property in one "Add result" | later |
| F7 | A link cannot be a verdict, such as "identified as Emotet" | later |
| F8 | HTML sources use long paths. CSS selectors would break less often | later |
| F9 | Connection finder: denser clusters inside one group are not pointed out, only separate groups and what holds them together ([0023](adr/0023-a-connection-is-the-shortest-or-a-firmer-way.md)) | later |
| F10 | Detailed map: map services that need a key do not work, because the key would be kept in plain text ([0027](adr/0027-detailed-map-pictures-need-a-yes.md)) | later |
| F14 | Detailed map: pictures older than a week are loaded in full, without asking whether they changed, and the times that the service names are not read | v1 |
| F15 | The app names itself to services, but no contact address or page. OpenStreetMap suggests one. | publish |
| F12 | No source turns an address into coordinates. The public OpenStreetMap service (Nominatim) wants every app to decide on it with care and allows one request a second for all users of an app together, so the project owner has to choose | v1 |
| F13 | Borders on the map cannot be changed, and Kosovo has no shape of its own | later |
| F11 | Dates known only to the month or year are not read, and cannot be entered. They should be shown as a range ([0024](adr/0024-a-chosen-time-hides-only-what-is-dated-elsewhere.md)) | v1 |
| F16 | Colours for tag, source and confidence are only in the graph, not on the map or in the table, and are not remembered ([0028](adr/0028-colours-and-sizes-say-one-thing-each.md)) | later |
| F17 | The hierarchical layout gets very wide when many nodes each have their own descendants | later |
| F20 | Words that a source uses for a state, such as `active` or `no_known_person`, are shown as they come, also in Ukrainian | later |
| F21 | A company joined from two registers is looked up only by the number of the entry that is shown ([0029](adr/0029-the-user-says-who-is-meant.md)) | v1 |
| F22 | SEC EDGAR: no list of filings on the graph, only the date of the last one and a link. Directors and owners stand only inside the filings | later |
| F24 | A number from one register that is known to another, such as the British company number in Wikidata, is shown but cannot be followed with one click | v1 |
| F25 | Name matching: names in Arabic, Chinese and other scripts are not turned into Latin letters. Only the main name of the looked-up entity is compared, not its other names ([0032](adr/0032-a-name-on-a-list-is-only-a-possible-match.md)) | v1 |
| F26 | The official entry of a match is shown as an address to copy. The app opens only the pages of a source, not addresses from a reply | v1 |
| F27 | UN list: a range of birth years is compared only by its first and last year | later |
| F28 | Lists show their age in the editor of the source and in the lookup that used an old one, not in one place for all lists | later |
| F29 | Who may be the same: only people and companies are compared. The comparison marks a value as the same only if it is written the same, so "1971" and "1971-03-12" are not marked ([0033](adr/0033-the-app-suggests-and-the-user-merges.md)) | later |
| F30 | Suggestions of who may be the same have no keyboard short cuts for "the same" and "not the same" | later |
| F31 | Ownership view: it does not follow the time chosen in the timeline, cannot be made smaller or larger, and cannot be saved as a picture | later |
| F32 | Ownership view: links with a name of the user's own, such as "shareholder", are not read as ownership | later |
| F33 | GLEIF: since when the companies below another one belong to it is not read, only for the parents. It would take one request for each | later |
| F34 | "Add result" for an opened page cannot give a share. It can be added by linking the two by hand | v1 |
| F35 | Shares from Wikidata, and since when a parent is one from GLEIF, were seen only in made-up replies. The new requests were answered for real, but the entries asked for have neither | v1 |
| F36 | In a window of 1280 pixels with both panels open, the names of further graphs are cut off beside the buttons for the views, most of all in Ukrainian | later |
| F37 | Site check: a site that wrongly says "no such account" to everybody is not noticed in a lookup, only by testing it with a known account, as `tools/check-sites.mjs` does for those that are on ([0035](adr/0035-a-found-account-is-asked-for-twice.md)) | later |
| F38 | Site check: where usernames are only digits, the app cannot make up one that nobody has, so such a source needs one filled in by hand | later |
| F39 | 555 of the 583 site checks were never asked for real and are switched off, so nobody knows which ones work. The 28 that are on were right about one known and one made-up name each. How often they are wrong (goal: under 5%) needs more names ([0036](adr/0036-default-sources-can-arrive-switched-off.md)) | v1 |
| F42 | A limit slower than one request a second, such as one in two seconds, cannot be set. A limit per minute comes closest | later |
| F43 | An account added by hand with capital letters in its address stands beside the same one from a lookup, which writes it small. Joining the two by hand helps ([0037](adr/0037-profiles-are-what-an-account-says.md)) | later |
| F44 | A Mastodon name such as `name@server` looks like an email address. It has to be added as a username by hand, and nothing hints at that | v1 |
| F45 | Mastodon profile was tried only on mastodon.social. Other servers, and other software that speaks the same language, may refuse or answer differently | v1 |
| F46 | Gravatar ignores a wrong key, so the app cannot say whether one works. What only a key shows was seen only in made-up replies | v1 |
| F47 | The numbering plans for phone numbers are renewed by hand with `tools/make-phones.mjs`, and nothing reminds of it | each release |
| F48 | Phone numbers: no town and no provider ([0038](adr/0038-phone-numbers-are-read-on-this-computer.md)) | later |
| F49 | A Gravatar profile is found only by an email address, not by the name of the profile | later |
| F50 | The list of common usernames was written by hand and cannot be edited in the app. It has few names from outside Europe, and none in Cyrillic or other scripts ([0039](adr/0039-two-accounts-can-have-one-owner.md)) | v1 |
| F51 | Accounts that may have one owner are not shown side by side, as people and companies are | later |
| F52 | Files: the second copy of the app that reads them has no limit for memory from outside, and keeps the rights of the user. Both need calls to the system that our rule against unsafe code forbids ([0040](adr/0040-files-are-read-by-a-second-copy-of-the-app.md)) | v1 |
| F53 | Files: Office files up to 2003, those with a password, video, sound and e-books are not read. Neither are the parts that each camera maker writes in its own way, which can hold a serial number | later |
| F54 | Files: a small preview picture inside a photo is not compared with the photo, and earlier versions inside a PDF are not looked for. Both can show what was changed | later |
| F55 | Files: a time without a zone is kept as it stands, and the timeline takes it as UTC. The satellite time beside it could say the zone | later |
| F56 | Files: the reader was tried only with made-up files and with random changes to them, not with photos and documents of many real devices and programs | v1 |
| F57 | Scripts are not sandboxed. A real cage would be another one on each system ([0041](adr/0041-a-script-runs-only-as-the-user-saw-it.md)) | later |
| F58 | Scripts: results appear only when the script has ended, not one by one | later |
| F59 | Scripts: Python itself and packages outside the folder can change without a new question. A folder with links, such as a virtual environment, is refused | later |
| F60 | Scripts were tried only on Windows. Ending a whole group of processes, and which button of the question comes first, have to be tried on Linux and macOS | v1 |
| F61 | The Python helper was run only with Python 3.12 on Windows. It is written for 3.9 and newer. How it reads errors of `requests` and `httpx` was tried with look-alikes, not with the packages | v1 |
| F62 | The helper, template and examples are only in the project, not in the installer. Whoever installs the app has to get them from there | v1 |
| F63 | Graphs from Maltego were tried only with made-up files, built after public programs that write them. A file saved by a real Maltego has to be tried | v1 |
| F64 | `.mtgl`, how newer versions of Maltego save, cannot be read. The app says how to export the graph instead | later |
| F65 | Graphs from Maltego: bookmarks, colours, line styles, pictures, attached files and the date of a transform are not taken over, and a newer copy of a graph adds its people a second time | later |
| F40 | Site check: the terms of the single sites were not read. Some forbid programs, and those that are off should stay so until somebody has looked | v1 |
| F41 | A site check run on many sites fills the list of lookups with one line for each. There is no summary such as "5 found, 20 not, 4 unclear" | later |
| F18 | The open "View" panel can cover nodes at the top left of the graph. Moving the graph or closing the panel helps | later |
| F66 | GraphML was never opened in a real Gephi. The names it uses were read in the source of its importer | v1 |
| F69 | What changed: that a source is more or less sure than before is not shown, and other parameters or another limit are not told apart | later |
| F70 | Captures: what they say is not searched, only their titles. WebP, long pages in several pictures and a time stamp from outside are not supported | later |
| F71 | Captures: many large pictures were never measured, neither the size of the backups nor how long opening takes | v1 |
| F72 | Browser add-on: never tried with a browser that was really connected in Settings. Both halves are tested, with a stand-in for the other one | v1 |
| F73 | Browser add-on: macOS and Linux were never tried, nor Chrome from Snap or Flatpak, which may not start our program | v1 |
| F74 | Browser add-on: it is not in the stores, so it needs "Developer mode". Firefox is not supported | v1 |
| F75 | Browser add-on: the picture shows only the visible part of a page, and a saved page does not say whether its text was only a selected part | later |
| F76 | Reports: there is no PDF button. The user prints the HTML file in a browser | later |
| F77 | Reports: names are found in Ukrainian and English word forms and in the spelling of the case. Another Latin spelling or a nickname is not found, and names in a screenshot never are | v1 |
| F78 | Reports: a case has one report. Notes and tags of entities are not in it | later |
| F79 | Reports: the Ukrainian words for likelihood were chosen by us. Somebody who writes such reports should check them | v1 |

## 5. Known limits we accept for now

These are described where they were decided: withdrawn data stays in the case file until the case is deleted ([0005](adr/0005-claims-decide-what-is-visible.md)), a public name can lead into the network behind a proxy ([0009](adr/0009-one-route-for-every-request.md)), two programs on one library do not see each other's requests ([0011](adr/0011-the-library-remembers-recent-requests.md)), a case with over 64 MB of replies and captures exports only without them ([0020](adr/0020-json-is-a-whole-case-csv-is-a-table.md)).
