# M1: Core calculation engine

Approved 2026-12-03. Part of the [roadmap](00-roadmap.md).

Pure domain logic in `soda-core`: no I/O, no real time, no store. The CLI is unchanged in this
milestone.

## Business rules

| Topic | Rule |
|---|---|
| Tier rules | Three rules, declared per condition: **retroactive** (the reached rate applies to the whole base), **incremental** (each rate applies to its slice), **interpolated** (rate linear between tier points, applied to the whole base). |
| Interpolation range | Below the first point: declared per condition, either a **hurdle** (0%) or a **floor** (the first rate). Above the last point: always capped at the last rate. |
| Driver vs payout | A rated condition has a **driver** (selects the rate) and a **payout base** (the rate multiplies it), each with its own scope and measure. Example: sales growth in tonnes excluding some countries drives a % of net purchase value. Most conditions pay on net purchase value. |
| Net value | The export's net invoice value as-is (after on-invoice discounts, before VAT; returns are negative lines). The core treats it as opaque `Money`. |
| Growth | Growth % feeds the same tier rules. Two forms, declared per condition: pay on the **whole base**, or on the **increase only**: the payout base minus its own value in the reference period (computed or entered, like the driver reference), even when the driver is a different base. |
| Growth reference | The same date range one year earlier, same scope: computed from stored data when available, otherwise a value entered on the condition, which may also override the computed one. |
| Stacking | Conditions are **independent**: each is calculated on the gross base. |
| Fixed amounts | Earned **pro rata by days** over the condition's range; instalments only drive invoicing and settlement. |
| Interim settlements | Rate of the tier **achieved so far**, times the year-to-date payout base, minus earlier claims. The final settlement trues up. |
| Estimates | Run-rate, prior-year seasonality profile, or manual override, selectable per condition. The method is recorded with each estimate. |
| Rounding | Full `Decimal` precision throughout; round half away from zero to the currency's minor unit only on amounts that are booked or claimed. |
| Currency (M1) | A condition's base buckets must already be in the condition's currency; a mismatch is an error. Conversion arrives with FX in M5 (see carried-forward). |

## Dependencies

Both in `[workspace.dependencies]`, used by `soda-core` only.

- `rust_decimal = { version = "1.43", default-features = false, features = ["std"] }`: exact
  money and rates, as CLAUDE.md requires. The de-facto standard decimal crate.
- `jiff = { version = "1.1", default-features = false, features = ["std"] }`: civil dates with
  correct calendar arithmetic (month-end clamping, leap days, same range last year). Chosen
  over chrono (clumsier month arithmetic), time (less ergonomic spans) and an own date type
  (we would own the calendar's correctness). No time-zone or tzdb features: the core only
  needs civil dates.

## Modules

| Module | Contents |
|---|---|
| `money` | `Currency` (validated ISO 4217 code with minor units), `Money` (`Decimal` + currency); mixed-currency arithmetic is a `CoreError`; booking rounding. |
| `quantity` | `Tonnes`, `Rate` (fraction), `GrowthPct`. |
| `period` | `Period` (inclusive, validated date range): day count, overlap, split into months, `same_range_last_year` (Feb 29 clamps). |
| `scope` | Supplier, product-group filter and country filter (all / include / exclude), base kind (purchases, sales, autoship sales). |
| `base` | `BaseSeries`: dated buckets of net value or tonnes, pre-aggregated by the caller (monthly aggregates, or lines for partial months). |
| `schedule` | Tier points and rule (retroactive / incremental / interpolated with hurdle or floor, capped above). |
| `condition` | Supplier, period plus kind: **Rated** (driver + payout base; growth driver with form and reference) or **Fixed** (pro rata). |
| `estimate` | The three methods; the result carries method, projected bases, rate and amount. |
| `settlement` | Interim claims and the final true-up. |

`error.rs` grows a variant per failure class (currency mismatch, invalid period, invalid
schedule, ...), each with a Display test.

## Validation at construction

- Tier thresholds strictly ascending; rates non-negative.
- Incremental tiers require driver and payout base to be the same base: a payout cannot be
  sliced by a different driver.
- Periods non-empty (start ≤ end); buckets inside the condition's period.
- Currencies match between condition, buckets and amounts.

## Property tests (1000 cases each)

- Retroactive and incremental payouts never decrease as the base grows.
- Incremental payouts are continuous at the thresholds.
- Interpolated rates equal the tier rate at each point and stay between neighbouring points.
- Pro-rata slices of a fixed amount sum to the total.
- A run-rate estimate equals the actuals once the period is complete.
- Interim claims plus the true-up equal the final amount.
- `Money` addition is commutative and associative within one currency.

## Out of scope

Storage, imports, FX conversion, accrual bookings, GUI: later milestones.

## Decisions during implementation

Settled while building M1; they amend the plan above.

| Topic | Decision |
|---|---|
| Per-tonne payouts | Dropped: the only tonnes condition uses tonnes as its growth **driver** and pays a % of net purchase value. A condition is **Rated** or **Fixed**; tonnes are a driver measure only. |
| Supplier | A condition carries its supplier; every base must belong to it (fixed amounts have no base but still a supplier). |
| Country filters | Only on sales bases, since purchase lines carry no customer country. A sales line without a country never passes a restricted country filter; the import (M2) should reject such lines. |
| Tier thresholds | Inclusive: "from 1M, 2%" applies at exactly 1M. Thresholds strictly ascend. |
| Interim settlement of growth | None: growth conditions settle only at period end (user decision). Interim claims apply to volume conditions. |
| Fixed settlement | Claimed by instalment due dates; the instalments must add up to the amount. Earning stays pro rata by days. |
| Claim rounding | Each claim rounds the cumulative entitlement and deducts earlier claims, so all claims add up to the rounded final entitlement to the cent. A negative true-up is a refund owed to the supplier. |
| Estimates | Use only figures dated by the estimate date, so an estimate can be reproduced for any past date. The prior-year profile reads last year to the same day; growth compares the projection with the whole reference period. |
| Currencies | The euro plus the ECB reference-rate currencies; any other code is rejected when an amount is built. |
