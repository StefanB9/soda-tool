//! The main-supplier mapping: which supplier a sales main supplier belongs to.

use std::{collections::BTreeMap, fmt};

use soda_core::{Contractor, MainSupplierId, PurchasingOrg, SupplierName};

use crate::{CellProblem, ImportError, Sheet, header::Column, reader::Reader};

const MAIN_SUPPLIER: Column =
    Column::required("PhyA Main Supplier", &["main_supplier_id", "Main supplier"]);
const SUPPLIER: Column = Column::required("Supplier (manual)", &[]);
const ORG: Column = Column::optional("Pur. Org.", &["Purch. Org.", "Purchase Organization"]);
const CONTRACTOR: Column = Column::optional("Contractor", &[]);
const COLUMNS: [Column; 4] = [MAIN_SUPPLIER, SUPPLIER, ORG, CONTRACTOR];
const OWNER_COLUMNS: &str = "Pur. Org. or Contractor";

/// Who holds the agreement: named directly, or by the purchasing org the
/// store maps to a contractor.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Owner {
    /// The purchasing organisation.
    PurchasingOrg(PurchasingOrg),
    /// The contractor itself.
    Contractor(Contractor),
}

impl fmt::Display for Owner {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::PurchasingOrg(org) => write!(f, "{org}"),
            Self::Contractor(contractor) => write!(f, "{contractor}"),
        }
    }
}

/// One main supplier and the supplier it belongs to.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MappingRow {
    /// The sheet row of its first line, as Excel counts.
    pub row: usize,
    /// The main supplier, as sales data names it.
    pub main_supplier: MainSupplierId,
    /// The supplier's BI name.
    pub supplier: SupplierName,
    /// The contractor, directly or by purchasing org.
    pub owner: Owner,
}

/// Reads a mapping sheet. Repeated identical lines count once, such as a
/// sales table with the mapping looked up per line; conflicting lines for one
/// main supplier are errors.
pub fn mapping(sheet: &Sheet) -> Result<Vec<MappingRow>, ImportError> {
    let mut reader = Reader::new(sheet, &COLUMNS)?;
    let (org, contractor) = (
        reader.header().position(&ORG).is_some(),
        reader.header().position(&CONTRACTOR).is_some(),
    );
    if !org && !contractor {
        return Err(ImportError::NoHeaderRow {
            sheet: sheet.name().to_owned(),
            expected: vec![MAIN_SUPPLIER.name(), SUPPLIER.name(), OWNER_COLUMNS],
        });
    }
    let data_rows = reader.data_rows(&COLUMNS);
    let mut seen: BTreeMap<MainSupplierId, MappingRow> = BTreeMap::new();
    let mut rows = Vec::with_capacity(data_rows.len());
    for row in data_rows {
        let main_supplier = reader.text(row, &MAIN_SUPPLIER, MainSupplierId::new);
        let supplier = reader.text(row, &SUPPLIER, SupplierName::new);
        let owner = if contractor {
            reader.text(row, &CONTRACTOR, |text| {
                Contractor::new(text).map(Owner::Contractor)
            })
        } else {
            reader.text(row, &ORG, |text| {
                PurchasingOrg::new(text).map(Owner::PurchasingOrg)
            })
        };
        let (Some(main_supplier), Some(supplier), Some(owner)) = (main_supplier, supplier, owner)
        else {
            continue;
        };
        if let Some(earlier) = seen.get(&main_supplier) {
            if earlier.supplier != supplier || earlier.owner != owner {
                reader.problem::<()>(
                    row,
                    &SUPPLIER,
                    CellProblem::Invalid(format!(
                        "main supplier {main_supplier} is already mapped to {} ({}) in row {}",
                        earlier.supplier, earlier.owner, earlier.row
                    )),
                );
            }
            continue;
        }
        let mapped = MappingRow {
            row: Sheet::excel_row(row),
            main_supplier: main_supplier.clone(),
            supplier,
            owner,
        };
        seen.insert(main_supplier, mapped.clone());
        rows.push(mapped);
    }
    reader.finish(rows)
}

#[cfg(test)]
mod tests {
    use anyhow::{Result, bail};
    use soda_core::{Contractor, MainSupplierId, PurchasingOrg, SupplierName};

