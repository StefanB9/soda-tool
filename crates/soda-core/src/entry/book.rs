//! What the workbook says about its conditions and how it writes them.

use std::collections::{BTreeMap, BTreeSet};

use super::{EntryCell, EntryDraft, EntryField, Numbers, numbers::split, uses::uses};
use crate::{
    check::{head_row, header, is_condition},
    error::CoreError,
    headers::Headers,
    known::KnownSuppliers,
    layout::{Grid, Value, quarter_header, text},
    ticket::{TicketLinks, read_ticket_links},
};

/// The number of the row that new conditions are copied from.
const TEMPLATE: &str = "_TEMP";

/// The columns that are typed by hand.
#[derive(Debug, Clone)]
pub(super) struct Columns {
    pub(super) id: u32,
    pub(super) agreed: u32,
    pub(super) agreement: u32,
    pub(super) excluded: u32,
    pub(super) comment: u32,
    pub(super) marker: u32,
    /// Free texts; not every workbook has them.
    pub(super) remark: Option<u32>,
    pub(super) levels_in: u32,
    pub(super) discount_in: u32,
    /// Where the levels start, with their discounts.
    pub(super) levels: Vec<(u32, u32)>,
    /// The fields that are one cell each.
    pub(super) plain: BTreeMap<EntryField, u32>,
}

impl Columns {
    fn find(headers: &Headers) -> Result<Self, CoreError> {
        let plain = [
            (EntryField::Number, "Condition ID"),
            (EntryField::Supplier, "Supplier (manual)"),
            (EntryField::Description, "Description (on JV)"),
            (EntryField::Interpolated, "Interpolation"),
            (EntryField::Incremental, "Incremental bonus"),
            (EntryField::Currency, "Currency (manual)"),
            (EntryField::Invoicing, "Invoicing"),
            (EntryField::Due, "Condition date (one-off)"),
            (EntryField::Kind, "Considered as…"),
            (EntryField::Validity, "Validity"),
            (EntryField::ContractYear, "(valid) contract year in SODA"),
            (EntryField::From, "PoP from"),
            (EntryField::Until, "PoP until"),
            (EntryField::Signed, "JV SIGNED"),
            (EntryField::Organisation, "Pur. Org."),
            (EntryField::Contractor, "Contractor"),
            (EntryField::SapNumber, "SAP No."),
            (EntryField::Source, "Match Manual Entries"),
            (EntryField::Identifier, "Identifier (for match only)"),
            (EntryField::Ticket, "Link to CCH"),
        ];
        let plain = plain
            .into_iter()
            .map(|(field, name)| Ok((field, headers.named(name)?)))
            .collect::<Result<_, CoreError>>()?;
        let levels: Vec<(u32, u32)> = (1..)
            .map_while(|level| {
                let from = headers.find(&format!("Growth level {level}"))?;
                Some((from, headers.find(&format!("Discount level {level}"))?))
            })
            .collect();
        if levels.is_empty() {
            return Err(CoreError::NoColumn("Growth level 1".to_owned()));
        }
        Ok(Self {
            id: headers.named("Condition ID")?,
            agreed: headers.named("agreed / draft")?,
            agreement: headers.named("status of agreement (categorisation)")?,
            excluded: headers.named("Condition to be not considered")?,
            comment: headers.named("Comment consideration")?,
            remark: headers.find("Comment"),
            marker: headers.named("Marker PV Share from Manual Entries")?,
            levels_in: headers.named("Levels in € / %")?,
            discount_in: headers.named("Discount in € / %")?,
            levels,
            plain,
        })
    }

    pub(super) fn all(&self) -> impl Iterator<Item = u32> {
        let own = [
            self.agreed,
            self.agreement,
            self.excluded,
            self.comment,
            self.marker,
            self.levels_in,
            self.discount_in,
        ];
        let levels = self
            .levels
            .iter()
            .flat_map(|(from, discount)| [*from, *discount]);
        own.into_iter()
            .chain(levels)
            .chain(self.plain.values().copied())
    }
}

