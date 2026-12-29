# Stage 13: supplementary agreements

Approved on 2026-12-29. It solves issue 13 of the [open issues](../open-issues.md).

## What is read

- A supplementary agreement has one condition: title, description, service or price reduction
  marked with "x", invoice date, net amount and comments. It becomes a one-off condition.
- The supplier is the party named "Supplier".
- An invoice date that does not exist, such as the 31st of a month with 30 days, becomes the last day
  of that month. The app says so, and the user confirms it.
- Without a readable title or amount the file is refused and the missing part named. A kind or date
  that is unclear stays empty, so the row cannot be confirmed without it.
- Text with other figures than the amount, and rows the template does not have, are shown under
  "To read".
- One file can have several agreements, also next to a contract.
- Only the English template is known.

## Which row belongs to it

- Only one-offs, and only with the same invoice date. Name and amount have to fit; if only one of
  them does, the user chooses.
- A row with the same name and another date is another agreement. It is never overwritten: not by a
  new condition and not when a draft is signed.
- The supplier's other rows are not listed as "Only in Excel", because the contract stays valid.

## New rows

- Each agreement gets a number of its own. The same description can stand in several rows.
- The description is the title. The quarter is added, as in "Title - Q1", only if the same title is
  already in the workbook, on the list or in another opened agreement, and only if the invoice date
  is the last day of a quarter.
- The period is the quarter of the invoice date, the validity "only" with its year.
