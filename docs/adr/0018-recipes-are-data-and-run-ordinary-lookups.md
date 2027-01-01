# 0018. Recipes are data and run ordinary lookups

- **Status:** accepted
- **Date:** 2026-12-30

## Why a decision is needed

A recipe such as "Domain overview" does several lookups in a row, each step with what the step before found. One click can lead to many requests, so the user has to know the most there can be, and has to be able to stop it. Recipes of the user must be able to do all that ours do.

## Decision

**A recipe is a record in the library:** a name, a description in any language, the types it starts from, and one to four steps. A step names its sources, the types it takes from the step before, and the most entities it looks up (1 to 50). The defaults are YAML files in `recipes/`; once loaded they are edited and deleted like any other.

- **The plan comes from the engine, without a request.** It counts requests as sources × most entities, names the sources that are left out and why, and ends before the first step that could ask nobody. The app always shows it before the start.
- **A step never looks up more than its limit.** Results are taken from the sources in turn, so one with many results does not push out the others. How many were left is shown.
- **Each lookup is an ordinary job**, with the same limits, evidence, cache and errors. The recipe only starts them, waits, and picks what comes next. One source that fails does not stop the others.
- **It does not go on from what many use** ([0017](0017-a-property-marks-what-many-use.md)), except from the start, which the user chose.
- **No entity is looked up twice** in one recipe, unless the same step names several sources.
- Stopping a recipe or closing the case stops all its lookups. What they found stays, and each lookup can be undone.

## Options considered

- **Recipes in the UI:** the command line and later shells could not run them, and a closed window would leave one half done.
- **Free depth ("follow everything"):** no honest number of requests could be shown.
- **Conditions and branches:** a small programming language, which was ruled out for sources too.
- **A recipe as one undo step:** each lookup is already one, and a user may want to keep some of them.

## Evidence

`a_recipe_*` in `crates/store/tests/runs.rs` (limit, stopping, closing the case, nodes that many use, failing sources), the recipe cases in `crates/api/contract-cases.json` (a key added while the app runs), two steps in `tools/check-desktop.mjs`. On 30 December 2026 "Domain overview" ran once for real on `example.com` without a key: 11 lookups in 28 seconds, all answered.

## Consequences

- **"At most" does not count repeats after a failure**, nor a stand-in for a source that is down. The dialog says so.
- A deleted recipe can be brought back right after, and a default one at any time as the user left it. There is no trash and no history for recipes yet.
- Signed packs do not bring new default recipes yet, and recipes cannot be exported.
- On a site behind a content network, "Domain overview" often ends after the second step, because its addresses are marked. That is meant.
