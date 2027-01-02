//! The rules for filling a workbook's figures: no files, no window, no clock.

mod accrual;
mod address;
mod amount;
mod calculate;
mod calendar;
mod check;
mod contract;
mod country;
mod detail;
mod entered;
mod entry;
mod error;
mod headers;
mod known;
mod layout;
mod output;
mod propose;
mod quarter;
mod query;
mod rates;
mod references;
mod report;
mod reporting;
mod row;
mod rule;
mod sap;
mod snapshot;
mod source;
mod split;
mod suggest;
mod supplier;
mod template;
mod ticket;
mod twice;
mod vat;

use rust_decimal::Decimal;

pub use crate::{
    accrual::{
        Accounts, Accrual, AccrualChange, Adjustment, Closing, ClosingLine, Counts,
        Decision as AccrualDecision, Draft, Earned, Estimate, KeptLine, Missing, MissingReports,
        Month, Parts, ProposalSheets, Proposals, Source as AccrualSource, SummaryLine, Totals,
        accruals, earned, no_purchases, no_purchases_key,
    },
    amount::{AmountFormula, amount_text},
    calculate::{
        Agreements, Calculated, Calculation, CalculationSheets, Combined, Invoicing, Level,
        LevelGroup, Linked, Maximum, Problem, Results, Step, Taken, Terms, Total, Unit, Worth,
        YearRate, calculate,
    },
    calendar::{date, day_text, typed_day},
    check::{
        Acceptance, CONDITIONS, Cause, Check, CheckSheets, Discount, Elsewhere, ErrorCell,
        ErrorReason, Finding, Group, INFO, KnownDiscounts, Place, SPLIT, check,
    },
    contract::{
        Aspect, ColumnChoices, Contract, ContractBook, ContractCell, ContractCheck,
        ContractChoices, ContractColumn, ContractCondition, ContractDifference, ContractError,
        ContractLine, ContractPage, ContractRow, ContractTerm, MatchedRow, Matching, Offer, Once,
        Supplement, TermColumns, compare_contract, read_contract_book, read_contracts, same_name,
        suggest_contract_supplier,
    },
    country::Country,
    detail::{DetailColumn, DetailColumns},
    entry::{
        CellChange, EntryBook, EntryCell, EntryCheck, EntryDraft, EntryField, EntryFile, EntryHint,
        EntryProblem, EntryRow, EntrySheet, Numbers, Pasted, PastedCell, PlannedChange,
        SignedDraft, Signing, Span, WrittenCell, entry_file, read_entry_book, read_workbook_year,
    },
    error::CoreError,
    known::{KnownSuppliers, SUPPLIER_SHEETS},
    layout::{AutoshipRows, Content, Formula, Grid, Value, read_rows},
    output::{
        Before, Billed, Billing, Hold, Layout, OutputBook, OutputCell, OutputCondition, OutputItem,
        OutputKind, OutputSheet, OutputSheets, PastFile, Period, Progress, Reasons, ServiceCodes,
        Share, Tidied, items, price_sheet, service_sheets, upload_rows,
    },
    propose::{ByHand, Drift, NewFigure, Proposal, Status, propose, propose_none},
    quarter::Quarter,
    query::QueryResult,
    rates::{QuarterRates, Rates},
    report::{Report, ReportFormat, ReportKey, ReportLine, ReportedVat},
    reporting::{
        ReportPeriod, ReportStatus, ReportStep, Reporting, ReportingRow, ReportingSupplier, Rhythm,
        read_reporting,
    },
    row::{AutoshipRow, Figure, RowKey},
    rule::{Decision, MatchKey, PriceBasis, Rule},
    sap::{
        CutOff, LatePosting, Postings, SapAccrual, SapInvoiced, SapLoose, SplitLink, follow_links,
    },
    snapshot::{
        ChangeKind, ConditionFigures, Difference, Field, FigureName, Shown, Snapshot, Subject,
    },
    source::{Data, compare_source, has_weights, wrong_years},
    split::Split,
    suggest::{Evidence, NameMatch, Suggestion, suggest},
    supplier::{
        CellState, GroupKey, Open, PlannedCell, RowSuggestion, SupplierChoices, SupplierPlan,
        SupplierRow, VatKey, Workbook, plan, read_supplier_rows, suggest_rates_count, suggest_rows,
        suggest_supplier,
    },
    template::for_year,
    ticket::{
        ExportedTicket, Finished, NoEntry, OVERVIEW_HEAD, Overview, OverviewTicket, Stage,
        TakenOver, TicketCheck, TicketFacts, TicketLinks, TicketNotes, TicketRow, TicketStep,
        TicketYear, Todo, YearFacts, overview_rows, read_overview, read_ticket_export,
        read_ticket_links, read_ticket_rows, take_over, ticket_number, tickets_of,
    },
    twice::counted_twice,
    vat::{Vat, VatKind},
};

/// True if two amounts differ by at most one cent.
pub(crate) fn same_amount(a: Decimal, b: Decimal) -> bool {
    (a - b).abs() <= Decimal::new(1, 2)
}
