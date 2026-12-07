//! Identifiers of the dimensions a condition is scoped by.

use std::fmt;

use crate::CoreError;

/// Defines a non-blank, trimmed text identifier as the ERP exports it.
macro_rules! text_id {
    ($(#[$doc:meta])* $name:ident, $kind:literal) => {
        $(#[$doc])*
        #[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord)]
        pub struct $name(String);

        impl $name {
            /// The identifier, trimmed; blank text is rejected.
            pub fn new(text: impl AsRef<str>) -> Result<Self, CoreError> {
                let trimmed = text.as_ref().trim();
                if trimmed.is_empty() {
                    return Err(CoreError::EmptyIdentifier { kind: $kind });
                }
                Ok(Self(trimmed.to_owned()))
            }

            /// The identifier as text.
            pub fn as_str(&self) -> &str {
                &self.0
            }
        }

        impl fmt::Display for $name {
            fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
                f.write_str(&self.0)
            }
        }
    };
}

text_id!(
    /// A supplier's name as the BI tags it ("Supplier (manual)").
    SupplierName,
    "supplier"
);

text_id!(
    /// The company that holds an agreement with a supplier.
    Contractor,
    "contractor"
);

text_id!(
    /// A company code in the ERP; each belongs to one contractor.
    CompanyCode,
    "company code"
);

text_id!(
    /// A vendor (creditor) number in the ERP; a supplier may have several.
    VendorNo,
    "vendor"
);

text_id!(
    /// The main supplier of an article in sales data, mapped to a supplier.
    MainSupplierId,
    "main supplier"
);

text_id!(
    /// A purchasing organisation, as BI tags purchases.
    PurchasingOrg,
    "purchasing org"
);

/// A supplier: its name plus the contractor holding the agreement. The same
/// name with two contractors is two suppliers.
#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct SupplierId {
    name: SupplierName,
    contractor: Contractor,
}

impl SupplierId {
    /// The supplier `name` under `contractor`.
    pub fn new(name: SupplierName, contractor: Contractor) -> Self {
        Self { name, contractor }
    }

    /// The supplier's name.
    pub fn name(&self) -> &SupplierName {
        &self.name
    }

    /// The contractor.
    pub fn contractor(&self) -> &Contractor {
        &self.contractor
    }
}

impl fmt::Display for SupplierId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}-{}", self.name, self.contractor)
    }
}

text_id!(
    /// A condition of a supplier agreement.
    ConditionId,
    "condition"
);

text_id!(
    /// A product group, as the ERP names it.
    ProductGroup,
    "product group"
);

/// A country, by its ISO 3166 alpha-2 code.
///
/// Only the code's shape is checked: the ERP's own country list is
/// authoritative, and a filter naming a country that never occurs simply
/// matches nothing.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct Country([u8; 2]);

impl Country {
    /// Accepts an upper-case alpha-2 code such as `"DE"`.
    pub fn from_code(code: &str) -> Result<Self, CoreError> {
        match code.as_bytes() {
            &[first, second] if first.is_ascii_uppercase() && second.is_ascii_uppercase() => {
                Ok(Self([first, second]))
            }
            _ => Err(CoreError::InvalidCountry(code.to_owned())),
        }
    }

    /// The two-letter code.
    pub fn code(&self) -> &str {
        // SAFETY: construction admits only ASCII capitals, which are valid
        // UTF-8.
        std::str::from_utf8(&self.0).unwrap_or_default()
    }
}

impl fmt::Display for Country {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.code())
    }
}

#[cfg(test)]
mod tests {
    use anyhow::{Result, bail};
    use proptest::prelude::*;

    use super::*;
    use crate::CoreError;

    #[test]
    fn test_supplier_name_new_trims_surrounding_space() -> Result<()> {
        assert_eq!(SupplierName::new(" Acme ")?.as_str(), "Acme");
        Ok(())
    }

    #[test]
    fn test_supplier_name_new_rejects_blank() -> Result<()> {
        match SupplierName::new("  ") {
            Err(CoreError::EmptyIdentifier { kind }) => assert_eq!(kind, "supplier"),
            other => bail!("expected EmptyIdentifier, got {other:?}"),
        }
        Ok(())
    }

