# Stage 5: outputs

Approved 2026-12-24. Part of the [roadmap](00-roadmap.md). Built in two parts: the accruals need to
know what has been invoiced.

## Decisions

- **What goes into a file:** the app lists everything still open. The user unticks suppliers that
  have to wait. The app remembers what each file contained.
- **Whose amounts:** always Excel's. A condition where Excel and the app differ, or that is
  unclear, is held back until the workbook is corrected or the difference is accepted with a note.
- **Changed after invoicing:** listed separately, and only included with a tick. Services are
  cancelled and billed again in full. Price reductions get a line for the difference if the amount
  rose; if it fell, they are cancelled and billed again too. No line is negative.
- **Split:** negative shares are added to the condition's largest share and shown. A price
  reduction without a split is held back; the app never guesses one.
- **Service period:** worked out from the invoicing: the quarter, the half-year or the year. A
  one-off keeps the period of the workbook. Lines where the workbook differs are listed.
- **Order reason:** one for percentages, one for fixed amounts.
- **Layout:** sheets, columns and headers of today's files, without the check columns. The app
  shows the checks before it writes.
- **Upload sheet:** written into a new copy of the workbook, with exactly the lines of the price
  reduction file.
- **Invoiced:** a condition counts as invoiced once the app has written it to a file. When SAP
  shows an amount for that quarter, SAP's amount counts and differences are listed. A file can be
  marked "not used", which opens its conditions again. Older files are loaded once.

## 5a: price reduction file, service file, upload sheet

A new **Outputs** page:

1. Load the files of earlier quarters once. The quarter is the one the workbook is set to, because
   its split only fits that one.
2. Review three groups: ready, changed since invoicing, held back with the reason.
3. Untick what has to wait, tick the changed amounts to include.
4. Read the checks: shares add up to 100 %, periods that differ, totals that agree.
5. Write the two files and the workbook copy.

Codes that belong to the company (order reasons, language) and the headers of the files are learned
from the older files, can be corrected, and are kept in the local database, never in the source code.

## 5b: accruals

Amount earned up to the reporting month less the amount invoiced, in euros, per condition:

| Condition | IFRS | HGB |
|---|---|---|
| Percentage | expected level × purchases so far | level already reached × purchases so far |
| Fixed, without a level | spread over the months of the period | the same |
| Fixed, with a level | spread if the level is expected to be reached | once the level is reached |
| One-off | spread over the months of its period | the same, if any level is reached |

- **Unsigned conditions** and **supplier estimates** are listed separately. Nothing in them counts
  without a tick and a note.
- **Adjustments** need a company, an account, an amount, the standard and a reason. The next
  closing asks whether each still applies.
- **File:** `Summary` by company, account and supplier; `Details` with one line per condition. It
  can be written several times per closing, and the app shows what changed.

Settled while building it:

- The value for the year is Excel's, as in the other files. What has been reached so far is
  calculated by the app, as if the year ended with the closing's quarter.
- Purchases are known by quarter, so a closing is for the last month of a quarter.
- An estimate is split by type like the supplier's recorded conditions. Without any, it is the
  type most of our company's conditions have.
- Amounts that are due but not invoiced stay accrued until a file or SAP shows them, also those of
  earlier quarters.
- A file is not written while an earlier adjustment is unanswered. Lines that cannot be calculated
  are named in the file and not counted.

## Dependency

`rust_xlsxwriter` creates the new files. The tests use it already. The app's own writer only
changes existing workbooks.

## Not included

Prepayments, and sending anything to SAP.

## Done when

- **5a:** the files of a past quarter are recreated from the real copy and every difference is
  explained; the totals of the price reduction file and the upload sheet agree.
- **5b:** the result is compared block by block with a past closing and every difference is
  explained.
- Accounting has confirmed the accrual rules and the order reason before the first real closing.
