# M2: Store and imports

Approved 2026-12-06. Part of the [roadmap](00-roadmap.md).

Base data gets into the tool and out again as the monthly figures the M1 engine calculates
on: BI exports are imported into a local SQLite store, figures from supplier reports and manual
adjustments are entered, and the store builds a `BaseSeries` for any scope. Conditions are not
stored yet (M4).

## What the real files show

Checked against the company's current workbooks, which stay local and are never committed.

- **Purchases** come from a BI purchase cube as Excel workbooks (`.xlsm`, Analysis for Office).
  They are **monthly aggregates**, not invoice lines: one row per supplier, purchasing org,
  company code, SAP vendor and posting period, with the amount in document currency and in
  local currency (EUR). Two layouts occur: a **flat list** (one row per month) and a
  **crosstab** (months as columns).
- **Purchase corrections** are SAP document lines (vendor, account, posting period, amounts,
  category) kept in a separate sheet. The purchase volume used today is BI volume **plus**
  corrections.
- **Sales** come from a BI sales cube: net sales (EUR) or quantities by main supplier, article,
  month and target country, in varying layouts. **Autoship** sales come from a separate export.
- **Tonnes** matter for one growth condition only, whose sheet lists per article the nominal
  weight (text such as `15.000,00 G`) and the year-to-date quantity for this and last year.
- **Product-group bases** and **list-price bases** (units × list price) come from supplier
  reports, entered by hand.
- **Supplier identity** is *Supplier (manual)* + *contractor*. The contractor follows from the
  company code. For a "BP split" a condition covers only some of the supplier's SAP vendors.
  Sales rows name a *main supplier* that is mapped to Supplier (manual) + contractor.
- **FX**: the workbooks use the **BMF monthly rates** (monthly averages of ECB reference rates),
  typed into a rates sheet: month, one column per currency, provisional or final.
- **Volume**: tens of thousands of rows a year, not millions.

## Decisions

