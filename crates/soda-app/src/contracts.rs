//! The contracts next to the workbook, with the user's decisions.

pub(crate) mod files;
pub(crate) mod process;
#[cfg(test)]
mod tests;

use std::collections::BTreeSet;

use soda_core::{
    Contract, ContractBook, ContractCheck, ContractCondition, ContractRow, Matching,
    compare_contract, suggest_contract_supplier,
};
use soda_store::{ContractDecisions, ContractNote};

use self::files::{ContractFile, OpenedContracts};

/// The lists of the page.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum ContractTab {
    /// Conditions that need the user.
    Open,
    /// Conditions with differences that are fine.
    Accepted,
    /// Conditions the workbook agrees with.
    Same,
    /// Rows the contract does not mention.
    Unmentioned,
    /// Text with figures.
    ToRead,
}

impl ContractTab {
    /// All of them in order.
    pub(crate) const ALL: [Self; 5] = [
        Self::Open,
        Self::Accepted,
        Self::Same,
        Self::Unmentioned,
        Self::ToRead,
    ];
}

/// Something in a list, as its position in the check or the contract.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum ContractItem {
    /// A condition of the contract.
    Condition(usize),
    /// A row of the workbook.
    Row(usize),
    /// A text to read.
    Text(usize),
}

/// The supplier a contract is compared with.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum Supplier {
    /// The user has to choose.
    Unknown,
    /// Its name fits; the user has not confirmed it.
    Suggested(String),
    /// The user chose it.
    Chosen(String),
}

impl Supplier {
    /// Its name in the workbook.
    pub(crate) fn name(&self) -> Option<&str> {
        match self {
            Self::Unknown => None,
            Self::Suggested(name) | Self::Chosen(name) => Some(name),
        }
    }
}

/// The contracts, one of which is shown.
#[derive(Debug, Clone)]
pub(crate) struct ContractList {
    /// The workbook's year; 0 if that cannot be read.
    year: u16,
    book: ContractBook,
    files: Vec<ContractFile>,
    decisions: ContractDecisions,
    current: usize,
    /// The contract with the columns that the user chose.
    shown: Option<Contract>,
    supplier: Supplier,
    check: ContractCheck,
}

impl ContractList {
    /// Shows the first contract.
    pub(crate) fn new(opened: OpenedContracts, decisions: ContractDecisions) -> Self {
        let mut list = Self {
            year: opened.year,
            book: opened.book,
            files: opened.files,
            decisions,
            current: 0,
            shown: None,
            supplier: Supplier::Unknown,
            check: ContractCheck::default(),
        };
        list.compare();
        list
    }

    /// The workbook's year; 0 if that cannot be read.
    pub(crate) fn year(&self) -> u16 {
        self.year
    }

    /// True if the user chose the rows of a condition.
    pub(crate) fn is_chosen(&self, condition: &ContractCondition) -> bool {
        self.decisions.choices.contains_key(&condition.key)
    }

    /// The conditions without a row that nobody accepted.
    pub(crate) fn missing(&self) -> Vec<&ContractCondition> {
        let conditions = self.check.conditions.iter();
        conditions
            .filter(|condition| matches!(condition.matching, Matching::None))
            .filter(|condition| self.note(condition).is_none())
            .collect()
    }

    /// The contracts' files.
    pub(crate) fn files(&self) -> &[ContractFile] {
        &self.files
    }

    /// The position of the contract shown.
    pub(crate) fn current(&self) -> usize {
        self.current
    }

    /// Shows another contract.
    pub(crate) fn show(&mut self, file: usize) {
        self.current = file;
        self.compare();
    }

    /// Takes over what the database has after a change.
    pub(crate) fn set_decisions(&mut self, decisions: ContractDecisions) {
        self.decisions = decisions;
        self.compare();
    }

    /// The contract shown, if it can be read.
    pub(crate) fn contract(&self) -> Option<&Contract> {
        self.shown.as_ref()
    }