/// A condition of the workbook.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct EntryRow {
    /// Its row in the conditions sheet.
    pub row: u32,
    /// What its typed columns hold.
    pub(super) values: BTreeMap<u32, Value>,
    /// The fields that are one cell each.
    pub(super) fields: EntryDraft,
}

impl EntryRow {
    /// A field's text.
    pub fn get(&self, field: EntryField) -> &str {
        self.fields.get(field).unwrap_or_default()
    }
}

/// How the sheet with the manual figures is written.
#[derive(Debug, Clone)]
pub(super) struct Figures {
    pub(super) headers: Vec<String>,
    /// The lines by their supplier and description: the row, and what its
    /// typed columns hold.
    pub(super) lines: BTreeMap<(String, String), (u32, BTreeMap<u32, Value>)>,
    pub(super) last_row: u32,
    pub(super) columns: FigureColumns,
    /// What stands in "SAP or Supplier" for each source, most often.
    pub(super) reported_by: BTreeMap<String, String>,
    /// What stands in "Month Update", most often.
    pub(super) month: Option<Value>,
}

#[derive(Debug, Clone)]
pub(super) struct FigureColumns {
    pub(super) contractor: u32,
    pub(super) supplier: u32,
    pub(super) description: u32,
    pub(super) source: u32,
    pub(super) sap: u32,
    pub(super) share: u32,
    pub(super) currency: u32,
    pub(super) reported_by: u32,
    pub(super) month: u32,
    pub(super) last_year: u32,
}

impl FigureColumns {
    /// The columns that a new line fills in.
    fn typed(&self) -> [u32; 9] {
        [
            self.contractor,
            self.supplier,
            self.description,
            self.source,
            self.sap,
            self.share,
            self.currency,
            self.reported_by,
            self.month,
        ]
    }
}

/// What the workbook knows for new conditions.
#[derive(Debug, Clone)]
pub struct EntryBook {
    /// The year its conditions are for.
    pub(super) year: u16,
    pub(super) headers: Vec<String>,
    pub(super) columns: Columns,
    /// The columns that the template row calculates.
    pub(super) formulas: BTreeSet<u32>,
    pub(super) template: u32,
    pub(super) rows: Vec<EntryRow>,
    pub(super) figures: Figures,
    /// The cells whose formulas use another row, by that row.
    pub(super) uses: BTreeMap<u32, Vec<String>>,
    /// Where the tickets are.
    pub(super) links: TicketLinks,
    /// The suppliers, also those without rows.
    pub(super) known: KnownSuppliers,
}

/// The letters a draft's number starts with.
fn prefix(draft: &EntryDraft) -> &'static str {
    let name = draft.get(EntryField::Description).unwrap_or_default();
    if draft.is(EntryField::Signed, "no") {
        "Temp"
    } else if name.to_lowercase().contains("bonus") {
        "BON"
    } else {
        "WKZ"
    }
}

/// The item that occurs most often; the first one of several.
fn most_often<T: Ord + Clone>(items: impl IntoIterator<Item = T>) -> Option<T> {
    let mut counts: BTreeMap<T, usize> = BTreeMap::new();
    for item in items {
        *counts.entry(item).or_default() += 1;
    }
    let most = counts.values().max().copied()?;
    let mut items = counts.into_iter();
    items
        .find(|(_, count)| *count == most)
        .map(|(item, _)| item)
}

fn headers_of(grid: &impl Grid, row: u32) -> Vec<String> {
    (1..=grid.size().1)
        .map(|column| header(grid, row, column))
        .collect()
}

