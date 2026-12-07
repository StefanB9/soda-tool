//! Which purchase or sales lines a condition's base counts.

use std::collections::BTreeSet;

use crate::{CoreError, Country, ProductGroup, SupplierId, VendorNo};

/// Restricts one dimension: everything, only some members, or all but some.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Filter<T>(Rule<T>);

#[derive(Debug, Clone, PartialEq, Eq)]
enum Rule<T> {
    All,
    Include(BTreeSet<T>),
    Exclude(BTreeSet<T>),
}

impl<T: Ord> Filter<T> {
    /// No restriction.
    pub fn all() -> Self {
        Self(Rule::All)
    }

    /// Only the listed members; the list must not be empty.
    pub fn include(
        dimension: &'static str,
        members: impl IntoIterator<Item = T>,
    ) -> Result<Self, CoreError> {
        Self::members(dimension, members).map(|set| Self(Rule::Include(set)))
    }

    /// Everything except the listed members; the list must not be empty.
    pub fn exclude(
        dimension: &'static str,
        members: impl IntoIterator<Item = T>,
    ) -> Result<Self, CoreError> {
        Self::members(dimension, members).map(|set| Self(Rule::Exclude(set)))
    }

    /// Whether the filter places no restriction.
    pub fn is_all(&self) -> bool {
        matches!(self.0, Rule::All)
    }

    /// Whether `value` passes the filter.
    pub fn matches(&self, value: &T) -> bool {
        match &self.0 {
            Rule::All => true,
            Rule::Include(members) => members.contains(value),
            Rule::Exclude(members) => !members.contains(value),
        }
    }

    fn members(
        dimension: &'static str,
        members: impl IntoIterator<Item = T>,
    ) -> Result<BTreeSet<T>, CoreError> {
        let set: BTreeSet<T> = members.into_iter().collect();
        if set.is_empty() {
            return Err(CoreError::EmptyFilter { dimension });
        }
        Ok(set)
    }
}

/// Which flow of goods a line records.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Flow {
    /// Bought from the supplier.
    Purchase,
    /// Sold to a customer; `autoship` marks a customer subscription order.
    Sale {
        /// Whether the order came from a customer subscription.
        autoship: bool,
    },
}

/// The kind of lines a base counts.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum BaseKind {
    /// Purchases from the supplier.
    Purchases,
    /// All sales of the supplier's goods (sell-out).
    Sales,
    /// Only sales from customer subscription orders.
    AutoshipSales,
}

impl BaseKind {
    /// Whether lines of `flow` count towards this base.
    pub fn admits(self, flow: Flow) -> bool {
        matches!(
            (self, flow),
            (Self::Purchases, Flow::Purchase)
                | (Self::Sales, Flow::Sale { .. })
                | (Self::AutoshipSales, Flow::Sale { autoship: true })
        )
    }

    fn is_sales(self) -> bool {
        matches!(self, Self::Sales | Self::AutoshipSales)
    }
}

/// The dimensions of one line or aggregate, borrowed for matching.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Dimensions<'a> {
    /// The supplier of the goods.
    pub supplier: &'a SupplierId,
    /// Purchase or sale.
    pub flow: Flow,
    /// The goods' product group; BI purchase rows have none.
    pub product_group: Option<&'a ProductGroup>,
    /// The customer's country; purchases have none.
    pub country: Option<Country>,
    /// The vendor invoiced; sales have none.
    pub vendor: Option<&'a VendorNo>,
}

/// The lines a base counts: one supplier, one kind of flow, filtered by product
/// group, country and vendor.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Scope {
    supplier: SupplierId,
    base: BaseKind,
    product_groups: Filter<ProductGroup>,
    countries: Filter<Country>,
    vendors: Filter<VendorNo>,
}

impl Scope {
    /// A scope over all of the supplier's vendors; a country filter requires a
    /// sales base, since purchases carry no country.
    pub fn new(
        supplier: SupplierId,
        base: BaseKind,
        product_groups: Filter<ProductGroup>,
        countries: Filter<Country>,
    ) -> Result<Self, CoreError> {
        if !countries.is_all() && !base.is_sales() {
            return Err(CoreError::CountryFilterNeedsSales);
        }
        Ok(Self {
            supplier,
            base,
            product_groups,
            countries,
            vendors: Filter::all(),
        })
    }

    /// The scope limited to some of the supplier's vendors (a "BP split"); a
    /// restricted filter requires a purchase base, since sales carry no vendor.
    pub fn with_vendors(self, vendors: Filter<VendorNo>) -> Result<Self, CoreError> {
        if !vendors.is_all() && self.base != BaseKind::Purchases {
            return Err(CoreError::VendorFilterNeedsPurchases);
        }
        Ok(Self { vendors, ..self })
    }

