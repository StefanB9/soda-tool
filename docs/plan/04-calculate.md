# Stage 4: calculate and compare

Approved 2026-12-24, built 2026-12-24; the manual tests are open. Part of the [roadmap](00-roadmap.md).

The user opens a workbook copy. A new **Calculate** page lists every condition where the app and
Excel disagree, the largest difference in euros first. It changes nothing in the workbook.

## Decisions

- **Shared levels:** conditions that share a level all get the percentage of the combined volume,
  interpolated once.
- **Combined volume:** the app adds up the group's own conditions, converted at the workbook's
  rates. Last year's volume is converted at last year's rate, so that a change of the exchange
  rate does not look like growth. Where Excel's total row differs, it shows both figures.
- **Overridden figures** are not followed. The app calculates by the normal rule and lists the
  difference with both values.
- **Maximum amounts** are recorded in the app, for one condition or shared by several.
- **Compared:** the yearly value and the amounts to be invoiced for each quarter.
- **Accepting** a difference needs a reason. It returns in the next quarter, or earlier if it
  grows, as on the check page.

## 4a: the calculation

1. **Base:** the year's estimate from `Base Data`, or from `Manual Entries` when an identifier is
   given. Incremental conditions count only the volume above the agreed base.
2. **Level:** the highest level the base reaches, by amount or by growth on last year.
3. **Discount:** a percentage of the base or a fixed amount. With interpolation the percentage
   rises evenly between two levels. Percentages are rounded to four decimals, as in Excel.
4. **Quarters:** quarterly in every quarter, bi-annually in Q2 and Q4, annually in Q4, one-off in
   the quarter of its date. Percentages apply to the quarter's own volume, fixed amounts are split
   evenly.

- Differences are reported from 0.01.
- A condition with an error in its base "cannot be calculated"; it is never shown as 0.
- A discount or growth figure that is itself a formula is used with its result and marked "taken
  from Excel".

## 4b: the Calculate page

Excel's value, the app's value, the difference and the likely reason per line. One click shows the
calculation step by step. Differences can be accepted.

## 4c: groups and maximums

- **Groups:** the user records once which conditions share a level, and the real levels. The app
  suggests groups from the formulas; the user confirms or corrects them.
- **Excel's total row** is only compared, never used. A total that counts on top of its conditions
  is reported.
- **Maximums:** an amount for one condition or for several together. The quarters use it up in
  order.
- **Last year's rates:** one per currency and year. The app asks for one only where growth levels
  are shared by conditions in different currencies, and uses this year's rate until it is recorded.
- All of this is kept in the local database, not in the workbook.

## Not included

The split by VAT rate and country and the output files (stage 5); correcting anything in Excel.

## Done when

On the real copy, every condition that matched in the research still matches, except where a group
or maximum changes it on purpose. All differences found in the research are listed, and conditions
with errors in their base are shown as "cannot be calculated". Manual tests on the work computer
are postponed until it is available.
