# Stage 2b: supplier report figures

Approved 2026-12-23. Part of [the roadmap](00-roadmap.md). Follows
[stage 2a](02a-autoshipment.md).

**Goal:** fill the quarter's figures per country and VAT column from the reports of the first four
suppliers. Readers for further suppliers are added one by one.

## Workflow

1. **Open:** the workbook copy, then one or more reports. The autoshipment query is optional; both
   kinds of figures end up in one filled copy.
2. **Review:** a second tab lists every cell with supplier, row, country, VAT column, current
   figure, new figure and change from the previous quarter. The VAT column can be changed.
3. **Save:** as in stage 2a.

## Report formats

- **Turnover report:** one block per fulfilment country, product groups by month and VAT rate.
  Quarter totals can be empty, so months are added up. Used by two suppliers.
- **Invoice list by brand:** brand, country, month; amounts are negative.
- **Invoice list by country:** country, domestic or cross-border, month.

A format is recognised by its content, not by the file name.

## VAT column

One column per country, never a split:

1. If the report says which VAT applies (a rate that counts, or domestic/cross-border), that
   decides. Whether a supplier's reported rates count is a setting of that supplier.
2. Otherwise the accounts with bookings in the workbook's quarterly split decide: the highest rate
   wins; at the same rate, charged VAT wins over 0%.

The user can change a column; the app remembers it for that supplier, row, country and what the
report says about VAT.

## Rules

- **Empty cell:** selected for filling. **Different figure:** both are shown; the user's stays
  unless the new one is ticked. A formula is never replaced.
- **Earlier quarters:** compared if the report has them, never changed.
- **Totals:** the cells must add up to the report's total to the cent, or the supplier is not
  filled and the app says what is missing.
- **Unknown product group or country:** listed as to do, never dropped. While a supplier has
  something open, none of its cells can be filled.
- **Missing month:** listed as to do and nothing is ticked, but the user may still tick cells: a
  supplier can have a month without purchases.
- **Figure in another VAT column:** if the country already has a figure that the report does not
  explain, the new cell is not ticked, because the purchases could count twice.
- **Two reports of the same kind and supplier** are refused for the same reason.
- **Quarterly split:** a warning if it is set to another quarter or has no account for a country.
- **Rows by month or quarter:** some suppliers have a row for each; the row's description says
  which.
- Which product groups belong to which row is suggested from earlier figures, confirmed by the user
  and kept in the database: supplier and product names never enter this repository. A combination
  of groups counts as evidence if it adds up to a typed figure, per row and country, to the cent.

## Build order

1. VAT columns and the quarterly split
2. The three report formats
3. Matching with the workbook, and remembered choices
4. The second tab and opening several files
5. Test with real files

## Done when

All cells of a quarter already filled in by hand match the typed figures, and a filled copy for a
new quarter opens in Excel without a repair message.
