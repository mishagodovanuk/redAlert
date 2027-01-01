# Related projects

Ideas taken from other projects, at the versions below. **No code was copied.**

| Project | Version | Licence |
|---|---|---|
| Spacedrive | `628114d` | Apache-2.0 |
| Flowsint | `83ec97e` | Apache-2.0 |
| Nuclei | `42800df` | MIT |
| Bruno | `1dead90` | MIT |
| sigma.js | `51f8818` | MIT |
| FollowTheMoney | `f39a481` | MIT |

## Spacedrive: one Rust core, many shells
- **Adopt:** a small `Transport` interface in the TypeScript client, so screens never know which shell they run in.
- **Adopt:** "validate" and "preview" take exactly the same input as the operation itself. What the user approved is then what runs. Errors stop it, warnings only inform.
- **Leave out:** the background service, separate traits per operation type and registration macros. Too much for our size.

## Flowsint: the closest OSINT tool
- **Adopt:** each lookup states its input and output type, which is how the right-click menu knows what to offer.
- **Avoid:** one Python class per provider. Adding or fixing a source there needs a programmer. This is the difference we are building.
- **Leave out:** its leaked-data lookups, because of our privacy rules.

## Nuclei: requests and matching in YAML
- **Adopt:** separate "did it work" (status, words, pattern) from "what to take out". Name the part of the reply a rule looks at.
- **Adopt:** a value can be marked internal: used by the next request, not shown as a result.
- **Avoid:** its many matcher types and its expression language (DSL). See [ADR 0002](adr/0002-sources-as-data.md).

## Bruno: editing API requests
- **Adopt:** paste a cURL command to fill a request. Its option list is a good checklist: headers, data, JSON, forms, user, cookies, GET data, compressed. Shell escapes need care.
- **Adopt:** secrets are kept apart from the shareable request file.
- **Change:** it keeps encrypted secrets in its own file. We use the system keychain.

## sigma.js: drawing the graph
- **Adopt:** version 4 with its layers for icons, dashes and maps. See [ADR 0001](adr/0001-graph-with-sigma-4.md).

## FollowTheMoney: people, companies, ownership
- **Adopt:** one record per statement with its dataset and first and last seen dates. This supports our claims model.
- **Adopt:** a merge gives statements a shared "canonical" id and keeps the original id, so it can be reversed.
- **Adopt:** ownership is a link with its own fields: percentage, role, start and end date, and direct, indirect or beneficial.
- **Consider in M6:** export in its format, so data can move to tools that read it.
