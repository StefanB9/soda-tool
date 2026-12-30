//! Reads what the user types.

use crate::{
    calculate::{Level, Unit},
    contract::{Offer, amount, dates, share},
};

/// Reads "3%", "80,000", "from 10%: 3%, from 20%: 4%" or
/// "from 1,000,000: 5,000".
pub(super) fn parse_offer(text: &str) -> Option<Offer> {
    let text = text.trim();
    let Some(levels) = text.strip_prefix("from ") else {
        return share(text)
            .map(Offer::Share)
            .or_else(|| amount(text).map(Offer::Amount));
    };
    let mut units = None;
    let levels = levels
        .split("from ")
        .map(|level| {
            let (from, discount) = level.split_once(':')?;
            let (from, own) = match share(from) {
                Some(from) => (from, Unit::Percent),
                None => (amount(from)?, Unit::Amount),
            };
            let discount = discount.trim().trim_end_matches(',');
            let (discount, granted) = match share(discount) {
                Some(discount) => (discount, Unit::Percent),
                None => (amount(discount)?, Unit::Amount),
            };
            let both = (own, granted);
            if units.replace(both).is_some_and(|before| before != both) {
                return None;
            }
            Some(Level { from, discount })
        })
        .collect::<Option<Vec<_>>>()?;
    let (levels_in, discount_in) = units?;
    Some(Offer::Levels {
        levels_in,
        discount_in,
        levels,
    })
}

pub(super) fn read_day(text: &str) -> Option<u32> {
    match dates(text).as_slice() {
        [day] => Some(*day),
        _ => None,
    }
}
