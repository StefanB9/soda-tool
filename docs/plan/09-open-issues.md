# Stage 9: four open issues: zero figures, reasons, ticket tracker, report tracking

Approved 2026-12-28. The issues are described in [the list](../open-issues.md).

## 1. 0 is not empty
- `Q1` to `Q4` in `Manual Entries` are formulas that show 0 even when nothing was entered. So the app looks at the country cells behind them: any value there, even 0, means "checked".
- **Check:** a condition is only reported while a finished quarter has no value at all. The finding names the empty quarters.
- **Accruals:** a quarter entered as 0 is no longer estimated as a missing report.
- **Autoshipment:** a supplier that is not in the query gets a 0 offered. It is never ticked beforehand.

## 2. A reason per condition
- A finding lists its conditions with tick boxes. You tick one or more and enter one reason; it is saved for each condition.
- Conditions without a reason stay open. If a new one joins later, only that one comes back.
- Reasons you already saved are copied to each of their conditions. Findings that are not about conditions keep one reason.

## 3. Ticket tracker (new page "Tickets")
- **You load:** the workbook copy, the export of the ticket system and, the first time, your tracking file.
- **First time:** the app takes over your entries, comments and the colleagues' checks. Lines of the newest quarter that are the same as in the one before count as not cleared and are left out.
- **Which tickets:** all unfinished ones from the tracking file, plus every ticket in the export with a higher number. You can add older ones by number.
- **To do:** enter as draft, enter as signed, "Now signed", signed or cancelled?, to be checked, answer a finding, done. The rules are the ones we agreed on.
- **Per ticket:** status, supplier, its workbook rows, value and purchaser. You add relevant or not, a comment and your response.
- **Entering:** a button opens the new row or the draft with the ticket number already filled in.
- **Cancelled:** the draft's row is listed for deletion in the "Changes" sheet, with the same formula warning as today.
- **File for your colleagues:** a new Excel file with one sheet in today's layout, with values instead of lookups. The app reads their dates and findings back by ticket number and shows a conflict instead of overwriting.

## 4. Supplier report tracking (new page "Reports")
- The app suggests suppliers with active conditions from "Supplier Report". You confirm them once and set monthly, quarterly or yearly.
- Each supplier and period shows missing, requested, arrived or entered, with date and note. Filters show whom to remind and what still has to be entered.
- "Arrived" is set when the app opens a readable report. "Entered" is suggested from the workbook, using the rule from part 1.

## How I build and check it
- Four branches, one per part, tests first, with invented data only. The rules go in `soda-core`, the data in `soda-store`, the pages in `soda-app`.
- Your saved decisions are kept: the database is extended, and a test covers the change from the current version.
- I check each part in memory with your real files, and click through both new pages in the real window with a script in `scripts/`.
- The approved plan is saved in `docs/plan/09-open-issues.md`.

## Not included
- A direct connection to Jira, sending emails, changing your tracking file or the master, and older quarters' overview sheets.
