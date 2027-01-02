# Roadmap: version 1.0

Approved 2026-12-22.

A Windows desktop app for one user that works on **copies** of an existing Excel master workbook
for off-invoice supplier conditions. It fills in the manual figures, checks the workbook,
recalculates the conditions and builds the SAP output. It does not replace the workbook.

## Workflow

1. The user refreshes the workbook's own queries in Excel, saves, and gives the app a copy.
2. The user adds the source files, reviews the proposed figures and matches, and saves a new
   filled copy.
3. The user opens that copy in Excel, lets it recalculate, and saves it. The app does not
   evaluate Excel formulas.
4. The app reads the copy again and shows errors, changes and calculation differences.
5. The app writes the SAP upload sheet, the purchase price reduction file and the service file.

## Stages

| Stage | Result | Done when |
|---|---|---|
| 1. Safe writing (done 2026-12-22) | Change chosen cells and save a new file | Excel opens it without a repair message; pivots, macros and queries work; every untouched part is identical |
| 2. Fill | App window, file loading, supplier matching, review, filled copy | One past quarter's manual figures match what was entered by hand, or each difference is explained |
| 3. Check | Errors, missing matches, query data compared with its sources, changes since the last copy | It finds the known error cells; a finding can be accepted with a reason |
| 4. Calculate | Each condition calculated separately and compared with Excel | Every condition matches, has an explained difference, or is marked "not supported yet" |
| 5. Outputs | SAP upload sheet, purchase price reduction file, service file, accruals | They match a past closing and their totals agree |
| 6. Contracts | Signed contracts compared with the conditions ([plan](06-contract-check.md)) | An example contract gives all its conditions and the known differences |
| 7. New conditions | Rows, manual lines and changed cells for the workbook, prefilled from a contract ([plan](07-new-conditions.md)) | Rows rebuilt from a contract match the typed cells of the original |
| 8. Drafts | Unsigned contracts entered as drafts, which take the place of the signed rows later ([plan](08-drafts.md)) | Every draft of the real workbook gives the right row, number and cells |
| 9. Open issues | Zero figures, reasons per condition, ticket tracker, report tracking ([plan](09-open-issues.md)) | A quarter's tickets and reports are followed in the app |
| 10. New suppliers | Contracts of suppliers without any row ([plan](10-new-suppliers.md)) | A new supplier's conditions are entered from the contract |
| 11. Name, icon and numbers | "Baking SODA" with an icon; the first free numbers for new suppliers ([plan](11-name-icon-numbers.md)) | A new supplier gets the first free block that is large enough |
| 12. Keep numbers | Conditions overwrite the row whose number they can keep ([plan](12-reuse-numbers.md)) | The same name keeps its number, also after its terms changed |
| 13. Supplementary agreements | Agreements about one amount are read, compared and entered as one-offs ([plan](13-supplementary-agreements.md)) | Agreements with the same title each get their own row |
| 14. Replaced rows | Old rows do not count next to a draft; signed drafts take their numbers, dropped rows are cancelled or deleted ([plan](14-replaced-rows.md)) | The same rows are chosen as by hand |
| 15. Contract reading | Values count for the right columns, which can be chosen by hand; forecasts are skipped ([plan](15-contract-reading.md)) | Real contracts give the rows entered by hand |
| 16. Annex agreements | Agreements with an annex, German ones and awards are read; a button leads back to the contract ([plan](16-annex-agreements.md)) | Real agreements give the rows entered by hand |
| 17. Two years | Tickets and new conditions for the workbooks of this year and last year ([plan](17-two-years.md)) | Tickets with rows in last year's workbook only are found, and nothing changes for this year's |
| 18. Protect the data | Backups of the database, no old results of Excel, pasted rows compared ([plan](18-protect-data.md)) | A damaged database is restored, and a wrong cell in a pasted row is named |
| 19. Reliable closings | A cut-off day for closings, shared levels per year, crashes are reported ([plan](19-reliable-closings.md)) | A closing that is repeated later gives the same accruals |

If stage 1 fails, work stops until the approach is agreed again: every other stage depends on it.
Each stage gets its own approved plan before it is built, and ends with exact manual test steps.

## Rules

- The app never overwrites a file it was given.
- The app never replaces a formula. A target cell that holds one is reported instead.
  Exception, approved 2026-12-23: the currency conversion and the query total of autoshipment
  rows, only in the exact forms named in [the stage 2a plan](02a-autoshipment.md).
- Anything that cannot be matched or calculated is shown, never guessed or skipped.
- Excel's results count. The switch to the app's results is built in, but off in 1.0.

## Technology

- Rust workspace: separate crates for the rules, the Excel files, the database and the window.
- Window: `gpui-kit`.
- Database: SQLite in the user's local application data folder. It holds confirmed matches,
  accepted differences with reasons, and key figures per workbook copy. The workbook stays the
  master: no figure exists only in the database.
- Tests use synthetic data only.

## Defaults

- A difference of up to 0.01 in the condition's currency counts as equal.
- The app is in English; sheet and column names stay as they are in the workbook.
- Code from before the restart is reused only where it fits this plan.

## Not in 1.0

- Replacing the workbook's queries.
- Sharing between users.
- Changing the master file itself.
