# Decision records

One short page per lasting technical decision: why, what, and what it costs. An accepted record is not rewritten; a new one replaces it.

| Record | Decision | Status |
|---|---|---|
| [0001](0001-graph-with-sigma-4.md) | Draw the graph with sigma.js 4 | Accepted |
| [0002](0002-sources-as-data.md) | Describe sources as data, without an expression language | Accepted |
| [0003](0003-case-password-with-sqlite3mc.md) | Protect cases with SQLite3 Multiple Ciphers, not SQLCipher | Accepted on Windows: Linux and macOS not tested yet |
| [0004](0004-typed-contract-with-ts-rs.md) | Generate TypeScript types with ts-rs | Accepted |
| [0005](0005-claims-decide-what-is-visible.md) | Claims decide what a case shows | Accepted |
| [0006](0006-limits-per-request-progress-by-asking.md) | Limits apply to requests, and shells ask for progress | Accepted |
| [0007](0007-one-library-for-all-sources.md) | Keep all sources in one library, defaults included | Accepted |
| [0008](0008-the-engine-decides-where-keys-go.md) | Let the engine decide where keys and requests may go | Accepted |
| [0009](0009-one-route-for-every-request.md) | One route for every request, and none if it fails | Accepted |
| [0010](0010-the-main-graph-shows-the-whole-case.md) | The main graph shows the whole case, other graphs what is put into them | Accepted |
| [0011](0011-the-library-remembers-recent-requests.md) | The library remembers recent requests | Accepted |
| [0012](0012-every-reply-becomes-one-tree.md) | Every reply becomes one tree, read with JSONPath | Accepted |
| [0013](0013-folders-in-category-names.md) | A slash in a category name makes a folder | Accepted |
| [0014](0014-signed-packs-compared-field-by-field.md) | Default sources are updated with signed packs, compared field by field | Accepted |
| [0015](0015-words-in-a-reply-can-mean-failure.md) | Words in a reply can mean that a lookup failed | Accepted |
| [0016](0016-records-say-what-is-shared-and-what-is-a-verdict.md) | A record says what is shown to others and what is a verdict | Accepted |
| [0017](0017-a-property-marks-what-many-use.md) | A property marks what many use | Accepted |
| [0018](0018-recipes-are-data-and-run-ordinary-lookups.md) | Recipes are data and run ordinary lookups | Accepted |
| [0019](0019-a-password-protects-the-case-and-its-backups.md) | A password protects the case and its backups | Accepted |
| [0020](0020-json-is-a-whole-case-csv-is-a-table.md) | JSON holds a whole case, CSV holds a table | Accepted |
| [0021](0021-what-you-read-on-a-page-is-a-lookup.md) | What you read on a page is a lookup of its own | Accepted |
| [0022](0022-the-alpha-is-an-unsigned-installer-for-one-user.md) | The alpha is an unsigned installer for one user | Accepted |
| [0023](0023-a-connection-is-the-shortest-or-a-firmer-way.md) | A connection is the shortest way, or a longer one that is firmer | Accepted |
| [0024](0024-a-chosen-time-hides-only-what-is-dated-elsewhere.md) | A chosen time hides only what is dated elsewhere | Accepted |
| [0025](0025-an-insight-is-a-rule-over-shared-neighbours.md) | An insight is a rule over shared neighbours, and stays dismissed | Accepted |
| [0026](0026-a-place-is-never-more-exact-than-stated.md) | A place is never drawn more exactly than somebody stated | Accepted |
| [0027](0027-detailed-map-pictures-need-a-yes.md) | Detailed map pictures need a yes, and are forgotten after a no | Accepted |
| [0028](0028-colours-and-sizes-say-one-thing-each.md) | Colours and sizes say one thing each, and the legend says what | Accepted |
| [0029](0029-the-user-says-who-is-meant.md) | The user says who is meant before anything is saved | Accepted |
| [0030](0030-contact-details-are-kept-like-a-key.md) | Contact details are kept like a key, and register numbers are written in one way | Accepted |
| [0031](0031-lists-are-downloaded-and-searched-here.md) | Lists are downloaded whole and searched on this computer | Accepted |
| [0032](0032-a-name-on-a-list-is-only-a-possible-match.md) | A name on a list is only a possible match, and says why | Accepted |
| [0033](0033-the-app-suggests-and-the-user-merges.md) | The app points out who may be the same, and the user merges | Accepted |
| [0034](0034-shares-are-shown-as-stated.md) | Shares are evidence of a link, and are shown as they are stated | Accepted |
| [0035](0035-a-found-account-is-asked-for-twice.md) | A found account is checked against a name that nobody has | Accepted |
| [0036](0036-default-sources-can-arrive-switched-off.md) | Default sources can arrive switched off, and the site list does | Accepted |
| [0037](0037-profiles-are-what-an-account-says.md) | A profile is what an account says about itself | Accepted |
| [0038](0038-phone-numbers-are-read-on-this-computer.md) | Phone numbers are read on this computer, from the official numbering plans | Accepted |
| [0039](0039-two-accounts-can-have-one-owner.md) | Two accounts are never merged, they can have one owner | Accepted |
| [0040](0040-files-are-read-by-a-second-copy-of-the-app.md) | Files are read by a second copy of the app, and the user picks what is kept | Accepted |
| [0041](0041-a-script-runs-only-as-the-user-saw-it.md) | A script runs only as the user saw it, and it is not sandboxed | Accepted |
| [0042](0042-the-python-helper-is-one-file-in-the-folder.md) | The Python helper is one file that lies in the folder of the script | Accepted |
| [0043](0043-a-graph-from-elsewhere-is-imported-without-evidence.md) | A graph from elsewhere is imported as possible and without evidence | Accepted |
| [0044](0044-graphml-says-what-a-graph-shows-png-how-it-looks.md) | GraphML says what a graph shows, PNG how it looks | Accepted |
| [0045](0045-gone-is-said-only-after-a-complete-answer.md) | "No longer named" is said only after a complete answer | Accepted |
| [0046](0046-a-capture-is-kept-in-the-case-with-a-hash-anyone-can-check.md) | A capture is kept in the case, with a hash that anyone can check | Accepted |
| [0047](0047-a-browser-only-hands-a-page-over.md) | A browser only hands a page over | Accepted |
| [0048](0048-what-is-left-out-of-a-report-never-reaches-the-page.md) | What is left out of a report never reaches the page | Accepted |
| [0049](0049-installers-are-built-on-github-from-a-tag.md) | Installers are built on GitHub from a tag | Accepted |
| [0050](0050-the-app-names-a-newer-version-but-never-installs-it.md) | The app names a newer version, but never installs it | Accepted |
| [0051](0051-an-address-from-a-source-opens-after-a-look.md) | An address from a source opens after a look | Accepted |
| [0052](0052-recipes-and-rules-are-kept-and-shared-like-sources.md) | Recipes and rules are kept and shared like sources | Accepted |
| [0053](0053-packs-also-carry-recipes-and-rules.md) | Packs also carry recipes and rules | Accepted |
| [0054](0054-a-date-is-only-as-exact-as-it-is-known.md) | A date is only as exact as it is known | Accepted |
| [0055](0055-a-number-of-a-register-can-be-followed.md) | A number of a register can be followed | Accepted |
| [0056](0056-requests-are-also-counted-for-the-key.md) | Requests are also counted for the key | Accepted |
| [0057](0057-other-names-count-once.md) | Other names count once, and letters we cannot read are said | Accepted |
| [0058](0058-templates-are-part-of-the-app.md) | Script templates are part of the app, and the system asks for the folder | Accepted |

To add one, copy [template.md](template.md) to the next number and add a row here. Status is one of: proposed, accepted, rejected, replaced by NNNN.
