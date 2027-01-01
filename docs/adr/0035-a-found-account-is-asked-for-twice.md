# 0035. A found account is checked against a name that nobody has

- **Status:** accepted
- **Date:** 2026-12-31

## Why a decision is needed

Hundreds of sites have a page per username, so a request can show whether a name is taken there. No two sites say "there is no such person" in the same way: some with a status, some with words on a page, some by sending the visitor elsewhere. Sites change this without notice. Many show a sign-in page or a riddle to programs, whatever the name. A wrong "this person has an account here" can harm somebody.

## Decision

- **A new kind of source, "Site check".** One record per site, with the page of the account, the request, and how the site says that it does not know a name. Defaults and the user's own are the same. No site is named in the code.
- **Three ways to say no**, which can be combined: a status (404 and 410 always, others by the record), a text on the page, being sent to another page. A record can also name texts that only a real account has.
- **Whoever finds a name is asked again, for a name that nobody has.** The app makes one up at random that fits the pattern of the site. If the site finds that too, the lookup ends as "could not check" and nothing is added. A record can name such a name itself, for sites where the app cannot make one up. Without one, the record is refused.
- **A refusal is never "no account".** A status such as 403, a riddle that asks whether a person is there, or a page that fits neither the texts for "yes" nor those for "no" is "could not check". Riddles are never solved or avoided, and the app does not pretend to be a browser.
- **A name that the site does not allow is not sent.** This is the pattern that every source can have.
- **Only usernames.** Whether an email address or phone number is registered somewhere is not checked, so the kind refuses other types.
- **The result is an account, at most "possible".** The same name on two sites is no proof of one person. The defaults say "possible", and only the user confirms.
- **Evidence** is the address and status in the end, the hash and size of the whole page, its first 65,536 characters, and the made-up name that was not found.

## Options considered

- **Test each site with a made-up name first:** one more request for every site. Asking only after a hit costs nothing for the many sites that say no.
- **Remember for a day that a site can be believed:** saves requests, but a site can start to show riddles at any minute.
- **A fixed made-up name:** somebody could register it everywhere, and every site would look broken.
- **Only ask for the header of a page:** less data, but a riddle cannot be told from a page without reading it.
- **Extend "HTTP API" instead of a new kind:** its form would grow by fields that make sense only here, and the second question would be a switch that somebody forgets.

## Evidence

Tests in `apps/cli/tests/sources/sites.rs` (made-up sites, each way to say no, refusals, a site that finds everybody) and `crates/kinds/src/site.rs`. The window check makes such a source through the form and tests it.

## Consequences

- Two requests for each account that is found, one for each that is not.
- A site that wrongly says "no" to everybody is not noticed in a lookup. The import of the site list has to test for this with an account that is known to exist.
- A site is lost for a lookup if it answers the first request and refuses the second.
