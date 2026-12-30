# Stage 15: annual contracts are read more reliably

Approved on 2026-12-30. Conditions were given to the wrong products or currencies, forecasts were
taken for conditions, and some suppliers were not suggested.

## A value that is printed only once

- Between two columns, or in the exact middle of the table: it counts for all columns.
- Under one column: only for that one, in its currency.
- Exactly under the middle column: for all, with a note to check it.
- Columns with different currencies get a condition each, because a row has one currency.

## Columns chosen by hand

- With several columns each condition shows "Applies to" with a button per column. The app then
  compares and enters it again. "Let the app decide" undoes it.
- The choice is remembered for this file only: next year's contract can have another layout.

## Levels, forecasts and names

- A dot behind a level's number is ignored. Words about the calculation or the payment are no names:
  levels that start again below them belong to the same bonus.
- Every line that starts with "Expected" or "Erwartet" is a forecast.
- A supplier is suggested if the first letters of the contract's name are its own with one letter
  missing, added or different, and it has at least seven. If several fit, the user chooses.

## Price reduction and service

- A condition that changes between both keeps its number and gets the new kind.
- If it was invoiced in the workbook's year, "Comment" gets "Cancel PPR" or "Cancel Service" behind
  what stands there. Without SAP postings the app says that it does not know.

## Not included

Tables of supplementary agreements, one row for several products with the same share, and the way
back to the contract after a condition was entered.
