//! Finds free condition numbers.

use std::collections::{BTreeMap, BTreeSet};

/// The highest number.
const LAST: u32 = 9_999;

/// Splits "WKZ-9012" into its letters and its number.
pub(super) fn split(id: &str) -> Option<(&str, u32)> {
    let (prefix, digits) = id.split_once('-')?;
    let is_number = !digits.is_empty() && digits.bytes().all(|byte| byte.is_ascii_digit());
    let number = digits.parse().ok().filter(|_| is_number)?;
    Some((prefix, number))
}

/// The numbers of signed conditions that a text names, such as "WKZ-9012" in
/// "Acme WKZ-9012/26Q3".
pub(crate) fn mentioned(text: &str) -> impl Iterator<Item = String> {
    ["BON", "WKZ"].into_iter().flat_map(move |prefix| {
        text.split(prefix).skip(1).filter_map(move |rest| {
            let rest = rest.strip_prefix('-')?;
            let end = rest.find(|c: char| !c.is_ascii_digit());
            let digits = rest.get(..end.unwrap_or(rest.len()))?;
            let number: u32 = digits.parse().ok()?;
            (1..=LAST)
                .contains(&number)
                .then(|| format!("{prefix}-{number:04}"))
        })
    })
}

/// The numbers that are used, by their letters.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Numbers(BTreeMap<String, BTreeSet<u32>>);

impl Numbers {
    /// Collects numbers such as "WKZ-9012"; other texts are left out.
    pub fn new<'a>(ids: impl IntoIterator<Item = &'a str>) -> Self {
        let mut numbers = Self::default();
        for id in ids {
            numbers.add(id);
        }
        numbers
    }

    /// Adds a number.
    pub fn add(&mut self, id: &str) {
        if let Some((prefix, number)) = split(id) {
            let own = self.0.entry(prefix.to_owned()).or_default();
            own.insert(number);
        }
    }

    /// Forgets a number.
    pub fn remove(&mut self, id: &str) {
        if let Some((prefix, number)) = split(id)
            && let Some(own) = self.0.get_mut(prefix)
        {
            own.remove(&number);
        }
    }

    /// True if a number is used, whatever its leading zeros.
    pub fn has(&self, id: &str) -> bool {
        split(id).is_some_and(|(prefix, number)| {
            let own = self.0.get(prefix);
            own.is_some_and(|own| own.contains(&number))
        })
    }

    /// The first of `count` free numbers in a row, as close as possible to
    /// `own` ones. Without any with the same letters, the lowest ones.
    pub fn suggest(&self, prefix: &str, own: &[&str], count: u32) -> Option<String> {
        let none = BTreeSet::new();
        let used = self.0.get(prefix).unwrap_or(&none);
        let own: Vec<u32> = own
            .iter()
            .filter_map(|id| split(id))
            .filter(|(own, _)| *own == prefix)
            .map(|(_, number)| number)
            .collect();
        let room = count.checked_sub(1)?;
        let mut best: Option<(u32, u32)> = None;
        let mut try_gap = |first: u32, last: u32| {
            if last < first || last - first < room {
                return;
            }
            if own.is_empty() {
                best = best.or(Some((0, first)));
            }
            for near in &own {
                // The gap has no used number, so all are on one side of it.
                let (distance, start) = if *near < first {
                    (first - near, first)
                } else {
                    (near.saturating_sub(last), last - room)
                };
                let start = (distance, start);
                // Of two at the same distance, the later one.
                if best.is_none_or(|(least, _)| start.0 <= least) {
                    best = Some(start);
                }
            }
        };
        let mut first = 1;
        for number in used {
            if *number > first {
                try_gap(first, number - 1);
            }
            first = number + 1;
        }
        if first <= LAST {
            try_gap(first, LAST);
        }
        best.map(|(_, start)| format!("{prefix}-{start:04}"))
    }
}