    #[test]
    fn test_supplier_id_joins_name_and_contractor() -> Result<()> {
        let id = SupplierId::new(SupplierName::new("Acme")?, Contractor::new("Retail AG")?);
        assert_eq!(id.name().as_str(), "Acme");
        assert_eq!(id.contractor().as_str(), "Retail AG");
        assert_eq!(id.to_string(), "Acme-Retail AG");
        Ok(())
    }

    #[test]
    fn test_supplier_id_differs_by_contractor() -> Result<()> {
        let name = SupplierName::new("Acme")?;
        let retail = SupplierId::new(name.clone(), Contractor::new("Retail AG")?);
        let wholesale = SupplierId::new(name, Contractor::new("Wholesale GmbH")?);
        assert_ne!(retail, wholesale);
        Ok(())
    }

    #[test]
    fn test_sap_identifiers_reject_blank() -> Result<()> {
        let kinds = [
            Contractor::new(" ").err(),
            CompanyCode::new(" ").err(),
            VendorNo::new(" ").err(),
            MainSupplierId::new(" ").err(),
            PurchasingOrg::new(" ").err(),
        ];
        let expected = [
            "contractor",
            "company code",
            "vendor",
            "main supplier",
            "purchasing org",
        ];
        for (error, kind) in kinds.into_iter().zip(expected) {
            match error {
                Some(CoreError::EmptyIdentifier { kind: found }) => assert_eq!(found, kind),
                other => bail!("expected EmptyIdentifier for {kind}, got {other:?}"),
            }
        }
        assert_eq!(CompanyCode::new("1000")?.as_str(), "1000");
        assert_eq!(VendorNo::new(" 200004 ")?.to_string(), "200004");
        assert_eq!(MainSupplierId::new("30")?.as_str(), "30");
        Ok(())
    }

    #[test]
    fn test_product_group_new_rejects_blank() -> Result<()> {
        match ProductGroup::new("") {
            Err(CoreError::EmptyIdentifier { kind }) => assert_eq!(kind, "product group"),
            other => bail!("expected EmptyIdentifier, got {other:?}"),
        }
        Ok(())
    }

    #[test]
    fn test_product_group_display_is_the_name() -> Result<()> {
        assert_eq!(ProductGroup::new("Dry food")?.to_string(), "Dry food");
        Ok(())
    }

    #[test]
    fn test_condition_id_new_rejects_blank() -> Result<()> {
        match ConditionId::new(" ") {
            Err(CoreError::EmptyIdentifier { kind }) => assert_eq!(kind, "condition"),
            other => bail!("expected EmptyIdentifier, got {other:?}"),
        }
        assert_eq!(
            ConditionId::new("4711-2026-BONUS")?.as_str(),
            "4711-2026-BONUS"
        );
        Ok(())
    }

    #[test]
    fn test_country_from_code_accepts_alpha_2() -> Result<()> {
        assert_eq!(Country::from_code("DE")?.code(), "DE");
        Ok(())
    }

    #[test]
    fn test_country_from_code_rejects_other_shapes() -> Result<()> {
        for code in ["de", "DEU", "D", "", "D1"] {
            match Country::from_code(code) {
                Err(CoreError::InvalidCountry(rejected)) => assert_eq!(rejected, code),
                other => bail!("expected InvalidCountry for {code:?}, got {other:?}"),
            }
        }
        Ok(())
    }

    #[test]
    fn test_country_display_is_the_code() -> Result<()> {
        assert_eq!(Country::from_code("AT")?.to_string(), "AT");
        Ok(())
    }

    proptest! {
        #![proptest_config(ProptestConfig::with_cases(1000))]

        #[test]
        fn test_supplier_name_new_accepts_exactly_non_blank(text in "\\PC{0,12}") {
            let result = SupplierName::new(text.as_str());
            prop_assert_eq!(result.is_ok(), !text.trim().is_empty());
            if let Ok(id) = result {
                prop_assert_eq!(id.as_str(), text.trim());
            }
        }

        #[test]
        fn test_country_from_code_accepts_exactly_two_capitals(code in "\\PC{0,3}") {
            let shaped = code.len() == 2 && code.bytes().all(|byte| byte.is_ascii_uppercase());
            prop_assert_eq!(Country::from_code(&code).is_ok(), shaped);
        }
    }
}
