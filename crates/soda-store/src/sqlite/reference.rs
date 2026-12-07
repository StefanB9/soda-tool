//! Reference data: contractors and the main-supplier mapping.

use anyhow::{Context, Result};
use soda_core::{CompanyCode, Contractor, MainSupplierId, Owner, PurchasingOrg, SupplierName};

use super::SqliteStore;
use crate::{Clock, ContractorEntry, MappingEntry, StoreError};

impl<C: Clock> SqliteStore<C> {
    pub(super) async fn write_contractor(&self, entry: &ContractorEntry) -> Result<()> {
        let (by, at) = self.stamp();
        let (code, name, org) = (
            entry.company_code.as_str(),
            entry.contractor.as_str(),
            entry.purchasing_org.as_str(),
        );
        sqlx::query!(
            "INSERT INTO contractor (company_code, name, purchasing_org, created_by, created_at)
             VALUES (?, ?, ?, ?, ?)
             ON CONFLICT (company_code) DO UPDATE SET
                 name = excluded.name, purchasing_org = excluded.purchasing_org,
                 created_by = excluded.created_by, created_at = excluded.created_at",
            code,
            name,
            org,
            by,
            at
        )
        .execute(&self.pool)
        .await
        .with_context(|| format!("cannot store the contractor of {code}"))?;
        Ok(())
    }

    pub(super) async fn read_contractors(&self) -> Result<Vec<ContractorEntry>> {
        let rows = sqlx::query!(
            "SELECT company_code, name, purchasing_org FROM contractor ORDER BY company_code"
        )
        .fetch_all(&self.pool)
        .await
        .context("cannot read the contractors")?;
        rows.into_iter()
            .map(|row| {
                Ok(ContractorEntry {
                    company_code: CompanyCode::new(&row.company_code)?,
                    contractor: Contractor::new(&row.name)?,
                    purchasing_org: PurchasingOrg::new(&row.purchasing_org)?,
                })
            })
            .collect()
    }

    pub(super) async fn write_mapping(&self, entries: &[MappingEntry]) -> Result<()> {
        let (by, at) = self.stamp();
        let mut tx = self
            .pool
            .begin()
            .await
            .context("cannot start the mapping")?;
        for entry in entries {
            let (main, supplier) = (entry.main_supplier.as_str(), entry.supplier.as_str());
            let (org, contractor) = match &entry.owner {
                Owner::PurchasingOrg(org) => (Some(org.as_str()), None),
                Owner::Contractor(contractor) => (None, Some(contractor.as_str())),
            };
            sqlx::query!(
                "INSERT INTO main_supplier_map
                     (main_supplier, supplier, purchasing_org, contractor, created_by, created_at)
                 VALUES (?, ?, ?, ?, ?, ?)
                 ON CONFLICT (main_supplier) DO UPDATE SET
                     supplier = excluded.supplier, purchasing_org = excluded.purchasing_org,
                     contractor = excluded.contractor, created_by = excluded.created_by,
                     created_at = excluded.created_at",
                main,
                supplier,
                org,
                contractor,
                by,
                at
            )
            .execute(&mut *tx)
            .await
            .with_context(|| format!("cannot map main supplier {main}"))?;
        }
        tx.commit().await.context("cannot finish the mapping")
    }

    pub(super) async fn read_mapping(&self) -> Result<Vec<MappingEntry>> {
        let rows = sqlx::query!(
            "SELECT main_supplier, supplier, purchasing_org, contractor
             FROM main_supplier_map ORDER BY main_supplier"
        )
        .fetch_all(&self.pool)
        .await
        .context("cannot read the mapping")?;
        rows.into_iter()
            .map(|row| {
                let owner = match (row.purchasing_org, row.contractor) {
                    (Some(org), _) => Owner::PurchasingOrg(PurchasingOrg::new(org)?),
                    (None, Some(contractor)) => Owner::Contractor(Contractor::new(contractor)?),
                    (None, None) => {
                        return Err(StoreError::Corrupt {
                            what: "mapping owner",
                            value: row.main_supplier,
                        }
                        .into());
                    }
                };
                Ok(MappingEntry {
                    main_supplier: MainSupplierId::new(&row.main_supplier)?,
                    supplier: SupplierName::new(&row.supplier)?,
                    owner,
                })
            })
            .collect()
    }
}

#[cfg(test)]
mod tests {
    use anyhow::Result;
    use soda_core::{Contractor, MainSupplierId, Owner, PurchasingOrg, SupplierName};

    use super::super::test_support::{store, within};
    use crate::{MappingEntry, Repository};

    fn entry(main: &str, supplier: &str, owner: Owner) -> Result<MappingEntry> {
        Ok(MappingEntry {
            main_supplier: MainSupplierId::new(main)?,
            supplier: SupplierName::new(supplier)?,
            owner,
        })
    }

    #[tokio::test]
    async fn test_mapping_is_set_and_replaced_per_main_supplier() -> Result<()> {
        within(async {
            let store = store().await?;
            let org = Owner::PurchasingOrg(PurchasingOrg::new("ORG1")?);
            let contractor = Owner::Contractor(Contractor::new("Retail AG")?);
            store
                .set_mapping(&[
                    entry("31", "Acme", org.clone())?,
                    entry("30", "Acme", org.clone())?,
                ])
                .await?;
            store
                .set_mapping(&[entry("31", "Other", contractor.clone())?])
                .await?;
            assert_eq!(
                store.mapping().await?,
                vec![entry("30", "Acme", org)?, entry("31", "Other", contractor)?]
            );
            Ok(())
        })
        .await
    }
}
