# SODA roadmap

Supplier off-invoice condition tracking, estimating and settling. Approved 2026-12-03.

## Scope

Conditions the company **receives from suppliers**: from the agreement, through year-to-date
tracking and full-period estimates, monthly accruals, claim and settlement, to SAP bookings.
Conditions granted to customers are out of scope.

## Decisions

| Area | Decision |
|---|---|
| Mechanics | Flat %, tiered / staggered, fixed amounts (incl. instalments), per-tonne, growth %. |
| Bases | Purchases, sales (sell-out), autoship sales (customer subscription orders). Measured in money or tonnes. |
| Scope | Supplier, split by product group. Sales lines carry an order type (autoship or not). |
| Periods | Arbitrary date ranges per agreement; any settlement rhythm (interim settlements + true-up). |
| Estimating | Several methods, selectable per condition: linear run-rate, prior-year seasonality, manual override. The method is recorded with each estimate. |
| Settling | Full lifecycle plus accounting: final calculation, claim, supplier payment / credit note matched to the claim, open differences tracked until closed; journal entries for accruals, true-up, release and settlement. |
| Bookings | SAP journal-entry upload file. |
| Currency | Real multi-currency: conditions are calculated in their own currency and converted for booking. |
| FX rates | ECB reference rates, imported from file. Month-end rate per accrual, open accruals revalued every month-end, settlement at the document date, FX gain / loss booked. |
| Data in | CSV / Excel exports from ERP or BI, imported as files and streamed. |
| Granularity | Every imported line is kept (with source file and row), plus derived monthly aggregates. |
| Scale | Medium: hundreds of suppliers, thousands of conditions, up to ~5M lines a year. |
| Agreements | Maintained in parallel in the tool's store (entered in the tool) and the existing Excel sheet (imported). A reconciliation lists every difference; the user picks the correct side per difference, applied to the store or to an exported corrected sheet. |
| UI | Desktop GUI app. The `soda` CLI drives every feature until the GUI covers it. |
| Store | Single user, local SQLite, behind a storage trait so a shared server database (e.g. PostgreSQL) can follow without core changes. Audit fields (who, when) from the start. |

## Milestones

Each milestone gets its own plan in `docs/plan/` before implementation starts.

1. **Core calculation engine.** Pure `soda-core`, no I/O: money and currency, periods, scopes,
   all mechanics, tier semantics, growth, settlement schedules, the three estimate methods.
2. **Store and imports.** SQLite behind a repository trait; purchase and sales import with
   monthly aggregates; ECB rate import.
3. **Desktop GUI shell.** The app frame, navigation, import screens and data views over the
   store. From here on every milestone ships its screens with its logic.
4. **Agreements.** Agreement entry, Excel sheet import, per-difference reconciliation, corrected
   sheet export.
5. **Accruals and FX.** Monthly accrual run, revaluation, internal journal model.
6. **Settlement lifecycle.** Claims and claim documents, supplier payment import, matching,
   difference tracking.
7. **SAP export.** Journal-entry upload file.

## Inputs needed

Anonymised is fine:

- Purchase and sales export samples.
- The agreement Excel sheet.
- The SAP journal-entry upload template.
- Two or three real agreements as test fixtures.

Open items are tracked in [`docs/carried-forward.md`](../carried-forward.md).
