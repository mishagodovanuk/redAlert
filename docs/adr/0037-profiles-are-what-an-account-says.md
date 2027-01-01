# 0037. A profile is what an account says about itself

- **Status:** accepted
- **Date:** 2026-12-31

## Why a decision is needed

GitHub, Bluesky and Mastodon tell anybody what an account shows in public: a name, a text, links. These links are how accounts of one person are found, so they must be read well, and nothing they say may look more certain than it is. Four things did not fit into a source record yet: one account has several spellings of its address, a Mastodon server is a part of the name, Bluesky uses one status for "unknown" and "suspended", and GitHub needs a second request for the links.

## Decision

- **Three ordinary sources.** They take a username or an account, and Bluesky also a domain, because a domain can be a name there. No provider is named in the code.
- **What is certain and what is not.** That the profile says something is confirmed: we read it. That a username belongs to the person who is looked for stays "possible". A domain as a Bluesky name is confirmed, because its owner had to prove it. No person is made from a profile, and nothing is merged.
- **"Linked both ways" is a link of its own.** Mastodon looks for a link back on the pages that a profile lists. If it is there, whoever runs the page agreed. Every other link only says that the profile lists something.
- **An account has one spelling.** For the type "account", `www.` and a slash at the end are left out. Letter case stays, because some sites need it. The records write it small for sites where it means nothing.
- **Known profile pages become accounts,** other links become web addresses. The records hold the list of such pages, so it can be edited.
- **Parts of a value have names.** A group with a name in the pattern of the input, such as `(?P<host>…)`, can be used as `{{input.host}}`. A request whose part is missing is not sent.
- **A server that is named in the value makes a source active,** so the app asks first. A small server can belong to the very person. The check of the record insists on it, and the protection of local addresses holds as always.
- **The words of a reply can explain a refusal** with a status from 400 to 499, but never turn it into an answer. So "Profile not found" is "nothing found", and a suspended account is "could not check".
- **A later request can go on from what an earlier one found,** if that rule was about the whole reply. The links of the second GitHub reply start at the account and not at the username.

## Options considered

- **Make a person from each profile:** the name is whatever somebody typed. Two profiles would become two persons, or one wrong one.
- **Ask mastodon.social about every server:** it knows only accounts that it has met. "Not found" there would often be wrong.
- **Write the servers and pages into the code:** faster to do, but then a user could not add a fourth network in the same way.
- **Count status 400 as "nothing found" for Bluesky:** a suspended account would look as if it had never existed.
- **Keep pictures, numbers of followers and pronouns:** they help little and say more about a person than needed.

## How we know it works

Made-up replies in `fixtures/{github,bluesky,mastodon}` with the expected results in `fixtures/cases.json`, and tests in `apps/cli/tests/sources.rs`, `apps/cli/tests/sources/sites.rs` and `crates/kinds/src/template.rs`. On 31 December 2026 each source was asked for real about accounts of projects and about a made-up name: [result](../sources.md#github-bluesky-and-mastodon-profiles).

## Consequences

- Whoever adds an account by hand with capital letters gets a second node beside the one from a lookup.
- A Mastodon name looks like an email address. The app cannot tell them apart, so the user has to choose "username".
- Servers that run other software, or do not answer strangers, end as "could not check" or "nothing found".
- Twitter addresses are written as x.com, so what was listed years ago meets what is listed today.
