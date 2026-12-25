# Stage 3, addition: unusual entries

Approved 2026-12-25. Adds to the [check page](03-check.md). It catches entries that Excel calculates
without complaint although they are probably typing mistakes.

A new group, *Unusual entries*, stands below *Affects a condition*. It covers active conditions only
and changes nothing in the workbook. The findings are hints: they hold back no invoice or accrual.

| Finding | When | Settled by |
|---|---|---|
| Number used twice | Active conditions share a number; all their rows are named | Accepting with a reason |
| Levels out of order | A level starts below the one before it, or a higher level has a lower discount | The same |
| Levels with the same start | Two or more levels start at the same value, so the lower one has no effect; one line per supplier | The same |
| High discount | A discount above 5% is new or has changed; one line per condition with the old and the new percentage | One click: "Matches the contract" |

## Decisions

- The first three return in the next quarter with the old reason, like other findings.
- Of a high discount the highest level counts. A confirmed percentage of a condition never returns;
  another one does.
- The first copy that is checked counts as known, and the page says so.
- Amounts are not checked for their size, only for numbers used twice and the order of levels.
- Comparing a discount with the supplier's others was tried and dropped: marketing discounts are
  often far above the others, so it gives mostly false alarms.

## Not included

Mistakes below 5%, wrong level amounts that are still in order, and comparing with the contract.
