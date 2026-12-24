//! What changed since an earlier copy, in words.

#[cfg(test)]
mod tests;

use soda_core::{ChangeKind, Difference, Shown, Snapshot, Subject};
use soda_store::CheckedCopy;

use crate::text;

/// A workbook copy compared with an earlier one.
#[derive(Debug, Clone)]
pub(crate) struct Changes {
    snapshot: Snapshot,
    /// The other copies, the latest first.
    others: Vec<CheckedCopy>,
    differences: Vec<Difference>,
}

impl Changes {
    /// The copy with the number `own` among all checked copies. Nothing is
    /// compared yet.
    pub(crate) fn new(snapshot: Snapshot, copies: Vec<CheckedCopy>, own: Option<i64>) -> Self {
        Self {
            snapshot,
            others: copies
                .into_iter()
                .filter(|copy| Some(copy.id) != own)
                .collect(),
            differences: Vec::new(),
        }
    }

    /// The copies to compare with, the latest first.
    pub(crate) fn others(&self) -> &[CheckedCopy] {
        &self.others
    }

    /// Compares the copy with another one, or with none.
    pub(crate) fn compare(&mut self, old: Option<&Snapshot>) {
        self.differences = old.map_or_else(Vec::new, |old| self.snapshot.since(old));
    }

    /// What is different.
    pub(crate) fn differences(&self) -> &[Difference] {
        &self.differences
    }
}

/// What a difference is about, such as "Acme, W-1: Bonus".
pub(crate) fn title(difference: &Difference) -> String {
    let Difference {
        supplier,
        description,
        ..
    } = difference;
    match &difference.subject {
        Subject::Condition(id) => format!("{supplier}, {id}: {description}"),
        Subject::Figures => format!("{supplier}: {description}"),
    }
}

/// What happened, such as "New condition" or "Base, Value in €".
pub(crate) fn summary(difference: &Difference) -> String {
    let what = match difference.subject {
        Subject::Condition(_) => "condition",
        Subject::Figures => "row in Manual Entries",
    };
    match difference.kind {
        ChangeKind::Added => format!("New {what}"),
        ChangeKind::Removed => format!("Removed {what}"),
        ChangeKind::Changed => {
            let fields: Vec<_> = difference
                .fields
                .iter()
                .map(|(field, ..)| field.to_string())
                .collect();
            fields.join(", ")
        }
    }
}

/// A field's text or number before or after.
pub(crate) fn shown(shown: &Shown) -> String {
    match shown {
        Shown::Text(text) if text.is_empty() => text::amount_or_dash(None),
        Shown::Text(text) => text.clone(),
        Shown::Share(share) => share.map_or_else(|| text::amount_or_dash(None), text::share),
        Shown::Amount(amount) => text::amount_or_dash(*amount),
    }
}

/// A copy to choose, such as "book.xlsm · Q3 2026 · checked on 24 Dec 2026".
pub(crate) fn copy_name(copy: &CheckedCopy) -> String {
    let quarter = copy.quarter.map_or_else(String::new, |quarter| {
        format!("{} · ", text::quarter(quarter))
    });
    let day = text::day(copy.day);
    format!("{} · {quarter}checked on {day}", copy.file_name)
}
