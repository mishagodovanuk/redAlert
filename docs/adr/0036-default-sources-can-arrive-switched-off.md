# 0036. Default sources can arrive switched off, and the site list does

- **Status:** accepted
- **Date:** 2026-12-31

## Why a decision is needed

The Sherlock project keeps a list of 595 sites that have a page per username, under the MIT licence. As sources they would all run whenever somebody checks a name. That is over 600 requests, many to sites that refuse programs. Some of the sites are for adults or say something private about a person. Until now, every default source was switched on when it arrived.

## Decision

- **A pack names the sources that arrive switched off.** The ids stand in `sources/off.json`, beside the records and not in them: it is about how they are handed out, not about what they do. This holds for new sources, for updates and for those that come back out of the trash. A source that is already there stays as the user has it. The window with the updates says which ones arrive switched off.
- **`tools/import-sherlock.mjs` makes one "Site check" per site** from one fixed version of the list. What people decided stands in `tools/sherlock/review.json`: categories, names, what is left out and why, and what is on. The tool writes nothing while a site has no decision. It never asks the sites.
- **On from the start: 29 sites** that offer data for programs or are known to answer an unknown name with "not found". This was a first choice from the list alone. Tested for real on 31 December 2026, 28 stayed on; Last.fm shows a captcha to programs and is off ([result](../sources.md#sherlock)).
- **Never on from the start:** the categories "Adults only" and "Sensitive". A test holds this.
- **Left out:** 12 entries, such as sites without a place for the name in the address, a search in stolen passwords, a dating site, a health site, and one that needs somebody else's key.
- **We do not take over pretence.** The list sends some sites the name of a browser, or cookies that say a person agreed to something or is human. Those are dropped, even if the site then refuses.
- **In the menu they are one entry, "Check username",** on all sites that are on or on one group of them. "Choose more sites…" opens the rest in "Sources", where whole groups can be switched on. A search in the menu still finds single sites.

## Options considered

- **A field in each record:** the form would show something that means nothing after the first day, and a copy or an export would carry it along.
- **A recipe with all sites:** a recipe holds at most 20 sources in a step, and a newly switched-on site would be missing from it.
- **One source that holds all sites:** a single site could then not be edited, tested, switched off or replaced like every other source.
- **Rules for names with "but not" (lookaheads):** our engine leaves them out, because their running time can explode. The 14 rules that it could not read were rewritten by hand, some a little wider than before. A name that is let through by mistake is then answered by the site itself.

## Consequences

- The library has about 1,500 sources. Setting it up takes longer, and a pack is larger.
- A list says what was true when somebody last looked. A site that was not tested can be wrong in both directions: "finds anybody" is caught by the second question, "finds nobody" is not ([0035](0035-a-found-account-is-asked-for-twice.md)).
- A site that is off by default is found only by who looks for it.
