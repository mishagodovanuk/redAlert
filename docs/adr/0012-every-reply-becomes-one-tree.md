# 0012. Every reply becomes one tree, read with JSONPath

- **Status:** accepted
- **Date:** 2026-12-29

## Why a decision is needed

Sources answer in JSON, JSON Lines, CSV, XML, HTML or plain text. The plan named a different way to point at values for each: JSONPath, XPath, CSS selectors and column names. That means several languages to learn, check, show in the editor and keep safe, and a mapping that has to be rewritten when a source changes its format.

## Decision

Every reply is first turned into one JSON-shaped value. All rules, conditions and page marks are JSONPath, whatever the format.

- **JSON Lines** and **text** are lists of lines. **CSV** is a list of rows with named columns; the names come from the first row or from the record.
- **XML and HTML:** an element is an object. Its children are always lists, also when there is only one, so a path does not change with the number of results. Attributes are `@name`, its own text is `#text`.
- HTML is read by the rules browsers use. Nothing in it runs or loads. XML gets no outside entities and no DTD.
- Depth and the number of pieces are limited, and the text encoding a document names is respected.
- In the Test panel, clicking a value writes the path. Few people need to type one.

## Options considered

- **XPath and CSS selectors:** familiar to web developers and shorter for deep pages. They need two more engines that read hostile input, and two more kinds of rules in the editor.
- **A small language of our own:** rejected in ADR 0002.

## Evidence

`replies_of_every_format_are_read` in `apps/cli/tests/sources.rs`, tests in `crates/kinds/src/format.rs` and `packages/ui/src/sources/pick.test.ts`, and the fuzz target `formats`.

## Consequences

- One path language, one check and one editor field for all formats.
- Paths into HTML are long and break when a page is rebuilt. CSS selectors would break less often.
- `$..name` finds an element at any depth, but there is no search by class except a filter on `@class`.
- The tree needs more memory than the reply. The largest accepted reply bounds it.
