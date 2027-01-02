# Default sources: terms and limits

What we read before shipping each default source, checked on 29 December 2026. Terms change, so read them yourself before heavy or commercial use. The limits below are in the record, where you can edit them.

| Source | What its owner says | Limits in the record | Marked non-commercial |
|---|---|---|---|
| **DNS** | Nothing to accept: your own name server is asked | 20 a second | No |
| **RDAP** | Each registry has its own terms, see below | 2 a second, 30 a minute | Yes, because of ARIN |
| **crt.sh** | No published terms or limits for automatic use | 5 a minute, one at a time | No, but unclear |
| **Cert Spotter** | Without an account: "a limited number of queries per hour", for personal or evaluation use | 1 a second, 10 an hour | Yes |
| **RIPEstat** | At most 8 requests at once; register for regular use above 1,000 a day; commercial use only with written permission | 4 a second, 1,000 a day, one at a time | Yes |
| **IP location (GeoLite2)** | Data of MaxMind, passed on by RIPEstat: the same limits as RIPEstat, and the licence of MaxMind for anything but internal use | 4 a second, 1,000 a day | Yes |
| **Shodan InternetDB** | "Free for non-commercial use"; no limits published | 1 a second | Yes |
| **Wayback Machine** | No limits published; asks programs to obey 429 replies and to pause | 6 a minute, one at a time | No, but unclear |
| **urlscan.io** | Without a key 30 a minute, 100 an hour, 500 a day; commercial use only with written permission | The same | Yes |
| **URLhaus, ThreatFox, MalwareBazaar** | Free for not-for-profit use within limits that are not published | 1 a second, 30 a minute each | Yes |
| **VirusTotal** | 4 a minute, 500 a day; not for commercial products or services | The same | Yes |
| **AbuseIPDB** | 1,000 addresses and 100 blocks a day; free plan for personal, non-commercial projects | 1 a second, 1,000 a day | Yes |
| **GLEIF** | The data is free to use for any purpose (CC0); no limit found, see below | 1 a second, 30 a minute | No |
| **Wikidata** | The data is free to use for any purpose (CC0); new query service about 240 a minute, not final | 2 a second, 60 a minute | No |
| **SEC EDGAR** | At most 10 a second; every request must name who asks, with an email address | 2 a second, 60 a minute | No |
| **UK Companies House** | 600 requests in 5 minutes; whoever goes over it regularly can be shut out | 2 a second, 100 a minute | No, but unclear |
| **GitHub profile** | 60 requests an hour without a key, 5,000 with one; no spam and no selling of personal information | 1 a second, 60 an hour | No |
| **Bluesky profile** | Limits and rules for developers could not be read, see below | 1 a second, 60 a minute | No, but unclear |
| **Mastodon profile** | 300 requests in 5 minutes for each address; every server has its own terms | 1 a second, 30 a minute | No, but unclear |
| **Gravatar profile** | 100 requests an hour without a key, 1,000 with one | 1 a second, 100 an hour | No |
| **Phone number** | Nobody is asked. The data is free to use (Apache-2.0) | None needed | No |

