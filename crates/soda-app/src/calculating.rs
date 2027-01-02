//! Reads the sheets a calculation needs and calculates every condition.

use std::thread;

use anyhow::{Context, Result, anyhow};
use soda_core::{CONDITIONS, Calculation, CalculationSheets, INFO, calculate};
use soda_excel::Workbook;

use crate::{book::FIGURES, checking::BASE, sheet::sheet};

/// Calculates the conditions of a workbook.
pub(crate) fn calculate_workbook(bytes: Vec<u8>) -> Result<Calculation> {
    calculate_opened(&Workbook::open(bytes)?)
}

/// Calculates the conditions of an opened workbook.
pub(crate) fn calculate_opened(workbook: &Workbook) -> Result<Calculation> {
    let read = |name| move || sheet(workbook, name);
    let [conditions, figures, base, info] = thread::scope(|scope| {
        [CONDITIONS, FIGURES, BASE, INFO]
            .map(|name| scope.spawn(read(name)))
            .map(|thread| {
                let failed = |_| anyhow!("reading a sheet failed unexpectedly");
                thread.join().map_err(failed)?
            })
    });
    calculate(&CalculationSheets {
        conditions: &conditions?,
        figures: &figures?,
        base: &base?,
        info: &info?,
    })
    .context("cannot calculate the workbook's conditions")
}

/// Builds workbooks for tests.
#[cfg(test)]
pub(crate) mod test_support {
    use anyhow::Result;
    use rust_xlsxwriter::Workbook as Writer;

    use crate::book::test_support::{fill, saved_by_excel};

    /// The columns a calculation needs.
    const HEAD: [&str; 29] = [
        "Condition ID",
        "Supplier (manual)",
        "Marker Supplier (manual)",
        "Currency (manual)",
        "Description (on JV)",
        "Invoicing",
        "JV SIGNED",
        "status of agreement (categorisation)",
        "Condition to be not considered",
        "Match Manual Entries",
        "Identifier (for match only)",
        "Levels in € / %",
        "Interpolation",
        "Incremental bonus",
        "Agreed Base 2025",
        "Base 2026",
        "Growth level 1",
        "Discount in € / %",
        "Discount level 1",
        "Condition date (one-off)",
        "% Growth of PV",
        "Reached Level",
        "reached Level in %",
        "value considered (€)",
        "To be invoiced Q1 (curr.)",
        "To be invoiced Q2 (curr.)",
        "To be invoiced Q3 (curr.)",
        "To be invoiced Q4 (curr.)",
        "PV YE est. (curr.)",
    ];

    /// 40 EUR a year more than recorded.
    const ESTIMATES: &[&[&str]] = &[
        &[
            "Supplier (manual)",
            "Contractor",
            "Status SAT",
            "Delta Actual",
        ],
        &["Acme", "Shop AG", "signed", "40"],
    ];

    /// A workbook set to Q3 2026 for the outputs. Acme's conditions get 2% of
    /// 100, 200 and 300 EUR, spread 40 to 60 over the accounts 7 and 8; SAP
    /// has Q1 and Q2. Each has a number, "Service" or another kind, what
    /// Excel wants to invoice for Q3 and what SAP shows for it; 6 is right.
    pub(crate) fn output_book(conditions: &[[&str; 4]]) -> Result<Vec<u8>> {
        outputs(conditions, "Acme-X", "300")
    }

    /// The same before the purchases of Q3 are known.
    pub(crate) fn output_book_without_q3(conditions: &[[&str; 4]]) -> Result<Vec<u8>> {
        outputs(conditions, "Acme-late", "0")
    }

