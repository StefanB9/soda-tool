# Contract check

Approved 2026-12-25. The user drops in a signed contract as a PDF, and the app shows where the
workbook says something else. It changes neither file.

## Use

1. Load a workbook copy, click **Contracts** and choose one or more PDFs.
2. The app suggests the supplier the contract names. The user confirms it or picks another; the
   choice is remembered.
3. Each off-invoice condition is shown next to its workbook row, with the contract's own words.
4. A difference is corrected in Excel or accepted with a note. An accepted one returns only if a
   value changes.

## Rules

- Compared are the discount or amount, bonus levels, currency, invoicing, service or price
  reduction, interpolation, term and automatic extension.
- A contract that is extended automatically counts for later years; an older contract year alone is
  no difference.
- Conditions without a row are listed, and rows of the supplier that the contract does not mention.
  The latter are only a hint: they may come from another contract.
- On-invoice discounts and payment terms are left out; the workbook has no rows for them.
- Rows are matched by name, product range and value. If two fit, the user chooses.
- Sentences under "Other conditions" with a percentage or an amount are highlighted for the user.
- Scans, charts and other layouts are reported as "cannot be read", never as "no differences". Text
  that a scanner laid invisibly over a page counts as a scan.

## Privacy

Everything runs on this computer. Signatures and the pages about signing are ignored; no names or
e-mail addresses are stored. The database keeps the file name, the supplier choice, condition
numbers, compared values and notes.

## Parts

1. `soda-pdf`: the text of a PDF with its positions, as lines of cells.
2. `soda-core`: recognises the English and the German template, matches and compares.
3. `soda-app`: reads each PDF in a process of its own with a time limit, so that a damaged file
   cannot close the app; the page.
4. `soda-store`: the choices and accepted differences.

**Library:** `lopdf` (MIT). `pdf-extract` was planned, but it misreads one of the two forms of letter
widths, which moves columns, and it stops the program on many unusual files. `lopdf` opens the file
and decodes streams and fonts; working out positions is our own code.

## Not included

Entering new conditions, suggesting numbers, a file with new rows, Jira, scanned contracts.