| Topic | Decision |
|---|---|
| File format | `.xlsx` / `.xlsm` read directly, flat **and** crosstab layouts. |
| Columns | **Built-in profiles**, one per source. A profile finds its header row by name (case and whitespace ignored, known aliases accepted) and skips BI filter blocks and unit rows. A missing column fails the import, naming the expected headers. New aliases need a code change. |
| Supplier key | Supplier (manual) + contractor. A company-code → contractor table lives in the store. A purchase base may be limited to listed SAP vendors (BP split). |
| Sales supplier | A **main-supplier mapping** (main supplier id → Supplier (manual) + contractor), imported from a sheet and editable. Unmapped rows are stored, listed after each import, and count once mapped: the mapping is applied when figures are read, so no re-import. |
| Corrections | Imported as their own source. By default the purchase base is BI volume + corrections. **Manual adjustments** (supplier, optional vendor, month, amount, currency, reason) on top. |
| Autoship | A separate source with its own profile. |
| Tonnes | A dedicated import of the per-article layout (article, nominal weight, quantity per year). The user states the date range the quantities cover; tonnes = Σ quantity × nominal weight, one bucket per year. |
| Supplier reports | Figures entered **per supplier, product group and month**: value (and tonnes where needed), report date, note. A correction supersedes an entry and keeps its history. List-price bases are entered this way too. |
| Re-import | Every import is a **batch** (source, file name, size, sheet, months covered, row count, who, when). A batch **replaces the months it covers** for its source; earlier batches stay stored and traceable. |
| Granularity | Every imported row is kept with its batch, sheet and row number. Monthly figures are derived on read. |
| FX rates | **BMF monthly** rates from a rates sheet. A later import turns provisional into final and keeps the history. (Replaces the roadmap's ECB decision.) |
| Currency of bases | EUR conditions use the local (EUR) amounts. A condition in another currency uses rows whose document currency is that currency. Rows in a third currency are reported, not converted (conversion: M5). |
| Store | SQLite via **sqlx** with **compile-time checked queries** wherever possible, behind a repository trait. Migrations embedded and run at start-up. |
| Crates | `soda-import` (parsing, no file access) and `soda-store` (sqlx); the CLI reads files and wires both. |
| Database file | `%APPDATA%\soda\soda.db` by default; `--db` or `SODA_DB` overrides. |

## Crates and dependencies

```
soda-core   ←  soda-import  ←┐
     ↑                       ├── soda (CLI)
     └──────  soda-store   ←─┘
```

`soda-import` and `soda-store` do not depend on each other; the CLI hands parsed batches to the
store.

All versions in `[workspace.dependencies]`, `default-features = false`. Versions are checked
again when implementation starts.

- `calamine = { version = "0.39", default-features = false }` in `soda-import`: reads
  `.xlsx`/`.xlsm` from any `Read + Seek`, so parsing works on in-memory bytes. Pure Rust, the
  established Excel reader. Excel serial dates are converted with `jiff`, so no `dates` feature.
  Alternatives: CSV only (an extra manual step per export and decimal-comma pitfalls), `umya`
  (heavier, read/write).
- `sqlx = { version = "0.9", default-features = false, features = ["runtime-tokio", "sqlite",
  "macros", "migrate"] }` in `soda-store`: compile-time checked SQL, embedded migrations, and
  the same API for a later PostgreSQL store. Chosen over rusqlite (no checked queries) and
  diesel (heavier ORM).
- `tokio = { version = "1.54", default-features = false, features = ["rt", "macros"] }` in
  `soda-store` (tests) and `soda`: the runtime sqlx needs. Current-thread runtime only; add
  `time` for `tokio::time::timeout` in tests.
- `rust_xlsxwriter = { version = "0.105", default-features = false }`, **dev-dependency** of
  `soda-import`: builds synthetic test workbooks in the tests, so no real data is ever a
  fixture.

**Checked queries offline.** The query metadata in `.sqlx/` is committed and builds use
`SQLX_OFFLINE=true`. `cargo xtask db-prepare` creates a scratch database, runs the migrations
and refreshes `.sqlx/`; `cargo xtask check` fails when the metadata is stale. Lessons from
earlier sqlx work: a migration edit needs a touched source file to recompile, and a new module
may need a clean of the store crate.

## Core additions (`soda-core`)

| Item | Contents |
|---|---|
| `Contractor`, `CompanyCode`, `VendorNo` | Validated identifiers. |
| `SupplierId` | Becomes Supplier (manual) + contractor. |
| `Scope` | Optional SAP-vendor filter (`Filter<VendorNo>`), purchases only, like the country filter on sales. |
| `Dimensions` | Gains the vendor. |
| `Month` | A calendar month (year + month) with its `Period`, the unit of all imported figures. |

## Import profiles (`soda-import`)

Each profile turns a sheet into typed rows or a list of errors (sheet, row, column, what was
expected). An import is all-or-nothing.

| Source | Required fields | Layouts |
|---|---|---|
| Purchases | month (year + posting period), company code, vendor, Supplier (manual), purchasing org, document currency, document amount, local amount | flat, crosstab (months as columns) |
| Purchase corrections | month, company code, vendor, document currency, document amount, local amount, category | flat |
| Sales | month, main supplier id, target country, net sales | flat, crosstab |
| Autoship sales | as sales; final column names from the first sample | flat, crosstab |
| Article tonnes | article, nominal weight, quantity per year; the date range is given at import | flat |
| BMF rates | month, one column per currency, provisional / final | flat |
| Main-supplier mapping | main supplier id, Supplier (manual), purchasing org or contractor | flat |

Parsing rules: header rows are found by name within the first rows; BI unit rows (`EUR`, `PC`)
and repeated header rows are skipped; numbers come as numeric cells or as text in German or
English format; crosstab month headers are `1..12` with the year from the sheet's year field,
or `MM.YYYY`. An ambiguous year fails the import.

## Store (`soda-store`)

Tables, all with audit fields (created by, created at):

- `contractor` (company code, name, purchasing org), `main_supplier_map`.
- `import_batch`, `batch_month` (which months a batch covers).
- `purchase_row`, `correction_row`, `sales_row` (with an autoship flag by source),
  `article_tonnes_row`, `fx_rate`. Each row keeps its batch, sheet and row number.
- `supplier_figure`, `adjustment`: entered by hand, superseded rather than updated.

A row is **current** when no later batch of the same source covers its month. The repository
trait offers, among others: record a parsed batch, list batches, set the mapping, enter figures
and adjustments, read rates, and **`base_series(scope, measure, period, currency)`**, which
returns the M1 `BaseSeries` of monthly buckets plus the rows it could not use (unmapped, third
currency).

## CLI

| Command | Does |
|---|---|
| `soda import <source> <file> [--sheet] [--from --to]` | Parse and store a batch; print months covered, rows, unmapped and skipped rows. |
| `soda batches` | List batches and what replaced what. |
| `soda base <supplier> <contractor> <base> <from> <to>` | Monthly figures for a scope, plus unusable rows. |
| `soda map …`, `soda figure …`, `soda adjust …`, `soda rates` | Mapping, supplier-report figures, adjustments, rates. |

## Tests

- Every profile: header detection, aliases, both layouts, number formats, each error.
- Properties (1000 cases): column order, extra columns and blank rows do not change the
  parsed rows; for any import order the current figures equal the latest batch per month;
  monthly buckets sum to the current rows.
- Store tests on in-memory SQLite, `#[tokio::test]` with `tokio::time::timeout`.
- One end-to-end CLI test: import synthetic workbooks, read a `BaseSeries`, calculate with M1.

## Out of scope

Conditions in the store (M4); FX conversion of bases (M5); G/L account split of purchases for
the SAP upload (M7); growth measured against a supplier's own market growth (carried forward);
an article master or list-price import.

## Implementation decisions

Settled while implementing, checked against the real workbooks where they apply.

| Topic | Decision |
|---|---|
| Crosstab purchases | Without document-currency columns the amounts are EUR (document = local). |
| Blank amounts | A row with both amounts blank is skipped; a single blank amount is zero (an FX difference posted in one currency only). |
| Suppressed keys | BI crosstabs leave repeated keys blank; they are filled from the row above. |
| Number precision | Numeric cells are read to Excel's 15 significant digits, so formula noise does not reach the store. |
| Unit rows | `EUR`, `PC` etc. are skipped only above the first data row, since country codes look the same. |
| Hidden sheets | Without `--sheet`, only visible sheets count (Analysis for Office keeps a hidden state sheet). |
| Correction categories | All categories count, including older years' purchase discounts and extra costs (confirmed 2026-12-07). |
| Corrections' supplier | A correction belongs to the supplier its company code and vendor were bought from in current purchase rows; a vendor serving several suppliers is reported, not counted. |
| Base source | A base uses imported rows (plus adjustments) **or** supplier figures, never both (decided 2026-12-07). |
| Tonnes | Sales tonnes come from article rows; purchases and autoship sales have no tonnes source yet. |
| Article ranges | `--from`/`--to` name the days in one year; each year column covers the same days of its year (29 February becomes the 28th). |
| Currencies | Purchases use the euro amount for EUR bases and the document amount in the document currency; sales are EUR only; anything else is reported as left out (conversion is M5). |
| Rates | Per month and currency the latest final rate wins; a provisional rate never replaces a final one. |
| Months outside the period | A month that reaches outside the requested period is reported, not split. |
| CLI | Adds `soda contractor` / `contractors` (company code → contractor and purchasing org), which the plan's table left out. |