/// Reads the sheets with the conditions and the manual figures.
pub fn read_entry_book(
    conditions: &impl Grid,
    figures: &impl Grid,
) -> Result<EntryBook, CoreError> {
    let head = head_row(conditions)?;
    let headers = Headers::read(conditions, head);
    let columns = Columns::find(&headers)?;
    let year = headers.latest_year("Base")?;
    let last_row = conditions.size().0;
    let id = |row| text(conditions, row, columns.id);
    let template = (head + 1..=last_row)
        .rev()
        .find(|row| id(*row) == TEMPLATE)
        .ok_or(CoreError::MissingHeader("row with the number \"_TEMP\""))?;
    let formulas: BTreeSet<u32> = (1..=conditions.size().1)
        .filter(|column| conditions.content(template, *column).formula.is_some())
        .collect();
    let headers_of_all = headers_of(conditions, head);
    let others = other_columns(&headers_of_all, &columns, &formulas);
    let supplier = headers.named("Supplier (manual)")?;
    let rows = (head + 1..=last_row)
        .filter(|row| is_condition(&id(*row), &text(conditions, *row, supplier)))
        .map(|row| {
            let mut fields = EntryDraft::default();
            for (field, column) in &columns.plain {
                fields.set(*field, &text(conditions, row, *column));
            }
            let value = |column| (column, conditions.content(row, column).value);
            // A formula there is not what somebody typed.
            let typed = others.iter().filter_map(|column| {
                let content = conditions.content(row, *column);
                content
                    .formula
                    .is_none()
                    .then_some((*column, content.value))
            });
            EntryRow {
                row,
                values: typed.chain(columns.all().map(value)).collect(),
                fields,
            }
        })
        .collect();
    let mut book = EntryBook {
        year,
        headers: headers_of_all,
        formulas,
        template,
        rows,
        figures: read_figures(figures, year)?,
        columns,
        uses: BTreeMap::new(),
        links: read_ticket_links(conditions),
        known: KnownSuppliers::default(),
    };
    // Drafts, and rows that a new contract replaces, can be deleted.
    let rows = book.rows.iter().map(|row| row.row).collect();
    book.uses = uses(conditions, head + 1, &rows);
    Ok(book)
}

/// The columns that the app does not know and the template does not
/// calculate. Those without a header of their own cannot be named.
fn other_columns(headers: &[String], columns: &Columns, formulas: &BTreeSet<u32>) -> Vec<u32> {
    let mut counts: BTreeMap<&str, usize> = BTreeMap::new();
    for header in headers {
        *counts.entry(header).or_default() += 1;
    }
    let known: BTreeSet<u32> = columns.all().collect();
    (1..)
        .zip(headers)
        .filter(|(_, header)| !header.is_empty() && counts.get(header.as_str()) == Some(&1))
        .map(|(column, _)| column)
        .filter(|column| !known.contains(column) && !formulas.contains(column))
        .collect()
}

fn read_figures(grid: &impl Grid, year: u16) -> Result<Figures, CoreError> {
    let (head, _) = quarter_header(grid)?;
    let headers = Headers::read(grid, head);
    let columns = FigureColumns {
        contractor: headers.named("Contractor")?,
        supplier: headers.named("Supplier")?,
        description: headers.named("Description")?,
        source: headers.named("Type of manual entry")?,
        sap: headers.named("SAP Number")?,
        share: headers.named("t/o share")?,
        currency: headers.named("currency")?,
        reported_by: headers.named("SAP or Supplier")?,
        month: headers.named("Month Update")?,
        last_year: headers.named(&format!("PV {}", year - 1))?,
    };
    let rows: Vec<u32> = (head + 1..=grid.size().0)
        .filter(|row| !text(grid, *row, columns.supplier).is_empty())
        .collect();
    let mut by_source: BTreeMap<String, Vec<String>> = BTreeMap::new();
    for row in &rows {
        let own = by_source
            .entry(text(grid, *row, columns.source))
            .or_default();
        own.push(text(grid, *row, columns.reported_by));
    }
    let months = rows.iter().map(|row| text(grid, *row, columns.month));
    let month = most_often(months).and_then(|month| Some(Value::Number(month.parse().ok()?)));
    Ok(Figures {
        headers: headers_of(grid, head),
        lines: rows
            .iter()
            .map(|row| {
                let own = |column| text(grid, *row, column);
                let key = (own(columns.supplier), own(columns.description));
                let value = |column| (column, grid.content(*row, column).value);
                (key, (*row, columns.typed().map(value).into()))
            })
            // The first line with a name counts.
            .rev()
            .collect(),
        last_row: rows.last().copied().unwrap_or(head),
        reported_by: by_source
            .into_iter()
            .filter_map(|(source, by)| Some((source, most_often(by)?)))
            .collect(),
        month,
        columns,
    })
}

impl EntryBook {
    /// The year its conditions are for.
    pub fn year(&self) -> u16 {
        self.year
    }

