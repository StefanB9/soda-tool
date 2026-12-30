# Stage 14: rows that a new contract replaces

Approved on 2026-12-30. A draft and the rows it replaces must not both count in the estimation. The
app lists the steps under "Changes"; the user makes them in Excel.

## Words

- "One-off" means invoiced once a year, not once ever. Permanent one-off rows are treated like all
  other permanent rows.
- A row is **invoiced** if SAP has postings of the workbook's year for its number.
- A condition **continues** if the new contract has one with exactly the same name.

## A draft is entered

- The app shows the supplier's signed rows with tick boxes, also for drafts that are already in the
  workbook. Each row shows its ticket, because a supplier can have several contracts.
- Ticked beforehand: rows that count and are "permanent". Not ticked: "only <year>" rows. Rows with
  a draft's number that only calculate something are not shown.
- A draft of a supplementary agreement replaces nothing, so nothing is ticked.
- A ticked row's status changes from "certain" to "improbable". The app remembers these rows.

## The contract is signed

- **Continues:** the draft's row gets the old number and counts; the old row is deleted. Nothing is
  copied from the old row. A typed comment or predecessor that the new row lacks is shown.
- **New condition:** the draft's row gets a new number.
- **No longer in the contract:** cancelled ("Cancel, Old" with the day) if it was invoiced,
  otherwise deleted. The user confirms the list at once and can change single rows. The list also
  appears for a signed contract that never was a draft.
- Without SAP postings neither is suggested.
- If other formulas use a row that is deleted, the step names those cells first.

## The draft is cancelled

- Its rows are deleted. After the last one of the contract the remembered rows count again. Rows
  that the user made "improbable" are offered, not ticked.

## When a step is done

- Only when the workbook shows it. A number that is there twice, because the old row was not deleted
  yet, stays open.
- Decisions about signed drafts from before this stage are opened again.

## Parts

1. `soda-core`: which rows are replaced, the cells and deletions, warnings and the sheet.
2. `soda-store`: replaced rows and planned deletions.
3. `soda-app`: tick boxes, lists and the new way of signing.
4. Proof: real drafts in memory; the same rows are chosen as by hand.

## Not included

The comment for a condition that changes between price reduction and service, reading errors of
contracts, and the way back to the contract after a condition was entered.
