# Stage 5d: purchases that were never reported

Approved 2026-12-25. Part of [stage 5](05-outputs.md).

Suppliers often do not send their report. The workbook then has no purchases for a quarter, and a
bonus that is spread by purchases silently stops growing, or never starts.

- **Which conditions:** percentages that are not one-off, with an expected base for the year, but
  no purchases in the latest quarters up to the closing. An empty quarter before one with purchases
  is taken as it is.
- **IFRS:** each empty quarter counts as a quarter of the expected year; together with the known
  purchases never more than the year.
- **HGB:** unchanged. An estimate does not prove that a level was reached.
- **Marked:** the page and the file say since when purchases are missing.
- **No purchases:** if nothing was bought, the user ticks that for the supplier, with a note.
  Nothing is estimated then. The next closing asks again and shows the old note.
- **List:** the page lists the suppliers with missing purchases, the largest estimate first.

Once the figures are in the workbook, they replace the estimate.