    use super::*;
    use crate::{
        Cell, CellProblem, ImportError, Sheet,
        test_support::{n, t},
    };

    fn sheet(rows: Vec<Vec<Cell>>) -> Sheet {
        Sheet::from_rows("Mapping", rows)
    }

    fn header() -> Vec<Cell> {
        vec![
            t("main_supplier_id"),
            t("main_supplier_name"),
            t("Supplier (manual)"),
            t("Pur. Org."),
        ]
    }

    #[test]
    fn test_mapping_reads_main_suppliers_once_each() -> Result<()> {
        let rows = mapping(&sheet(vec![
            header(),
            vec![n(30.0), t("ACME DE"), t("Acme"), t("ORG1")],
            vec![n(30.0), t("ACME DE"), t("Acme"), t("ORG1")],
            vec![n(31.0), t("ACME PL"), t("Acme"), t("ORG2")],
        ]))?;
        assert_eq!(
            rows,
            vec![
                MappingRow {
                    row: 2,
                    main_supplier: MainSupplierId::new("30")?,
                    supplier: SupplierName::new("Acme")?,
                    owner: Owner::PurchasingOrg(PurchasingOrg::new("ORG1")?),
                },
                MappingRow {
                    row: 4,
                    main_supplier: MainSupplierId::new("31")?,
                    supplier: SupplierName::new("Acme")?,
                    owner: Owner::PurchasingOrg(PurchasingOrg::new("ORG2")?),
                },
            ]
        );
        Ok(())
    }

    #[test]
    fn test_mapping_accepts_a_contractor_column() -> Result<()> {
        let rows = mapping(&sheet(vec![
            vec![
                t("PhyA Main Supplier"),
                t("Supplier (manual)"),
                t("Contractor"),
            ],
            vec![n(30.0), t("Acme"), t("Retail AG")],
        ]))?;
        assert_eq!(
            rows.first().map(|row| row.owner.clone()),
            Some(Owner::Contractor(Contractor::new("Retail AG")?))
        );
        Ok(())
    }

    #[test]
    fn test_mapping_rejects_conflicting_lines() -> Result<()> {
        let result = mapping(&sheet(vec![
            header(),
            vec![n(30.0), t(""), t("Acme"), t("ORG1")],
            vec![n(30.0), t(""), t("Other"), t("ORG1")],
        ]));
        let Err(ImportError::Rows { problems, .. }) = result else {
            bail!("expected Rows, got {result:?}");
        };
        let found: Vec<(usize, &str, CellProblem)> = problems
            .iter()
            .map(|p| (p.row, p.column, p.problem.clone()))
            .collect();
        assert_eq!(
            found,
            vec![(
                3,
                "Supplier (manual)",
                CellProblem::Invalid(
                    "main supplier 30 is already mapped to Acme (ORG1) in row 2".to_owned()
                )
            )]
        );
        Ok(())
    }

    #[test]
    fn test_mapping_needs_an_org_or_contractor_column() -> Result<()> {
        match mapping(&sheet(vec![vec![
            t("main_supplier_id"),
            t("Supplier (manual)"),
        ]])) {
            Err(ImportError::NoHeaderRow { expected, .. }) => {
                assert_eq!(
                    expected,
                    vec![
                        "PhyA Main Supplier",
                        "Supplier (manual)",
                        "Pur. Org. or Contractor"
                    ]
                );
            }
            other => bail!("expected NoHeaderRow, got {other:?}"),
        }
        Ok(())
    }

    #[test]
    fn test_mapping_needs_an_owner_on_every_line() -> Result<()> {
        let result = mapping(&sheet(vec![
            header(),
            vec![n(30.0), t(""), t("Acme"), t("")],
        ]));
        let Err(ImportError::Rows { problems, .. }) = result else {
            bail!("expected Rows, got {result:?}");
        };
        assert_eq!(problems.first().map(|p| p.column), Some("Pur. Org."));
        Ok(())
    }

    #[test]
    fn test_owner_display() -> Result<()> {
        assert_eq!(
            Owner::PurchasingOrg(PurchasingOrg::new("ORG1")?).to_string(),
            "ORG1"
        );
        assert_eq!(
            Owner::Contractor(Contractor::new("Retail AG")?).to_string(),
            "Retail AG"
        );
        Ok(())
    }
}
