# Stage 1: safe writing

Approved 2026-12-22. Part of [the roadmap](00-roadmap.md).

**Goal:** change chosen cells in a copy of a large macro workbook (pivot tables, queries, macros)
and save a new file that Excel opens without a repair message.

## How it works

1. An `.xlsx`/`.xlsm` file is a zip package of parts. Only the parts of the sheets with changed
   cells are edited; every other part is copied over in its compressed form, unread.
2. `fullCalcOnLoad` is set in the workbook part, so Excel recalculates everything on opening.
   Cached results would otherwise be stale.
3. A changed cell keeps its style. A new cell takes its row's style, else its column's.
4. Text is written as an inline string, so the shared string table stays untouched. Excel moves
   it there on its next save.

It writes numbers and text and clears cells. It never moves or deletes rows.

## Refusals

Nothing is saved, and the message names the cause, when:

- a target cell holds a formula, or lies in the range of an array formula or data table
- the sheet does not exist, or one cell is given twice
- the file is encrypted, digitally signed or damaged
- the output file already exists

## Crates

- `soda-excel`: works on bytes (`zip`, `quick-xml`); also compares two packages part by part.
- `xtask`: `check`, and `try-write` as the manual test command until there is an app window.

## Tests

- Synthetic workbooks only: every refusal, new cells and rows in the right place, 1,000 random
  edits that leave everything else unchanged, and an independent reader (`calamine`) for results.
- By hand: a copy of the real workbook, opened in Excel; pivot, macro, query refresh, results.

## Known limits

- Writing over a table's header cell or into a pivot table is not detected. No planned target
  is one.
