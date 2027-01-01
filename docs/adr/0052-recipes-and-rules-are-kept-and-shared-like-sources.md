# 0052. Recipes and rules are kept and shared like sources

- **Status:** accepted
- **Date:** 2027-01-01

## Why a decision is needed

Each save of a source is a version, and a deleted one waits in the trash. Recipes and rules had neither, could not be given to anybody, and a bad edit could not be taken back ([0018](0018-recipes-are-data-and-run-ordinary-lookups.md)).

## Decision

- **Every save adds a version.** Saving without a change adds none. Going back saves the old version again as the newest, so nothing is lost by it.
- **Deleting moves to the trash,** and only from there something is deleted for good, with its versions. A default one that was deleted for good comes back in its original form with "Bring back".
- **The library was upgraded without guessing.** What was there becomes the first version, and the history says that its time was not recorded.
- **Files are YAML,** one record or several, with the same form as in `recipes/` and `rules/`. A file is checked like input in the editor; an unknown field is an error with its line.
- **An import shows first what is in the file** and only adds. One with a name that is already there is not chosen at the start, and never replaces the other.

## Options considered

- **One table for the versions of everything:** would mix sources, which keep a hash and hidden marks, with simple records.
- **Replace on the same name:** the name is no identity. Two people can give the same name to different recipes.
- **Export with the sources a recipe asks:** a source can hold a key in a field and has its own import, which switches it off at first.

## Consequences

- A recipe names its sources by their id. A source that came by import has another id here, so a recipe for it marks it as missing until the user chooses the source again.
- Signed packs do not carry recipes and rules yet.
