# Stage 3: check page

Approved 2026-12-24, built 2026-12-24; the manual tests are open. Part of the [roadmap](00-roadmap.md).

The user opens a workbook copy that Excel has recalculated and clicks **Check workbook**. The page
lists what is wrong, sorted by its effect on money. It changes nothing in the workbook.

## Decisions

- **Groups:** *Affects a condition*, *Data out of date*, *Harmless* (closed at first) and
  *Accepted* (closed at first). Findings with the same cause are one line.
- **Accepting** needs a reason. It counts for the quarter set in `Combined - Details`. In the next
  quarter the finding returns with the old reason filled in. It also returns within the quarter
  when it gets worse, for example when another condition joins the same cause. It can be undone.
- **Changes** are shown against the last copy that was checked; an older one can be chosen.
- **Source files** are chosen once and their location is remembered. A missing file is shown as
  "not checked"; all other checks still run. The app never signs in anywhere.
- An error that cannot be traced goes under *Affects a condition*, never under *Harmless*.
- An effect in euros is shown only where it can be calculated.

## 3a: inside the workbook

*Affects a condition*

- An active condition has no matching row in `Manual Entries`, or its base is 0. If the same
  identifier exists under another supplier, the finding names that row.
- An error cell reaches a condition's base or value.
- A supplier is missing from `Base Data` or `Quarter Estimation`.
- `Check Service` differs by more than 0.01.
- `Status Check` or `Check Marker PV Share` reports something.
- The period differs between `Combined - Details` and `FC Split quarterly`.

*Harmless*

- Error cells that reach no condition, and check formulas that no longer work.

## 3b: changes since an earlier copy

New and removed conditions; changed rates, bases, status and values; changed figures in earlier
quarters. Largest effect first. The database keeps key figures per checked copy, not the file.

## 3c: source files

- Purchase volumes, currency figures, exchange rates, tax splits, annual talks, sales growth and
  weight-based growth are compared with the files the workbook's queries read.
- Closed months that differ come first. Months still running are only a note.
- A query that filters on a different year than the workbook is reported.

## Not included

Recalculating conditions (stage 4), correcting findings, signing in to SharePoint.

## Done when

The app finds every case already known in the real copy, and none of the rows whose service check
differs only by rounding. Manual tests on the work computer are postponed until it is available.