    /// Why the contract shown cannot be read.
    pub(crate) fn problem(&self) -> Option<&str> {
        let file = self.files.get(self.current)?;
        file.contract.as_ref().err().map(String::as_str)
    }

    /// The name the supplier of the contract is remembered by.
    pub(crate) fn contract_name(&self) -> Option<&str> {
        let file = self.files.get(self.current)?;
        let contract = file.contract.as_ref().ok()?;
        Some(contract.supplier.as_deref().unwrap_or(&file.name))
    }

    /// The titles of the same supplier's other supplementary agreements.
    pub(crate) fn other_titles(&self) -> Vec<&str> {
        let supplier = self.contract().and_then(|own| own.supplier.as_deref());
        let files = self.files.iter().enumerate();
        files
            .filter(|(index, _)| *index != self.current)
            .filter_map(|(_, file)| file.contract.as_ref().ok())
            .filter(|own| own.supplement.is_some() && own.supplier.as_deref() == supplier)
            .flat_map(|own| &own.terms)
            .map(|term| term.name.as_str())
            .collect()
    }

    /// The name of the contract's file.
    pub(crate) fn file_name(&self) -> Option<&str> {
        self.files.get(self.current).map(|file| file.name.as_str())
    }

    /// True if the user said that the contract is not signed yet.
    pub(crate) fn is_unsigned(&self) -> bool {
        let name = self.file_name();
        name.is_some_and(|name| self.decisions.unsigned.contains(name))
    }

    /// Every condition of the contract.
    pub(crate) fn conditions(&self) -> &[ContractCondition] {
        &self.check.conditions
    }

    /// The supplier the contract is compared with.
    pub(crate) fn supplier(&self) -> &Supplier {
        &self.supplier
    }

    /// The workbook's conditions and suppliers.
    pub(crate) fn book(&self) -> &ContractBook {
        &self.book
    }

    /// A row of the workbook.
    pub(crate) fn row(&self, index: usize) -> Option<&ContractRow> {
        self.book.rows.get(index)
    }

    /// The rows of the contract's supplier.
    pub(crate) fn supplier_rows(&self) -> Vec<&ContractRow> {
        let supplier = self.supplier.name();
        let rows = self.book.rows.iter();
        rows.filter(|row| Some(row.supplier.as_str()) == supplier)
            .collect()
    }

    /// A condition of the contract.
    pub(crate) fn condition(&self, index: usize) -> Option<&ContractCondition> {
        self.check.conditions.get(index)
    }

    /// The positions of the rows that belong to a condition.
    pub(crate) fn rows_of(condition: &ContractCondition) -> Vec<usize> {
        match &condition.matching {
            Matching::Rows(rows) => rows.iter().map(|row| row.row).collect(),
            Matching::Choose(_) | Matching::None => Vec::new(),
        }
    }

    /// The numbers of a condition's rows after one was added or taken away.
    pub(crate) fn members_with(
        &self,
        index: usize,
        member: &str,
        belongs: bool,
    ) -> BTreeSet<String> {
        let rows = self.condition(index).map_or_else(Vec::new, Self::rows_of);
        let rows = rows.into_iter().filter_map(|row| self.row(row));
        let mut members: BTreeSet<String> = rows.map(ContractRow::member).collect();
        if belongs {
            members.insert(member.to_owned());
        } else {
            members.remove(member);
        }
        members
    }

    /// What the user can say is fine about a condition; `None` if they have
    /// to choose a row first.
    pub(crate) fn findings(&self, condition: &ContractCondition) -> Option<Vec<String>> {
        match &condition.matching {
            Matching::Choose(_) => None,
            Matching::None => Some(vec![condition.missing_key()]),
            Matching::Rows(rows) => {
                let mut keys = Vec::new();
                for row in rows {
                    keys.extend(row.differences.iter().map(|found| found.key.clone()));
                    if !row.unclear.is_empty() {
                        let member = self.row(row.row).map(ContractRow::member);
                        let member = member.unwrap_or_default();
                        keys.push(format!("unclear|{member}|{:?}", row.unclear));
                    }
                }
                Some(keys)
            }
        }
    }

