# Stage 18: protect the data

Approved on 2027-01-02. Covers items 14, 15, 16 and 18 of the [open issues](../open-issues.md): the
database has no copy, a database that does not open is replaced by a temporary one, old results of
Excel are used without a warning, and pasted rows are hardly compared.

## Backups of the database

- One at the first start of each day and one before each format change. The last 30 daily ones and
  all of those before a format change are kept.
- They are in the folder `backups` next to the database, and in a second folder if the user chooses
  one. If that one cannot be reached, the app says so and goes on.
- The database is checked before a daily backup, so that a damaged one never replaces a good copy.
- "Backups…" on the first page lists them, restores one and sets the second folder. Restoring keeps
  the database that it replaces.

## A database that does not open

- The app shows a single page with the reason and "Try again", "Restore a backup" and "Close".
  Nothing else can be used, so nothing can be lost. The same goes for a damaged database.
- A backup can also be chosen as a file, because the second folder is saved in the database.
- A database of a newer version of the app is named as such: the newer app is the better way out.

## Copies with old results

Excel's file says in `calcPr` whether its results are up to date: `fullCalcOnLoad` is set by the app
when it fills a copy, `calcCompleted="0"` by Excel when it saves before it has finished.

| Page | Filled, not saved in Excel | Calculation not completed |
|---|---|---|
| Check, calculate, accounting files, accruals | blocked | warning |
| Tickets | warning; the colleagues' file is blocked | warning |
| Fill, contracts, new conditions, report tracking | as before | as before |

The last ones only need what is typed, and a copy can be filled in several steps.

## Comparing pasted rows

- Every typed cell of a new row is compared with what the app wrote, and so are new lines of
  `Manual Entries`, without the figures that the user enters. Excel's rounding does not count.
- A row that differs has the status "Differs" and shows the column, the expected value and the
  workbook's. It is done once the workbook is corrected or the user says "The workbook is right".
- A number that is used again is in the workbook before the row is pasted. So the app remembers what
  the row held when the file was written: while that is unchanged, the row counts as not pasted.
- A row that is done is not compared again.

## Not included

Formulas that pasting replaced by values.