    /// The supplier.
    pub fn supplier(&self) -> &SupplierId {
        &self.supplier
    }

    /// The kind of lines counted.
    pub fn base(&self) -> BaseKind {
        self.base
    }

    /// Whether a line with these dimensions counts. A line lacking a dimension
    /// never passes a restricted filter on it: whether it should count cannot
    /// be known.
    pub fn matches(&self, line: &Dimensions<'_>) -> bool {
        line.supplier == &self.supplier
            && self.base.admits(line.flow)
            && passes(&self.product_groups, line.product_group)
            && passes(&self.countries, line.country.as_ref())
            && passes(&self.vendors, line.vendor)
    }
}

fn passes<T: Ord>(filter: &Filter<T>, value: Option<&T>) -> bool {
    value.map_or_else(|| filter.is_all(), |value| filter.matches(value))
}

#[cfg(test)]
mod tests {
    use anyhow::{Result, bail};
    use proptest::prelude::*;

    use super::*;
    use crate::{CoreError, Country, ProductGroup, SupplierId, VendorNo};

    fn group(name: &str) -> Result<ProductGroup> {
        Ok(ProductGroup::new(name)?)
    }

    fn country(code: &str) -> Result<Country> {
        Ok(Country::from_code(code)?)
    }

    fn supplier() -> Result<SupplierId> {
        crate::test_support::supplier()
    }

    #[test]
    fn test_filter_all_matches_anything() -> Result<()> {
        assert!(Filter::all().matches(&group("Dry food")?));
        assert!(Filter::<ProductGroup>::all().is_all());
        Ok(())
    }

    #[test]
    fn test_filter_include_matches_members_only() -> Result<()> {
        let filter = Filter::include("product group", [group("Dry food")?])?;
        assert!(filter.matches(&group("Dry food")?));
        assert!(!filter.matches(&group("Snacks")?));
        assert!(!filter.is_all());
        Ok(())
    }

    #[test]
    fn test_filter_exclude_matches_non_members_only() -> Result<()> {
        let filter = Filter::exclude("country", [country("CH")?])?;
        assert!(filter.matches(&country("DE")?));
        assert!(!filter.matches(&country("CH")?));
        Ok(())
    }

    #[test]
    fn test_filter_rejects_empty_member_lists() -> Result<()> {
        for result in [
            Filter::<Country>::include("country", []),
            Filter::<Country>::exclude("country", []),
        ] {
            match result {
                Err(CoreError::EmptyFilter { dimension }) => assert_eq!(dimension, "country"),
                other => bail!("expected EmptyFilter, got {other:?}"),
            }
        }
        Ok(())
    }

    #[test]
    fn test_base_kind_admits_its_flows() {
        let purchase = Flow::Purchase;
        let sale = Flow::Sale { autoship: false };
        let autoship = Flow::Sale { autoship: true };
        assert!(BaseKind::Purchases.admits(purchase));
        assert!(!BaseKind::Purchases.admits(sale));
        assert!(BaseKind::Sales.admits(sale) && BaseKind::Sales.admits(autoship));
        assert!(!BaseKind::Sales.admits(purchase));
        assert!(BaseKind::AutoshipSales.admits(autoship));
        assert!(!BaseKind::AutoshipSales.admits(sale));
    }

    #[test]
    fn test_scope_new_rejects_country_filter_on_purchases() -> Result<()> {
        let countries = Filter::exclude("country", [country("CH")?])?;
        let result = Scope::new(supplier()?, BaseKind::Purchases, Filter::all(), countries);
        assert_eq!(result, Err(CoreError::CountryFilterNeedsSales));
        Ok(())
    }

    #[test]
    fn test_scope_matches_supplier_flow_and_filters() -> Result<()> {
        let scope = Scope::new(
            supplier()?,
            BaseKind::Sales,
            Filter::include("product group", [group("Dry food")?])?,
            Filter::exclude("country", [country("CH")?])?,
        )?;
        let other_supplier = crate::test_support::supplier_named("0815")?;
        let (dry, snacks) = (group("Dry food")?, group("Snacks")?);
        let line = |supplier, flow, product_group, country| Dimensions {
            supplier,
            flow,
            product_group: Some(product_group),
            country,
            vendor: None,
        };
        let sale = Flow::Sale { autoship: false };
        let id = supplier()?;
        assert!(scope.matches(&line(&id, sale, &dry, Some(country("DE")?))));
        assert!(!scope.matches(&line(&other_supplier, sale, &dry, Some(country("DE")?))));
        assert!(!scope.matches(&line(&id, Flow::Purchase, &dry, None)));
        assert!(!scope.matches(&line(&id, sale, &snacks, Some(country("DE")?))));
        assert!(!scope.matches(&line(&id, sale, &dry, Some(country("CH")?))));
        Ok(())
    }

