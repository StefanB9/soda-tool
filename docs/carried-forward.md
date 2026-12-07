# Carried forward

Open questions and gaps that outlive the milestone that found them.

| Raised | Item | Status |
|---|---|---|
| 2026-12-03 | **Re-import semantics.** How ERP exports overlap over time is unknown. Designing for replace-by-period (an import declares its period and supersedes earlier lines of that source and period; history kept) until export samples are in. | Resolved 2026-12-06 (M2 plan): a batch replaces the months it covers for its source; earlier batches stay traceable. |
| 2026-12-03 | **SAP upload template.** Column layout, account and cost-centre conventions of the journal-entry upload file. | Partly resolved 2026-12-06: two layouts seen locally. Purchase price reductions are credit notes split across G/L accounts by each account's share of the supplier's purchases; services are invoiced through an SD order upload. Details in the M7 plan. |
| 2026-12-03 | **Agreement Excel sheet layout.** Needed for the sheet import and the corrected-sheet export. | Sheet received 2026-12-06 (local only); layout to be planned in M4. |
| 2026-12-03 | **Base data in a foreign currency.** M1 requires a condition's base buckets to be in the condition's currency. Purchases invoiced in another currency need converting to the condition's currency (which rate and date?) before calculation. | Largely resolved 2026-12-06: purchase rows carry the document-currency amount, so a condition in that currency uses it directly. Rows in a third currency remain: decide with FX in M5. |
| 2026-12-06 | **Autoship sales export.** A separate export; its column names are unknown. | Open: needs a sample. |
| 2026-12-06 | **Flat sales export.** Seen only as per-article crosstabs; the target-country column and month layout need a real sample. | Open: needs a sample. |
| 2026-12-06 | **Growth against the supplier's market.** One condition compares the company's growth with the supplier's own market growth (or a manually set growth). Not an M1 mechanic. | Open: plan with M4 agreements. |
| 2026-12-06 | **G/L account split of purchases.** The SAP upload spreads a condition over G/L accounts by purchase share, from a separate quarterly export by G/L account. | Open: import and split in M7. |
| 2026-12-06 | **Article and list-price bases.** Units × list price is entered as supplier-report figures for now; an article master and price import could replace that if more cases appear. | Open: revisit when a second case appears. |
| 2026-12-07 | **Corrections without purchases.** A correction whose company code and vendor appear in no current purchase row cannot be tied to a supplier and is not counted or reported. | Open: decide whether to report them per vendor. |
| 2026-12-07 | **Main-supplier mapping sheet.** No real workbook holds a main-supplier column yet; the mapping profile is tested on synthetic sheets only. | Open: needs a sample. |
