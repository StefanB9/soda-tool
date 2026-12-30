mod annex;
mod columns;
mod compare;
mod german;
mod pages;
mod parse;
mod supplement;

use anyhow::{Context, Result};
use rust_decimal::Decimal;

use super::{Contract, ContractCell, ContractError, ContractLine, ContractPage, read_contracts};

/// A contract with invented terms. A line is its height, then its cells, each
/// with its left edge. An empty line starts a page.
pub(super) const ENGLISH: &str = "\
0 | 17 Docusign Envelope ID: 1
27 | 32 Annex 1 - Condition Agreement
46 | 32 This 2nd renewal relates to the Annual Agreement signed with Acme on Sea on 14.03.2020, and
55 | 32 will be valid until 31.12.2025
76 | 32 Conditions I (on-invoice discounts)
87 | 505 Wet, small
97 | 32 Range | 323 All | 415 Dry 30L
108 | 520 8L
126 | 32 Base (Price list) | 321 2025 | 421 2025 | 521 2025
138 | 32 Currency | 323 EUR | 423 EUR | 523 EUR
157 | 32 Operational support | 320 2.15% | 420 2.15% | 520 2.15%
205 | 32 Conditions II (Payment Terms)
243 | 32 Payment Terms 1 | 252 50 days | 320 3.00% | 420 3.00% | 520 3.00%
282 | 32 Conditions III (off-invoice discounts)
292 | 300 paid on Net I | 400 paid on Net I | 500 paid on Net I
302 | 32 Bonus Agreement¹⁾⁵⁾ | 255 < 10 % | 420 0.00% | 520 0.00%
312 | 32 Calculated on: | 250 >= 10 % | 420 3.4% | 520 0.3%
322 | 32 Total Purchasing Volume Running
327 | 250 >= 20 % | 420 0.00% | 520 0.6%
331 | 32 Year
341 | 32 Payment at Year End | 250 >= 30 % | 420 0.00% | 520 2.7%
381 | 32 Expected Bonus Level³⁾ | 250 >= 10 % | 420 3.4% | 520 0.3%
400 | 32 Promo Rabatt¹⁾ | 215 Half-Yearly payment | 320 3.10% | 420 3.10% | 520 3.10%
410 | 32 Marketing Rabatt²⁾ | 215 Quarterly payment | 320 9.00% | 420 9.00% | 520 8.00%
420 | 32 Condition Name 7 | 215 Quarterly payment | 320 0.00% | 420 0.00% | 520 0.00%
459 | 32 Autoshipment Discount¹⁾ | 215 Quarterly payment | 320 4.00% | 420 4.00% | 520 4.00%
469 | 32 Calculated on:
479 | 32 Total Sales Price Sold with
489 | 32 Autoshipment
509 | 32 Shop Consultant²⁾⁶⁾ | 215 Quarterly payment | 415 80,000
530 | 32 Net III = Net Total | 320 71.5% | 420 68.5% | 520 72.5%
540 | 32 Footnotes
548 | 32 1)
552 | 38 Considered as purchase price reduction (=\"Entgeltminderung\"). The supplier issues a \
                                  credit note.
560 | 32 2)
563 | 38 Considered as service. We issue an invoice.
573 | 32 3)
577 | 38 Non-binding basis for calculation of discount rates.
587 | 32 5)
591 | 38 Interpolation - This condition will be linearly interpolated between the bonus levels.
597 | 32 6)
600 | 38 Deviating term - This condition is valid only from 01.01.2025 until 31.05.2025.
610 | 32 Other conditions
625 | 32 Sales reports - Reports are sent
635 | 32 every month.
652 | 32 Growth bonus - For small packs a bonus of 3,4%
662 | 32 is agreed, if purchases grow.
748 | 300 1/2

0 | 17 Docusign Envelope ID: 1
23 | 32 II. Interpolated Bonus Example
329 | 32 III. Term of the Agreement
340 | 32 This Conditions Agreement is valid from 01.01.2025 until 31.12.2025. Unless terminated,
350 | 32 it shall automatically be extended for another year.
371 | 32 Supplier | 282 Shop
410 | 32 Date | 69 29-Apr-2025";

/// The German template with a single range and a fixed term.
pub(super) const GERMAN: &str = "\
0 | 32 Annex 1 - Konditionsvereinbarung
9 | 32 Diese erste Verlängerung bezieht sich auf die Rahmenvereinbarung mit Bolt GmbH, welche am \
                                 01.02.2020
18 | 32 unterzeichnet wurde.
30 | 32 Kondition I (Rechnungsrabatte)
40 | 32 Produktgruppe (PG) | 420 All
50 | 32 Basis (Preisliste) | 421 2026
60 | 32 Währung | 423 EUR
70 | 32 Kondition III (nachgelagerte Vergütung)
80 | 32 Werbung²⁾ | 215 Quarterly payment | 420 2,15%
90 | 32 Budget¹⁾ | 215 One-off payment | 415 1.250.000
100 | 32 Netto III = Netto Total | 420 97,85%
110 | 32 Fußnoten
120 | 32 1) Abrechnung als Entgeltminderung. Der Lieferant erstellt eine Gutschrift.
130 | 32 2) Abrechnung als Service. Wir erstellen eine Rechnung.
140 | 32 II. Gültigkeit & Laufzeit der Vereinbarung
150 | 32 Diese Konditionsvereinbarung gilt vom 01.01.2026 bis 31.12.2026.";

/// Letters are about 4.5 points wide.
pub(super) fn pages(text: &str) -> Result<Vec<ContractPage>> {
    text.split("\n\n").map(page).collect()
}

fn page(text: &str) -> Result<ContractPage> {
    let lines = text.lines().filter(|line| !line.is_empty()).map(|line| {
        let (top, cells) = line.split_once(" | ").context("no cells")?;
        let cells = cells.split(" | ").map(|cell| {
            let (left, text) = cell.split_once(' ').context("no text")?;
            let left: f64 = left.parse()?;
            let letters: u32 = text.chars().count().try_into()?;
            Ok(ContractCell {
                left,
                right: left + 4.5 * f64::from(letters),
                text: text.to_owned(),
            })
        });
        Ok(ContractLine {
            top: top.parse()?,
            cells: cells.collect::<Result<_>>()?,
        })
    });
    Ok(ContractPage {
        lines: lines.collect::<Result<_>>()?,
    })
}

/// The first contract of some pages.
pub(super) fn read_contract(pages: &[ContractPage]) -> Result<Contract, ContractError> {
    let first = read_contracts(pages).into_iter().next();
    first.unwrap_or(Err(ContractError::NoText))
}

/// A share written in percent.
pub(super) fn percent(text: &str) -> Result<Decimal> {
    Ok((text.parse::<Decimal>()? / Decimal::ONE_HUNDRED).normalize())
}
