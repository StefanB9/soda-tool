# Stage 19: reliable closings and crash messages

Approved on 2027-01-02. Covers items 17, 19 and 20 of the [open issues](../open-issues.md): a closing
counts postings made after it, shared levels and maximums have no year, and a crash leaves no trace.

## Cut-off date for closings

- The accruals page has a date "Postings up to". It is the last day of the closing's month unless
  the user changes it; a changed date is remembered for that closing.
- Only postings up to that day count as invoiced. The date is in the file too.
- The list "After the cut-off" shows the later postings with condition, quarter, day and amount.
  Corrections, where something was invoiced for the condition and quarter before, are separate from
  first invoices. Neither changes the closing: what the books did not have is open.
- If the postings end before the cut-off, the page and the file say so. Nothing is blocked, because a
  month can end on a weekend.
- The files for accounting, the free condition numbers and the comparison with the booked accruals
  still use every posting.
- The totals saved before have no days. They are removed, and the first page asks to load the file
  once more. The database is backed up before that.

## Shared levels and maximums per year

- Each belongs to one year and only applies to that year's workbook. Those recorded so far belong to
  2026.
- The calculate page offers those of another year that nobody has decided about: "Take over" or "Not
  for this year". Those with conditions that the workbook does not have are marked and not ticked.
- A change in one year does not affect the other.
- Until everything is decided, the calculate and accruals pages say so.

## Crash message and logs

- The release profile stops with `panic = "immediate-abort"` and without code locations, so nothing
  can be reported. It changes to `abort` with locations.
- The reason and the place go to the log. A small window then offers "Start again", "Open log folder"
  and "Close". It is a process of its own, because the crashed one cannot be trusted.
- If the app did not close properly in another way, the next start says so.
- The logs of the last ten starts are kept.

## Not included

Ticking single corrections so that they count in a closing, and sending reports of crashes.

## Done when

The September closing is compared with and without the cut-off, and a crash on purpose shows the
message and is in the log.
