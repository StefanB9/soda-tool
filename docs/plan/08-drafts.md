# Drafts and signing them

Approved 2026-12-28. Conditions of a contract that is not signed yet are entered as drafts. When it
is signed, the drafts take the place of the supplier's signed rows.

Since [stage 14](14-replaced-rows.md) the draft's row gets the old number and the old row is deleted,
not the other way round.

## Entering a draft

- The contract page has a choice **Signed / Not signed yet**. New rows from the contract take it
  over; single rows can still be changed.
- Drafts get `Temp-` numbers and are written with "draft", "probable", the day and "Not Signed Yet".

## Now signed

The list of new conditions has a section **Drafts in the workbook**. The user chooses drafts of a
supplier that were signed. With the signed PDF loaded its terms count, otherwise the draft row's.
Each draft gets one proposal, which the user confirms:

| The supplier's signed rows | Proposal |
|---|---|
| One with exactly the same name | It keeps its number and gets the cells that differ. The draft's row is deleted. |
| None with that name | The draft's row gets a free number and counts. A row it replaces can be chosen and is cancelled. |
| Several with that name | The user chooses. |

Exactly means: apart from capitals and extra spaces. Signed rows without a counterpart are shown to
be cancelled or kept; nothing is chosen beforehand.

## Warnings

- SAP has postings of the year for the signed row: the new terms count for the whole year.
- A formula in another row uses the draft's row: it is not suggested for deletion.
- A row is marked as signed and counts, but has a `Temp-` number.

## File

The sheet **Changes** lists the cells first, then the rows to delete from the bottom up. New rows
are inserted after that. A line leaves the list once a workbook is loaded in which it is done.

## Parts

1. `soda-core`: proposals, rows to delete, warnings and the sheet.
2. `soda-store`: planned deletions and the contract's choice.
3. `soda-app`: the choice, the section and the panel.
4. Proof: real drafts in memory, one with the same name and one supplier with new numbers.

## Not included

Changing the master directly, terms that change within a year.
