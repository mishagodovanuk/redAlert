# 0053. Packs also carry recipes and rules

- **Status:** accepted
- **Date:** 2027-01-01

## Why a decision is needed

Packs brought only sources ([0014](0014-signed-packs-compared-field-by-field.md)). A new default recipe or rule, or a corrected one, reached only new libraries, not even those of people who installed a newer app.

## Decision

- **One pack holds all three,** under one signature and one number. Apps from before this change read its sources and ignore the rest.
- **The same comparison as for sources:** as handed out, now, and new. Unchanged ones are offered whole, edited ones by field, deleted ones not at all, also after they were deleted for good.
- **One choice is taken as a whole or not at all,** across all three. Each update is a version in the history.
- **A recipe that asks a source that is not here says so,** unless that source is chosen in the same window.
- **The app that is installed counts as a pack,** so what a new version brings is offered the same way.

## Options considered

- **A pack for each kind:** three numbers and three signatures, and a recipe could arrive long before its sources.
- **Take a source together with its recipe:** the user would get a source that they did not choose.

## Consequences

- Libraries from before this change get the recipes and rules of the app as the form that was handed out. None had changed until then.
- The list of steps in a recipe is one field. Who edited it takes the new one whole or not at all.
