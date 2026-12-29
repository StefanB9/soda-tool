# Stage 12: conditions keep existing numbers

Approved on 2026-12-29. It solves issue 12 of the [open issues](../open-issues.md).

## Rules

- A number can be kept if the name is exactly the same (apart from capitals and spaces), or if SAP
  has no postings of the workbook's year for it.
- A number belongs to one row. A condition that keeps one overwrites its row; no row is added and
  none is cancelled.
- An invoiced number is refused for a condition with another name, and so is that of another
  supplier or of a row that something else on the list changes.
- Without loaded SAP postings only numbers of exactly the same name are offered.

## In the app

- **Contract:** a row with exactly the condition's name belongs to it, even if the terms changed and
  the row does not name the products. If several conditions or rows fit equally, the user chooses.
- For another name without invoices the page offers "New condition, keep ...".
- **New rows:** a condition with exactly the name of one row gets its number at once. The field
  "Number" lists all numbers that can be kept, and one can be typed.
- "Suggest" gives a condition that keeps a number a new one, and the other way round if the name fits.
- **Signing a draft:** if the replaced row was not invoiced, its number can be kept. The row gets the
  new name too, and the draft's row is deleted.

## In the file

- The step "Paste line n of New rows over row m" replaces inserting a row. Cells that the new terms
  leave empty are listed after it, because pasting skips blanks.
- A row keeps its ticket if the new condition has none, and its mark for the manual figures if those
  stay the same.
- The line leaves the list once the workbook has the new terms, not only the number.