    fn outputs(conditions: &[[&str; 4]], marker: &str, third: &str) -> Result<Vec<u8>> {
        const EXTRA: [&str; 20] = [
            "Contractor",
            "SAP No.",
            "Different Invoice Recipient",
            "Manual Invoicing",
            "Creditor name (SAP)",
            "Company SAP",
            "period of performance",
            "Considered as…",
            "PV Q1 (curr.)",
            "PV Q2 (curr.)",
            "PV Q3 (curr.)",
            "PV Q4 (curr.)",
            "reached Level in currency",
            "Actually invoiced (curr.) Q1",
            "Actually invoiced (curr.) Q2",
            "Actually invoiced (curr.) Q3",
            "Actually invoiced (curr.) Q4",
            "value YE est. (€)",
            "DE Imports PV Share",
            "DE Local PV Share",
        ];
        let head: Vec<&str> = HEAD.into_iter().chain(EXTRA).collect();
        let mut above = vec!["reporting Quarter", "Q3"];
        above.resize(head.len() - 2, "");
        above.extend(["7", "8"]);
        let lines: Vec<Vec<&str>> = conditions
            .iter()
            .map(|&[id, kind, due, sap]| {
                let calculated = [
                    id,
                    "Acme",
                    marker,
                    "EUR",
                    "Bonus",
                    "quarterly",
                    "yes",
                    "certain",
                    "",
                    "",
                    "",
                    "in €",
                    "no",
                    "no",
                    "",
                    "1000",
                    "0",
                    "in %",
                    "0.02",
                    "",
                    "",
                    "1",
                    "0.02",
                    "20",
                    "2",
                    "4",
                    due,
                    "0",
                    "1000",
                ];
                let extra = [
                    "Shop AG",
                    "77",
                    "",
                    "",
                    "#Acme Ltd.",
                    "10",
                    "0107202630092026",
                    kind,
                    "100",
                    "200",
                    third,
                    "0",
                    "",
                    "2",
                    "4",
                    sap,
                    "0",
                    "20",
                    "0.4",
                    "0.6",
                ];
                calculated.into_iter().chain(extra).collect()
            })
            .collect();
        let mut rows: Vec<&[&str]> = vec![&above, &head];
        rows.extend(lines.iter().map(Vec::as_slice));
        let upload: &[&[&str]] = &[
            &["Sachkonto", "Condition ID SAP"],
            &["1", "old"],
            &["1", "old"],
            &["1", "old"],
            &["1", "old"],
        ];
        book(
            &rows,
            &[("SAP Upload ENTG", upload), ("SAT_EST_CALC", ESTIMATES)],
        )
    }

    /// A workbook set to Q3 2026 with conditions of 2% on Acme's 1000 EUR.
    /// Each has a number and the value Excel shows for it; 20 is right.
    pub(crate) fn calculation_book(conditions: &[(&str, &str)]) -> Result<Vec<u8>> {
        let lines: Vec<[&str; 29]> = conditions
            .iter()
            .map(|&(id, value)| {
                [
                    id, "Acme", "Acme-X", "EUR", "Bonus", "annually", "yes", "certain", "", "", "",
                    "in €", "no", "no", "", "1000", "0", "in %", "0.02", "", "", "1", "0.02",
                    value, "0", "0", "0", "20", "1000",
                ]
            })
            .collect();
        let mut rows: Vec<&[&str]> = vec![&["reporting Quarter", "Q3"], &HEAD];
        rows.extend(lines.iter().map(<[_; 29]>::as_slice));
        book(&rows, &[])
    }

    /// A workbook with the sheets of a calculation and some more.
    fn book(conditions: &[&[&str]], more: &[(&str, &[&[&str]])]) -> Result<Vec<u8>> {
        let mut writer = Writer::new();
        let sheets: [(&str, &[&[&str]]); 4] = [
            ("Combined - Details", conditions),
            (
                "Manual Entries",
                &[&[
                    "Supplier",
                    "Description",
                    "Q1",
                    "Q2",
                    "Q3",
                    "Q4",
                    "PV YE est.",
                    "PV 2025",
                ]],
            ),
            (
                "Base Data",
                &[
                    &[
                        "Match Supplier & Contractor",
                        "Sum of PV Q1 2026",
                        "Sum of PV Q2 2026",
                        "Sum of PV Q3 2026",
                        "Sum of PV Q4 2026",
                        "Sum of PV 2025 FY",
                        "Sum of PV 2026 YE (est.)",
                    ],
                    &["Acme-X", "100", "200", "300", "0", "800", "1000"],
                    &["Acme-late", "100", "200", "0", "0", "800", "1000"],
                ],
            ),
            (
                "Info",
                &[
                    &["Exchange rates", "link"],
                    &["EUR", "1"],
                    &[],
                    &["Reporting Month", "46234"],
                ],
            ),
        ];
        for (name, rows) in sheets.iter().chain(more) {
            fill(writer.add_worksheet().set_name(*name)?, 0, rows)?;
        }
        saved_by_excel(writer.save_to_buffer()?)
    }
}

#[cfg(test)]
mod tests {
    use soda_core::{Calculated, Quarter};

    use super::{test_support::calculation_book, *};

    #[test]
    fn test_calculate_workbook_compares_every_condition() -> Result<()> {
        let book = calculation_book(&[("W-1", "20"), ("W-2", "25")])?;
        let found = calculate_workbook(book)?;
        assert_eq!(found.quarter, Quarter::new(2026, 3));
        let differs: Vec<bool> = found.conditions.iter().map(Calculated::differs).collect();
        assert_eq!(differs, [false, true]);
        Ok(())
    }

    #[test]
    fn test_calculate_workbook_names_a_missing_sheet() -> Result<()> {
        let mut writer = rust_xlsxwriter::Workbook::new();
        writer.add_worksheet().set_name("Info")?;
        let error = calculate_workbook(writer.save_to_buffer()?).err();
        let error = error.map(|error| format!("{error:#}"));
        assert_eq!(
            error.as_deref(),
            Some(
                "cannot use the sheet \"Combined - Details\": the workbook has no sheet named \
                 \"Combined - Details\""
            )
        );
        Ok(())
    }
}
