# Stage 17: tickets and new conditions for two years

Approved on 2026-12-31. Each year has its own master workbook, and conditions are still entered into
last year's. Until now the app knew one workbook, and what it had listed did not say for which.

## Opening the files

- The step for the workbook takes a second, optional copy: last year's. The app reads the years from
  the files; two of the same year are refused.
- With one file everything works as before. A ticket of the other year says which file is missing.

## The year of a ticket

- Rows in one of the workbooks decide first, then the contract, otherwise the app asks. The user can
  choose one year or both.
- A contract that starts last year and extends itself needs both; one without the extension only its
  own year.
- Each year has its own next step, and the ticket is done once both are. A finished ticket is not
  reopened because the other workbook has no rows.

## Entering conditions

- The contracts and the new conditions show one year at a time. Everything listed belongs to a year.
- A condition for both years gets the same number in both workbooks and keeps its contract year; its
  period is one year later in the newer one. The user confirms each row.
  - The period of a contract that starts within a year is that of the contract: it covers all of the
    next year. Periods such as a quarter are the same ones a year later.
- A new number is free in both workbooks and in SAP: a number can belong to different suppliers in
  the two years.
- Each year gets its own file.

## The colleagues' sheet

- A ticket stays one line with the same columns; "TO DO" names the year that is open.
- A check covers the years that were entered by then. A year that is entered later needs a new one.

## Saved data

Everything listed before belongs to the newer year at that time, 2026.

## Not included

Filling, checking, calculating, accruals and report tracking keep using one workbook.