    #[test]
    fn test_scope_restricted_country_filter_skips_lines_without_country() -> Result<()> {
        let scope = Scope::new(
            supplier()?,
            BaseKind::Sales,
            Filter::all(),
            Filter::exclude("country", [country("CH")?])?,
        )?;
        let (id, dry) = (supplier()?, group("Dry food")?);
        let line = Dimensions {
            supplier: &id,
            flow: Flow::Sale { autoship: false },
            product_group: Some(&dry),
            country: None,
            vendor: None,
        };
        assert!(!scope.matches(&line));
        Ok(())
    }

    #[test]
    fn test_scope_unrestricted_matches_purchases_without_country() -> Result<()> {
        let scope = Scope::new(
            supplier()?,
            BaseKind::Purchases,
            Filter::all(),
            Filter::all(),
        )?;
        let (id, dry) = (supplier()?, group("Dry food")?);
        let line = Dimensions {
            supplier: &id,
            flow: Flow::Purchase,
            product_group: Some(&dry),
            country: None,
            vendor: None,
        };
        assert!(scope.matches(&line));
        assert_eq!(scope.supplier(), &id);
        assert_eq!(scope.base(), BaseKind::Purchases);
        Ok(())
    }

    fn vendor(number: &str) -> Result<VendorNo> {
        Ok(VendorNo::new(number)?)
    }

    fn purchase<'a>(id: &'a SupplierId, vendor: Option<&'a VendorNo>) -> Dimensions<'a> {
        Dimensions {
            supplier: id,
            flow: Flow::Purchase,
            product_group: None,
            country: None,
            vendor,
        }
    }

    #[test]
    fn test_scope_with_vendors_limits_purchases_to_listed_vendors() -> Result<()> {
        let scope = Scope::new(
            supplier()?,
            BaseKind::Purchases,
            Filter::all(),
            Filter::all(),
        )?
        .with_vendors(Filter::include("vendor", [vendor("200997")?])?)?;
        let (id, listed, other) = (supplier()?, vendor("200997")?, vendor("200995")?);
        assert!(scope.matches(&purchase(&id, Some(&listed))));
        assert!(!scope.matches(&purchase(&id, Some(&other))));
        Ok(())
    }

    #[test]
    fn test_scope_restricted_vendor_filter_skips_lines_without_vendor() -> Result<()> {
        let scope = Scope::new(
            supplier()?,
            BaseKind::Purchases,
            Filter::all(),
            Filter::all(),
        )?
        .with_vendors(Filter::exclude("vendor", [vendor("200995")?])?)?;
        let id = supplier()?;
        assert!(!scope.matches(&purchase(&id, None)));
        Ok(())
    }

    #[test]
    fn test_scope_with_vendors_rejects_sales_bases() -> Result<()> {
        let scope = Scope::new(supplier()?, BaseKind::Sales, Filter::all(), Filter::all())?;
        let result = scope.with_vendors(Filter::include("vendor", [vendor("200997")?])?);
        assert_eq!(result, Err(CoreError::VendorFilterNeedsPurchases));
        Ok(())
    }

    #[test]
    fn test_scope_with_unrestricted_vendors_is_fine_on_sales() -> Result<()> {
        let scope = Scope::new(supplier()?, BaseKind::Sales, Filter::all(), Filter::all())?;
        assert!(scope.clone().with_vendors(Filter::all()).is_ok());
        Ok(())
    }

    #[test]
    fn test_scope_restricted_product_groups_skip_lines_without_group() -> Result<()> {
        let scope = Scope::new(
            supplier()?,
            BaseKind::Purchases,
            Filter::include("product group", [group("Dry food")?])?,
            Filter::all(),
        )?;
        let id = supplier()?;
        assert!(!scope.matches(&purchase(&id, None)));
        Ok(())
    }

    fn any_country() -> impl Strategy<Value = Country> {
        ("[A-Z]{2}").prop_filter_map("alpha-2", |code| Country::from_code(&code).ok())
    }

    proptest! {
        #![proptest_config(ProptestConfig::with_cases(1000))]

        #[test]
        fn test_filter_include_and_exclude_are_complements(
            members in prop::collection::btree_set(any_country(), 1..6),
            probe in any_country(),
        ) {
            let include = Filter::include("country", members.iter().copied())?;
            let exclude = Filter::exclude("country", members.iter().copied())?;
            prop_assert_ne!(include.matches(&probe), exclude.matches(&probe));
            prop_assert_eq!(include.matches(&probe), members.contains(&probe));
        }
    }
}