## RDAP
- **Server lists (IANA):** [public domain](https://www.iana.org/help/licensing-terms). RFC 9224 asks programs to keep the lists instead of fetching them for each lookup, so we keep them for a day.
- **Verisign (.com, .net):** lawful purposes only; high-volume automated queries are forbidden.
- **RIPE NCC:** reasonable use, at most 1,000 sets of personal data a day from one address, and 3 connections at once.
- **ARIN:** not as part of a commercial service or product, and no republishing.
- Other registries were not read one by one.
- **Seen in replies:** the registry of .org answers 400 instead of 404 for a host name inside a domain, and RIPE writes 1970-01-01 when it does not know a date. The record handles both.

## crt.sh
A [question in its forum](https://groups.google.com/g/crtsh/c/y1OaPgk82yk) mentions 5 requests a minute and the general website terms of its operator, which restrict robots. It had no official answer when we looked. The service is often overloaded, so Cert Spotter takes over when it is down.

**Short serial numbers:** some old certificates have numbers such as `1000`, which many others share. Those would join domains that have nothing in common, so the record makes a certificate only from 16 digits on, and links the names of others to the domain directly.

## Cert Spotter
[API](https://sslmate.com/help/reference/ct_search_api_v1), [terms](https://sslmate.com/policies/tos). Its replies come in pages. One lookup reads up to three, and each counts as a request.

The next four were read on 30 December 2026.

## RIPEstat
[Documentation](https://stat.ripe.net/docs/data-api/ripestat-data-api), [terms](https://www.ripe.net/about-us/legal/ripestat-service-terms-and-conditions). Its data must not be repackaged or passed on as a product. Whoever publishes research has to name the RIPE NCC and tell them. Programs in regular use can send an identifier (`sourceapp`) and tell the RIPE NCC about it by mail. We send none yet; decide this before the first release.

When it knows nothing, it answers with empty lists and status 200.

## IP location (GeoLite2)
[Documentation](https://stat.ripe.net/docs/data-api/api-endpoints/maxmind-geo-lite), [licence of MaxMind](https://www.maxmind.com/en/geolite2/eula). RIPEstat passes on what MaxMind estimates, so the record names MaxMind as the origin. RIPEstat tells everyone who uses it for more than internal projects to read the licence of MaxMind. **Not read yet:** that licence itself.

- If no city is known, the reply holds the middle of the country. The record then adds the country only.
- All addresses of a city share one pair of coordinates. The record marks it as used by many, so it connects nobody.

## Shodan InternetDB
[Its page](https://internetdb.shodan.io/). Renewed once a week. Weaknesses come from version numbers, not from tests, so the record marks them as "possible".
- The tag `cdn` marks an address as used by many. Checked on 30 December 2026 with one public address of a content network. The tag `cloud` does not: a rented server usually has one user at a time.

## Wayback Machine
[Documentation](https://github.com/internetarchive/wayback/blob/master/wayback-cdx-server/README.md), [advice for programs](https://archive.org/developers/bots.html). **Not read:** its terms of use, because the page did not load as text.

**Not confirmed yet:** on 30 December 2026 the service was overloaded, and later that day it refused a request of ours as suspected automatic traffic (429). Small searches for one domain answered after 30 to 45 seconds, so the form of the reply is known, but every full lookup from the app ended with "not reachable". Try it again with `pnpm check:live` before the first release.

## urlscan.io
[Search](https://urlscan.io/docs/search/), [quotas](https://urlscan.io/user/quotas/), [terms](https://urlscan.io/terms/) of July 2020. The record only searches. It never submits a scan, because a public scan shows everyone what you are looking at. The terms forbid building a database from its content.

The next five were also read on 30 December 2026. All need a free key, which you enter under "Keys". **None of them has been tried with a real key yet.** What is confirmed is how each one refuses a request without a key. The rest follows their documentation and is tested with made-up replies.

The pages to get a key open from the Keys screen. Those of abuse.ch and urlscan.io answered. VirusTotal and AbuseIPDB refuse automatic requests, so **their two addresses are not confirmed**. To try a key, the app asks about `example.com`, the EICAR test file or the public name server 8.8.8.8.

## URLhaus, ThreatFox and MalwareBazaar (abuse.ch)
[Terms](https://abuse.ch/terms-of-use/), last updated 21 October 2026; [ThreatFox API](https://threatfox.abuse.ch/api/), [MalwareBazaar API](https://bazaar.abuse.ch/api/), [keys](https://auth.abuse.ch/).
- **Use:** "not-for-profit purposes", with limits on the number of queries that are not published. Companies may need a paid subscription. High-volume automatic use and using the data to train or improve AI products are forbidden.
- **ThreatFox** leaves out reports older than six months. Its search finds every entry that holds the text, so `192.0.2.7` also finds `192.0.2.70`. The record keeps only what belongs to the value. SHA-1 hashes are not accepted, by URLhaus neither.
- **URLhaus, not confirmed:** its documentation was not reachable (errors 502 and 503). Addresses, parameters and the words `ok` and `no_results` come from its [own example scripts](https://github.com/abusech/URLhaus), the main fields from the [module of MISP](https://github.com/MISP/misp-modules). The fields for dates, status, threat, tags, file type and malware name still have to be compared with the documentation.
- **Not confirmed either:** the word for a wrong key, and the word ThreatFox uses when it finds nothing. A word that the record does not know shows as "could not check", never as "nothing found".
- The app only asks for hashes and indicators. It never sends or downloads a file.
- All three use one key. The app counts their requests together ([0056](adr/0056-requests-are-also-counted-for-the-key.md)). Whether the provider does is not stated, and it can be turned off at the key.

## VirusTotal
[Limits](https://docs.virustotal.com/reference/public-vs-premium-api): 500 requests a day and 4 a minute; not in commercial products or services. **Not read:** its terms of service, because the page came without text. Read them before the first release.
- **What you look up is not private.** Its documentation says that any indicator queried through the API "will be scanned and added to the VirusTotal dataset", and asks not to query anything confidential. The record names both types as shared, so the app asks before such a lookup.
- Looking up a domain or address takes two requests, so two lookups a minute fit into the limit. The second one reads the first 40 addresses or names. If there are more, the lookup ends as "partly done".

## AbuseIPDB
[Documentation](https://docs.abuseipdb.com/), [terms](https://www.abuseipdb.com/legal) of 15 March 2023. The free plan is for "non-commercial personal projects": 1,000 addresses and 100 blocks a day, blocks up to /24, reports of up to 30 days for blocks. One account per person. The terms forbid copying and republishing its data; what that means for reports with single results is unclear, so ask them before you publish any.
- The record does not ask for the comments of the reports, because they can hold personal data.
- A score of 0 means no reason for suspicion. It does not mean "safe".
- **Not confirmed:** how it names content networks. The record marks an address as used by many if the kind of use contains "content delivery" or "CDN".

## GLEIF
[Terms](https://www.gleif.org/en/meta/lei-data-terms-of-use), read on 30 December 2026: the LEI data is under CC0, comes "as is", and using it must not look as if GLEIF supports you.
- **Not confirmed:** the limit of the service. Its [documentation](https://www.gleif.org/en/lei-data/gleif-api) is a page that programs cannot read. Others report 60 requests a minute, so the record stays at half of that.
- **Parent means accounts, not shares.** A parent company is one that includes the other in its accounts, as the company itself reports. The register names no shareholders and no people. A company without a parent usually says why.
- One lookup takes up to ten requests: the entry, the parents, since when each of them is one, the reason for having none, and up to 200 subsidiaries.
- **Numbers:** takes the LEI, gives the LEI of parents and subsidiaries, and the number in UK Companies House for British companies.
- Tried once for real, only on GLEIF's own entry. The British number was tested only with a made-up reply.

## Wikidata
[Licence](https://www.wikidata.org/wiki/Wikidata:Licensing), read on 30 December 2026: the data is under CC0. Anybody can edit it, so it is a hint and no register.
- **Two services:** the search of the site, and the [query service](https://www.wikidata.org/wiki/Wikidata:SPARQL_query_service). The record uses the new address of the second one (`query-next`), because the old one is switched off on 30 June 2027. Its limits are not final yet.
- **Not met yet:** their rules ask programs to give a contact address, and say that others may be blocked without notice. We send only the name of the app (F15 in [gaps.md](gaps.md)).
- **Dates:** many are known only to the month or year. Every date is taken only as exactly as it is known, also the ends of a period. One known only to the decade is left out of a period.
- One lookup is one request and gives at most 1,000 rows.
- **Numbers:** takes its own, gives the LEI and the numbers in UK Companies House and at the SEC. Anybody can edit them, so check the name of what the register returns.
- Tried once for real, only on the entry of the Wikimedia Foundation, which runs it.

## SEC EDGAR
[Rules](https://www.sec.gov/os/accessing-edgar-data), read on 30 December 2026: public information, free, at most 10 requests a second for each user. A request that does not name a person or company with an email address is refused.
- **Your contact details are kept like a key** ([0030](adr/0030-contact-details-are-kept-like-a-key.md)): in the keychain, sent only to `www.sec.gov` and `data.sec.gov`, left out of exports. We ship none.
- **The search** loads the list of listed companies and looks through it on this computer. The name is not sent. Companies that are not on a stock exchange are not found.
- **Numbers:** takes its own (CIK), gives the LEI if the company stated one.
- **Only the head of the record is read:** the date of the last filing and a link to the list, not each filing. Directors and owners are only inside the filings.
- **Not confirmed:** it was never asked for real, because that needs contact details. The made-up replies follow its documentation.

## UK Companies House
[Guidelines](https://developer.company-information.service.gov.uk/developer-guidelines), read on 30 December 2026: 600 requests in 5 minutes. A free key needs an account. We found no page that says what the data may be used for.
- **Personal data:** the record leaves out addresses and nationalities of people. The month and year of birth is kept, because without it people with the same name cannot be told apart.
- **Not checked by the register:** it holds what companies report.
- **An owner has no number,** so an owner and a director with the same name stay two entries. A person can also have several entries as a director.
- **Numbers:** takes its own, gives its own for company owners. It names no other register.
- **Company owners** are recognised by number only if they are said to be registered at Companies House.
- One lookup of a company takes five requests or more, one for each further 25 officers or owners.
- **Not confirmed:** it was never tried with a real key. The made-up replies follow its documentation.

## Downloaded lists
Each file is downloaded at most once a day, only when you use the source, and searched on your computer ([0031](adr/0031-lists-are-downloaded-and-searched-here.md)). The service never learns whom you look up. A result is always a possible match and never a compliance check ([0032](adr/0032-a-name-on-a-list-is-only-a-possible-match.md)). Everything here was read on 30 December 2026. None of these services states a limit for requests.

**US sanctions list (OFAC SDN).** The [service](https://ofac.treasury.gov/sanctions-list-service) offers the files freely.
- **Not found:** a page that says how the data may be used again.
- The office itself writes that its own search is no substitute for due diligence, and that changes to the lists can come at any time.
- Ships and aircraft are left out. Its other lists are in a second file, see the notes of the source.

**UN Security Council list.** The file is public.
- **Not read:** the terms, because the pages of the UN refuse programs.
- There is no page for a single entry, so its reference number is shown instead.

**EU financial sanctions list.** The [legal notice](https://commission.europa.eu/legal-notice_en) allows reuse under CC BY 4.0 with credit, unless something else is stated. The file is © European Union.
- **The address** works only with the word after `token`, which is part of the public link and no key. The page that describes the file was gone, so the address may change.

**CISA known exploited weaknesses.** The data is under CC0. The logo of CISA and the seal of the ministry must not be used, and we do not use them.
- A weakness that is not on this list can still be dangerous.

## OpenStreetMap map pictures
Suggested for the detailed map, which is off until you turn it on. [Rules for its tiles](https://operations.osmfoundation.org/policies/tiles/), read on 30 December 2026. The map data is © OpenStreetMap contributors, under the ODbL.
- **What the rules ask, and what we do:** a visible credit with a link; an app that names itself; the times named by the service are followed, between 7 and 30 days; an old picture is asked about before it is loaded again; no loading ahead and no saving of areas.
- **What we do not do yet:** they suggest a contact address, and a link for reporting mistakes on the map. Report those at [openstreetmap.org/fixthemap](https://www.openstreetmap.org/fixthemap).
- The service is run on donations and promises nothing. It can shut out an app at any time. You can enter another service in "Settings".

## Saved replies
`fixtures/` holds made-up replies in the format of each source. Tests use only those and never the internet. `pnpm check:live` is the exception: it asks the real sources, but only about names that exist for testing, such as `example.com`, `badssl.com` and `scanme.nmap.org`.

## OSINT Framework
906 link sources in `sources/osint-framework/` come from [OSINT Framework](https://github.com/lockfale/OSINT-Framework) (`public/arf.json`, commit `08720d5`), © 2017 Justin Nordine, MIT. The licence text is in `tools/osint-framework/LICENSE.txt` and has to be shown in the app before the first release.

- **What they do:** open a page in your browser. The app itself asks these sites nothing. 359 are offered for a value on the graph. 106 of those open directly at it; for the rest the value is copied and you paste it.
- **What we did not read:** the terms of each of these sites. They apply to you when you open the page.
- **What we checked:** the addresses that take a value, once each, with test values such as `example.com` on 29 December 2026. Most worked. Some sites were down, blocked us or showed a robot check, so those are not confirmed. On 30 December every page was asked once whether it still exists. 50 were taken out and 23 got a new address ([result](link-check.md)). 72 gave no clear answer and stayed.
- **Texts:** descriptions are in English only, taken from the directory.

**Left out on purpose:** sites that sell or show leaked data, find strangers by their face, trick or secretly watch people, help to harass them, get around logins, list dating profiles or make false identities, and copies of works without permission. Also what is closed, taken over by others, listed twice or marked as outdated. Each one and its reason is in `tools/osint-framework/review.json`.

**To take a newer version,** change the commit in `review.json` and run the importer. It shows what is new, changed or gone. `--write` saves it, and records edited by hand stay as they are.

## GitHub, Bluesky and Mastodon profiles
Read on 31 December 2026. How the records work is in [0037](adr/0037-profiles-are-what-an-account-says.md).

- **GitHub:** [users](https://docs.github.com/en/rest/users/users), [social accounts](https://docs.github.com/en/rest/users/social-accounts), [limits](https://docs.github.com/en/rest/using-the-rest-api/rate-limits-for-the-rest-api), [terms](https://docs.github.com/en/site-policy/github-terms/github-terms-of-service), [acceptable use](https://docs.github.com/en/site-policy/acceptable-use-policies/github-acceptable-use-policies). Both requests are open to anybody. Misuse of personal information is forbidden, and collected information may be used only for what its owner agreed to. **Not read:** the privacy statement that the terms refer to. Too many requests end with 403, which the record knows.
- **Bluesky:** the [terms](https://bsky.social/about/support/tos) say nothing about programs. **Not read:** the pages about limits, about the request itself and the guidelines for developers, because they loaded empty or led elsewhere. Our limit is a guess on the careful side.
- **Mastodon:** [accounts](https://docs.joinmastodon.org/methods/accounts/), [limits](https://docs.joinmastodon.org/api/rate-limits/). The page names a sign-in for this request, but mastodon.social answers without one. Other servers may not, and then the lookup ends as "could not check".
- **Tested for real on 31 December 2026** with accounts of projects (`rust-lang` and `octocat` on GitHub, `arxiv-cs-cl` and the domain `bsky.app` on Bluesky, `Mastodon@mastodon.social`) and one made-up name each. All were right. Only mastodon.social was asked, no other server.

## Phone numbers and Gravatar profiles
Read on 31 December 2026. How both work is in [0038](adr/0038-phone-numbers-are-read-on-this-computer.md).

- **Phone number:** the numbering plans are those of [libphonenumber](https://github.com/google/libphonenumber) 9.0.46, Apache-2.0. The licence is in the app. **To take a newer version,** download its `resources/PhoneNumberMetadata.xml` and run `node tools/make-phones.mjs <file> <version>`.
- **Gravatar:** [requests](https://docs.gravatar.com/rest-api/), [fingerprint](https://docs.gravatar.com/rest/hash/), [keys](https://docs.gravatar.com/rest/authentication/), [terms](https://automattic.com/tos/) and the guidelines they refer to. Nothing we read forbids looking up a public profile, and Gravatar itself says that anyone can do so with an email address. An app must have a privacy policy that is easy to find, and must not keep old data for good. **Not read:** the second half of the terms. **Not documented:** how Gravatar checks the accounts that it calls verified, and what it does with a wrong key.
- **Gravatar was tested for real on 31 December 2026** with six requests about its own addresses and a made-up one. `support@gravatar.com` has a profile; `hello@gravatar.com` and the made-up address have none. A made-up key was ignored, not refused, so the app does not offer to try one. What only a real key shows, such as pages and contact details, was seen only in made-up replies.

## Sherlock
583 site checks in `sources/sherlock/` come from the [Sherlock project](https://github.com/sherlock-project/sherlock) (`sherlock_project/resources/data.json`, commit `12ee189`), © 2019 Sherlock Project, MIT. The licence text is in `tools/sherlock/LICENSE.txt` and in the app ([0036](adr/0036-default-sources-can-arrive-switched-off.md)).

- **What they do:** ask a site whether it has a page with a username. Each site learns the name and your internet address. One request for "no", two for a hit ([0035](adr/0035-a-found-account-is-asked-for-twice.md)).
- **Switched on from the start:** 28. Everything else, and always "Adults only" and "Sensitive", waits for the user to switch it on.
- **Tested for real on 31 December 2026:** the 29 sites that were on at that time, each with one account of a project (`tools/sherlock/known.json`) and one made-up name. 24 were right about both at once. Last.fm showed a captcha for both, so it is off now. Bluesky and Codeforces say "no such name" with status 400, which the list does not mention; their records now know it. For Bluesky, Launchpad and SourceForge our example account did not exist, so another one was used. After that, all 28 were right about both, with no wrong hit. This is one name of each sort per site, so it shows that the checks work, not how often they fail.
- **Known limits:** Codeforces allows one request in two seconds ([its rules](https://codeforces.com/apiHelp)). Our record keeps to 30 a minute, but two can follow within a second. A suspended or switched-off Bluesky account is "could not check".
- **What we did not do:** ask the other 555 sites, or read the terms of single sites. Whether they still answer as the list says is unknown.
- **What we changed:** no browser name and no cookies are sent, so some sites will refuse. 14 rules for names were rewritten.
- **Left out:** 12 entries. Each one and its reason is in `tools/sherlock/review.json`.

**To take a newer version,** change the commit in `review.json` and run `node tools/import-sherlock.mjs`. It names new sites that need a decision. `--write` saves them, and records edited by hand stay as they are.
