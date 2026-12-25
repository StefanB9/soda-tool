# Stage 5c: invoiced amounts from the SAP file

Approved 2026-12-25. Part of [stage 5](05-outputs.md).

The invoiced amounts in the workbook are a link to another file and are often out of date. The app
reads that file itself.

## Reading the postings

- The first screen gets an optional step for the file with the SAP postings. It is only read.
- Single postings are added up by condition and quarter, so a pivot that was not refreshed does not
  matter. The totals stay in the local database until a newer file is loaded, and the pages show up
  to which day they go.
- Without a file the pages use the workbook's amounts, with a warning.
- Postings that belong to no condition are listed, never dropped silently.

## Files for accounting

SAP's amounts replace the workbook's. Everything else stays as it is.

## Accruals in two parts

- **Still to be invoiced:** due up to the closing's quarter and earned, but not in SAP yet.
- **Accrual:** earned, but not due yet. Drafts, estimates and adjustments belong here too.
- Each part has its own totals for IFRS and HGB, on the page and in the file.
- Only SAP counts as invoiced here. An amount in a file that was sent stays "to be invoiced" until
  SAP shows it, because the books do not have it yet. This replaces the earlier rule.

## Split conditions

A condition whose terms change can be split into several rows, while its invoices keep the old
number. The user links them once, with a note: the invoices of one condition for a quarter count
for another one. The app suggests links where the amounts match, but never links by itself. Links
apply to both pages and can be removed.

## Comparison with accounting

The accruals page shows what is booked as accruals for the quarter, less what was released, next to
its own totals.

## Not included

A direct connection to SAP, and invoices for conditions of earlier years.

## Done when

The September closing is compared with the fast close and the final booking, and every larger
difference is explained.
