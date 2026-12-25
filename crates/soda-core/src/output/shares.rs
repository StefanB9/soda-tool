//! How an amount is spread over accounts.

use rust_decimal::{Decimal, RoundingStrategy};

/// The part of an amount that belongs to an account.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Share {
    /// The account's number.
    pub account: String,
    /// Such as 0.25 for a quarter.
    pub share: Decimal,
}

/// The digits of a share in the files: four of a percentage.
const DIGITS: u32 = 6;

/// How far the workbook's shares may be from 100% to count as rounding.
const TOLERANCE: Decimal = Decimal::from_parts(1, 0, 0, false, 4);

/// Shares ready for the files.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Tidied {
    /// Positive, rounded, in the order of the accounts.
    pub shares: Vec<Share>,
    /// The sum of the negative shares, which the largest one took over.
    pub moved: Decimal,
    /// What the workbook's shares add up to.
    pub total: Decimal,
}

impl Tidied {
    /// True if the workbook spreads the whole amount.
    pub fn is_complete(&self) -> bool {
        !self.shares.is_empty() && (self.total - Decimal::ONE).abs() <= TOLERANCE
    }
}

/// Rounds the shares and leaves none negative. Complete shares add up to
/// exactly 1.
pub(super) fn tidy(shares: &[Share]) -> Tidied {
    let total: Decimal = shares.iter().map(|share| share.share).sum();
    let moved = shares
        .iter()
        .map(|share| share.share)
        .filter(Decimal::is_sign_negative)
        .sum();
    let mut tidied = Tidied {
        shares: shares
            .iter()
            .filter(|share| share.share > Decimal::ZERO)
            .map(|share| Share {
                account: share.account.clone(),
                share: rounded(share.share, DIGITS),
            })
            .filter(|share| !share.share.is_zero())
            .collect(),
        moved,
        total,
    };
    let sum: Decimal = tidied.shares.iter().map(|share| share.share).sum();
    let target = if tidied.is_complete() {
        Decimal::ONE
    } else {
        rounded(total, DIGITS)
    };
    if let Some(largest) = largest(&tidied.shares)
        && let Some(share) = tidied.shares.get_mut(largest)
    {
        share.share += target - sum;
        if share.share <= Decimal::ZERO {
            // The negative shares outweigh every other.
            tidied.shares.clear();
        }
    }
    tidied
}

/// Each share's part of an amount, in cents. What rounding leaves over goes
/// to the largest share, so the parts add up to the amount.
pub(super) fn amounts(shares: &[Share], amount: Decimal) -> Vec<Decimal> {
    let mut parts: Vec<_> = shares
        .iter()
        .map(|share| cents(share.share * amount))
        .collect();
    let rest = cents(amount) - parts.iter().sum::<Decimal>();
    if let Some(part) = largest(shares).and_then(|largest| parts.get_mut(largest)) {
        *part += rest;
    }
    parts
}

/// An amount rounded to cents as Excel does.
pub(crate) fn cents(amount: Decimal) -> Decimal {
    rounded(amount, 2)
}

fn rounded(number: Decimal, digits: u32) -> Decimal {
    number.round_dp_with_strategy(digits, RoundingStrategy::MidpointAwayFromZero)
}

/// The position of the largest share, the first of several.
fn largest(shares: &[Share]) -> Option<usize> {
    let mut best: Option<(usize, Decimal)> = None;
    for (index, share) in shares.iter().enumerate() {
        if best.is_none_or(|(_, largest)| share.share > largest) {
            best = Some((index, share.share));
        }
    }
    best.map(|(index, _)| index)
}