    /// Where the tickets are.
    pub fn links(&self) -> &TicketLinks {
        &self.links
    }

    /// A cell for a column; a ticket's key becomes a link.
    pub fn linked(&self, column: u32, cell: EntryCell) -> EntryCell {
        if self.columns.plain.get(&EntryField::Ticket) == Some(&column) {
            cell.linked(&self.links)
        } else {
            cell
        }
    }

    /// The numbers of its conditions.
    pub fn numbers(&self) -> impl Iterator<Item = &str> {
        self.rows.iter().map(|row| row.get(EntryField::Number))
    }

    /// A supplier's rows.
    pub fn rows_of(&self, supplier: &str) -> impl Iterator<Item = &EntryRow> {
        let rows = self.rows.iter();
        rows.filter(move |row| row.get(EntryField::Supplier) == supplier)
    }

    /// The values that a supplier's rows have in some fields, the most common
    /// ones first. For a supplier without rows, those of all.
    pub fn choices<const N: usize>(
        &self,
        supplier: &str,
        fields: [EntryField; N],
    ) -> Vec<[String; N]> {
        let mut counts: BTreeMap<[String; N], usize> = BTreeMap::new();
        for row in self.rows_of(supplier) {
            let own = fields.map(|field| row.get(field).to_owned());
            *counts.entry(own).or_default() += 1;
        }
        if counts.is_empty() {
            for row in &self.rows {
                let own = fields.map(|field| row.get(field).to_owned());
                *counts.entry(own).or_default() += 1;
            }
        }
        let mut counts: Vec<_> = counts.into_iter().collect();
        counts.sort_by_key(|(_, count)| std::cmp::Reverse(*count));
        counts.into_iter().map(|(own, _)| own).collect()
    }

    /// The row with a number.
    pub(super) fn row_with(&self, id: &str) -> Option<&EntryRow> {
        let mut rows = self.rows.iter();
        rows.find(|row| row.get(EntryField::Number) == id)
    }

    /// Gives drafts without a number a free one, close to their suppliers'
    /// own, also those of drafts that are `listed` already. A supplier without
    /// any gets the first free ones. Those with the same letters follow each
    /// other.
    pub fn fill_numbers(
        &self,
        drafts: &mut [EntryDraft],
        numbers: &Numbers,
        listed: &[&EntryDraft],
    ) {
        let mut groups: BTreeMap<&str, Vec<&mut EntryDraft>> = BTreeMap::new();
        for draft in drafts {
            if draft.get(EntryField::Number).is_none() {
                groups.entry(prefix(draft)).or_default().push(draft);
            }
        }
        for (prefix, drafts) in groups {
            let own: Vec<&str> = drafts
                .iter()
                .filter_map(|draft| draft.get(EntryField::Supplier))
                .flat_map(|supplier| {
                    let rows = self.rows_of(supplier);
                    let rows = rows.map(|row| row.get(EntryField::Number));
                    let listed = listed.iter();
                    let listed =
                        listed.filter(move |one| one.get(EntryField::Supplier) == Some(supplier));
                    rows.chain(listed.filter_map(|one| one.get(EntryField::Number)))
                })
                .collect();
            let count = u32::try_from(drafts.len()).unwrap_or(u32::MAX);
            let first = numbers.suggest(prefix, &own, count);
            let first = first.as_deref().and_then(split).map(|(_, first)| first);
            for (number, draft) in first.into_iter().flat_map(|first| first..).zip(drafts) {
                draft.set(EntryField::Number, &format!("{prefix}-{number:04}"));
            }
        }
    }

    /// The row below which a supplier's new conditions belong; the suppliers
    /// stand in alphabetical order.
    pub(super) fn place(&self, supplier: &str) -> u32 {
        let own = self.rows_of(supplier).map(|row| row.row).max();
        own.or_else(|| {
            let supplier = supplier.to_lowercase();
            let before = self.rows.iter();
            let before =
                before.filter(|row| row.get(EntryField::Supplier).to_lowercase() < supplier);
            before.map(|row| row.row).max()
        })
        .unwrap_or(self.template - 1)
    }
}
