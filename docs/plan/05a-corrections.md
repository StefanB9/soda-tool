# Stage 5a, addition: corrections

Approved 2026-12-25. Extends the page of [stage 5a](05-outputs.md). An amount that changed after it
was invoiced is billed again, but nothing said why it changed.

## Decisions

- **Reason first:** a changed amount can only be ticked once it has a reason. One reason can be
  used for all quarters of a condition.
- **Kept at once:** the reason stays if the app is closed before the files are written. If the
  amount changes again before that, the tick goes and the old reason is offered again.
- **Recorded with the file:** old amount, new amount, difference, reason and date are tied to the
  file that bills them.
- **Only in the app:** the files for accounting do not change.
- **Corrections list:** one line per correction, with a search and a filter by quarter. If a file is
  marked as not used, its corrections stay in the list with that mark.
- **Nothing left to bill:** the amount stays held back. With a reason it is listed as to be
  cancelled by accounting.
- **Older files:** their corrections are not listed; the files have neither the old amount nor a
  reason.

## Not included

Correcting amounts in the app, and exporting the list.

## Done when

On the real copy, a corrected condition can only be ticked with a reason, and is listed with both
amounts after the files are written.
