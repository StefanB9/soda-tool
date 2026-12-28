# Stage 2a: autoshipment figures

Approved 2026-12-23. Part of [the roadmap](00-roadmap.md). Supplier reports follow in stage 2b.

**Goal:** fill one quarter's autoshipment figures into a copy of the workbook from one query
result, after a review.

## Workflow

1. **Open:** the user chooses the workbook copy and the query result (CSV). "Copy
   query" puts the saved query with the right year on the clipboard.
2. **Review:** starts with the query's latest quarter, which can be changed there. A table lists every autoshipment row with its matching rule, price basis, current
   figure, new figure and change from the previous quarter.
3. **Save:** the app writes a new filled copy. The opened file stays unchanged.

## Rules

- **Input:** one row per manufacturer, main supplier and quarter, with quantity and three totals:
  sales price, list price, net 1.
- **Matching:** each workbook row goes by manufacturer (default), by supplier, or by both. On
  first use the app suggests a rule from the names and the figures of quarters already filled in;
  the user confirms it once and can change it at any time. Rules are stored in the database.
- **Price basis:** read from the row's description, stored with the rule.
- **Empty cell:** selected for filling.
- **Cell with a different figure:** both are shown; the user's stays unless the new one is ticked.
- **Earlier quarters:** compared, never changed. Totals at list price drift, probably because the
  query uses today's list price.
- **Not in the query:** shown as missing. Since 2026-12-28 an empty cell can get a 0, but only if
  the user ticks it ([plan 9](09-open-issues.md)).
- **Converted rows:** the cell gets `<amount>*AVERAGE(<the quarter's monthly rates>)`. A formula
  of exactly this form may be replaced; the app says which monthly rates are missing.
- **Rows split between two currencies:** only the query total in an existing split formula is
  replaced. If the cell is empty, the app shows the total for the user to enter.
- **Unfinished quarter:** a warning.
- Columns are found by their headers, not by fixed letters.

## Crates

- `soda-core`: matching, comparison and formula rules. No I/O.
- `soda-excel`: gains reading of values and formulas, and writing the allowed formulas.
- `soda-store`: SQLite in the user's local application data folder.
- `soda-app`: the window (`gpui-kit`), built as the single file `soda.exe`.

The query names internal tables, so it is pasted into the app once and kept in the database, never
in this repository. The same goes for supplier names and rules.

## Two computers

Development happens on one computer; the app runs on another one, next to Excel.

- `cargo xtask package` builds a single `.exe` for any 64-bit Windows computer. The normal build
  settings tune for the developer's processor and could crash elsewhere.
- Nothing to install, no administrator rights.
- Tests in Excel happen on the other computer.

## Build order

1. `cargo xtask package` and a window that only shows that it works, tried on the other computer
2. Reading the workbook, writing the converted-row formula
3. Matching and comparison rules
4. The database
5. The three screens
6. Test with real files

## Done when

For a quarter already filled in by hand, the app finds the rows that match and lists the others
with both figures, and a filled copy for a new quarter opens in Excel without a repair message.
