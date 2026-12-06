# SODA roadmap

Supplier off-invoice condition tracking, estimating and settling. Approved 2026-12-03.

## Scope

Conditions the company **receives from suppliers**: from the agreement, through year-to-date
tracking and full-period estimates, monthly accruals, claim and settlement, to SAP bookings.
Conditions granted to customers are out of scope.

## Decisions

| Area | Decision |
|---|---|
| Mechanics | Flat %, tiered / staggered, fixed amounts (incl. instalments), growth %. (Per-tonne payouts dropped in M1.) |
| Bases | Purchases (plus corrections and manual adjustments), sales (sell-out), autoship sales (customer subscription orders), figures from supplier reports. Measured in money or tonnes. |
| Scope | Supplier, split by product group. Sales lines carry an order type (autoship or not). |
| Periods | Arbitrary date ranges per agreement; any settlement rhythm (interim settlements + true-up). |
| Estimating | Several methods, selectable per condition: linear run-rate, prior-year seasonality, manual override. The method is recorded with each estimate. |
| Settling | Full lifecycle plus accounting: final calculation, claim, supplier payment / credit note matched to the claim, open differences tracked until closed; journal entries for accruals, true-up, release and settlement. |
| Bookings | SAP journal-entry upload file. |
| Currency | Real multi-currency: conditions are calculated in their own currency and converted for booking. |
| FX rates | BMF monthly rates (monthly averages of the ECB reference rates), imported from a rates sheet; changed from ECB daily in M2. The month's rate per accrual, open accruals revalued every month-end, settlement at the rate of the document's month, FX gain / loss booked. |
| Data in | Excel exports (`.xlsx` / `.xlsm`) from BI, flat or crosstab, imported as files; figures from supplier reports entered by hand. |
| Granularity | BI exports are monthly aggregates. Every imported row is kept (with batch, sheet and row); monthly figures are derived. |
| Scale | Medium: hundreds of suppliers, thousands of conditions, tens of thousands of monthly rows a year. |
| Agreements | Maintained in parallel in the tool's store (entered in the tool) and the existing Excel sheet (imported). A reconciliation lists every difference; the user picks the correct side per difference, applied to the store or to an exported corrected sheet. |
| UI | Desktop GUI app. The `soda` CLI drives every feature until the GUI covers it. |
| Store | Single user, local SQLite, behind a storage trait so a shared server database (e.g. PostgreSQL) can follow without core changes. Audit fields (who, when) from the start. |

## Milestones

Each milestone gets its own plan in `docs/plan/` before implementation starts.

1. **Core calculation engine.** Pure `soda-core`, no I/O: money and currency, periods, scopes,
   all mechanics, tier semantics, growth, settlement schedules, the three estimate methods.
2. **Store and imports.** SQLite (sqlx) behind a repository trait; imports of purchases,
   corrections, sales, autoship sales, article tonnes and BMF rates; supplier-report figures.
3. **Desktop GUI shell.** The app frame, navigation, import screens and data views over the
   store. From here on every milestone ships its screens with its logic.
4. **Agreements.** Agreement entry, Excel sheet import, per-difference reconciliation, corrected
   sheet export.
5. **Accruals and FX.** Monthly accrual run, revaluation, internal journal model.
6. **Settlement lifecycle.** Claims and claim documents, supplier payment import, matching,
   difference tracking.
7. **SAP export.** Journal-entry upload file.

## Inputs

The company's real workbooks are kept in a local `private/` folder that git ignores (listed in
`.git/info/exclude`, not `.gitignore`). They are read for planning but never committed or used
as test fixtures; tests build synthetic data.

Received (2026-12-06): purchase, correction and sales exports, the agreement workbook, the SAP
upload layouts.

Still needed:

- An autoship sales export.
- A sales export in a flat layout (month, main supplier, target country, net sales).
- Two or three agreements as test fixtures (anonymised).

Open items are tracked in [`docs/carried-forward.md`](../carried-forward.md).