    /// The note of a condition whose findings are all fine.
    pub(crate) fn note(&self, condition: &ContractCondition) -> Option<&ContractNote> {
        let findings = self.findings(condition)?;
        let notes: Option<Vec<_>> = findings
            .iter()
            .map(|key| self.decisions.notes.get(key))
            .collect();
        notes?.into_iter().next()
    }

    /// The list a condition belongs in.
    pub(crate) fn tab_of(&self, condition: &ContractCondition) -> ContractTab {
        match self.findings(condition) {
            Some(findings) if findings.is_empty() => ContractTab::Same,
            _ if self.note(condition).is_some() => ContractTab::Accepted,
            _ => ContractTab::Open,
        }
    }

    /// What a list shows.
    pub(crate) fn items(&self, tab: ContractTab) -> Vec<ContractItem> {
        match tab {
            ContractTab::Unmentioned => {
                let rows = self.check.unmentioned.iter();
                rows.map(|row| ContractItem::Row(*row)).collect()
            }
            ContractTab::ToRead => {
                let texts = self.contract().map_or(0, |contract| contract.to_read.len());
                (0..texts).map(ContractItem::Text).collect()
            }
            _ => {
                let conditions = self.check.conditions.iter().enumerate();
                conditions
                    .filter(|(_, condition)| self.tab_of(condition) == tab)
                    .map(|(index, _)| ContractItem::Condition(index))
                    .collect()
            }
        }
    }

    /// The numbers of the rows that conditions of the contract have or may
    /// have.
    pub(crate) fn mentioned(&self) -> BTreeSet<String> {
        let conditions = self.check.conditions.iter();
        conditions
            .flat_map(|condition| match &condition.matching {
                Matching::Choose(rows) => rows.clone(),
                _ => Self::rows_of(condition),
            })
            .filter_map(|row| Some(self.row(row)?.id.clone()))
            .collect()
    }

    /// True if the user chose the columns of a condition's value.
    pub(crate) fn has_own_columns(&self, condition: &ContractCondition) -> bool {
        let own = self.file_name();
        let own = own.and_then(|name| self.decisions.columns.get(name));
        own.is_some_and(|own| own.contains_key(&condition.term.columns.key))
    }

    /// The conditions that come from the same value of the contract.
    pub(crate) fn of_value(
        &self,
        value: &str,
    ) -> impl Iterator<Item = (usize, &ContractCondition)> {
        let conditions = self.check.conditions.iter().enumerate();
        conditions.filter(move |(_, condition)| condition.term.columns.key == value)
    }

    fn compare(&mut self) {
        let file = self.files.get(self.current);
        self.shown = file.and_then(|file| {
            let contract = file.contract.as_ref().ok()?;
            let chosen = self.decisions.columns.get(&file.name);
            Some(chosen.map_or_else(|| contract.clone(), |chosen| contract.with_columns(chosen)))
        });
        let remembered = self
            .contract_name()
            .and_then(|name| self.decisions.suppliers.get(name));
        self.supplier = match (remembered, self.contract()) {
            (Some(supplier), _) => Supplier::Chosen(supplier.clone()),
            (None, Some(contract)) => suggest_contract_supplier(contract, &self.book)
                .map_or(Supplier::Unknown, |name| {
                    Supplier::Suggested(name.to_owned())
                }),
            (None, None) => Supplier::Unknown,
        };
        self.check = match (self.contract(), self.supplier.name()) {
            (Some(contract), Some(supplier)) => {
                compare_contract(contract, supplier, &self.book, &self.decisions.choices)
            }
            _ => ContractCheck::default(),
        };
    }
}
