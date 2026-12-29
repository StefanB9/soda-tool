# Entering new conditions

Approved 2026-12-25. New conditions are prefilled from a contract, confirmed by the user and written
to a small Excel file that is pasted into the master.

## Use

1. The contracts page has a list **New rows** with everything that has to be entered.
2. A condition without a row is added there, prefilled from the contract and the supplier's rows.
   An empty one can be added for contracts that cannot be read and for conditions without a contract.
3. The user checks every field and confirms the row. Nothing unconfirmed is written.
4. **Write file** creates a file with the sheets
   - **New rows**: the columns of the conditions sheet; columns with formulas stay empty,
   - **Manual entries**: lines that are missing in that sheet,
   - **Changes**: what to do by hand, with row, column, old and new value.

## Rules

- A condition with the same name keeps its number; its changed cells are listed under Changes.
- With another name the user confirms which row it replaces. The three cells that cancel the old row
  are listed, and the new one gets a new number. If SAP has postings of the workbook's year for the
  old number, the user is warned: a cancelled row stops counting for the whole year.
- Free is a number that is in neither the workbook nor the SAP file and was not given out before. The
  app suggests the free one closest to the supplier's own. BON is for bonuses, WKZ for the rest and
  Temp for drafts. Without a loaded SAP file nothing is suggested.
- How a row is matched with the manual figures comes from the supplier's similar rows. If those
  differ, the user chooses.
- Missing or wrong fields keep a row from being confirmed. Unusual discounts are pointed out.
- Values are written with the words and types the workbook already uses. A column that has a formula
  in the template row is never written.

## Parts

1. `soda-core`: prefilling, numbers, checks, changes and the sheets.
2. `soda-store`: unfinished rows and numbers given out.
3. `soda-app`: the list, the form and the file.
4. Proof: the rows of a real contract are removed from a copy in memory and rebuilt. Every typed cell
   matches the original or is explained.

## Open risk

Pasting into the master (insert a copy of the template row, then Paste Special with Formulas and Skip
blanks) can only be tested in Excel.

## Not included

Changing the master directly, reading Jira, scanned contracts.
