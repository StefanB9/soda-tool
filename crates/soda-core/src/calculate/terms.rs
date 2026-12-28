//! What a condition is worth, from its terms and the purchase volumes.

#[cfg(test)]
mod tests;

use rust_decimal::{Decimal, RoundingStrategy, prelude::ToPrimitive};

use crate::{check::EXCEL_TO_1970, quarter::Quarter};

/// The digits Excel rounds a base and a percentage to.
const DIGITS: u32 = 4;

/// What a level or discount is measured in.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Unit {
    /// A share, such as 0.02 for 2%.
    Percent,
    /// An amount in the condition's currency.
    Amount,
}

/// When a condition is invoiced.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Invoicing {
    /// After every quarter.
    Quarterly,
    /// After the second and the fourth quarter.
    BiAnnually,
    /// After the fourth quarter.
    Annually,
    /// Once, in the quarter with this number; `None` without a date.
    OneOff(Option<u8>),
}

impl Invoicing {
    /// Reads the word in the workbook and the date of a one-off.
    pub(crate) fn read(word: &str, date: Option<Decimal>) -> Option<Self> {
        let quarter = date.and_then(|serial| {
            let day = serial.to_u32()?.checked_sub(EXCEL_TO_1970)?;
            Some(Quarter::of_day(day)?.number())
        });
        match word {
            "quarterly" => Some(Self::Quarterly),
            "bi-annually" => Some(Self::BiAnnually),
            "annually" => Some(Self::Annually),
            "one-off" => Some(Self::OneOff(quarter)),
            _ => None,
        }
    }
}

/// A level and the discount it gives.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Level {
    /// The volume or growth from which it applies.
    pub from: Decimal,
    /// The discount.
    pub discount: Decimal,
}

/// The purchases of all conditions that share their levels, in the currency
/// of the levels.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Combined {
    /// The volume that counts.
    pub volume: Decimal,
    /// Last year's volume, or the one agreed as last year's.
    pub last_year: Decimal,
}

/// What a condition says, with the volumes it applies to.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Terms {
    /// The volume expected for the year.
    pub estimate: Decimal,
    /// The volumes of the four quarters.
    pub volumes: [Decimal; 4],
    /// The quarters with a figure entered by hand, even if it is 0.
    pub entered: [bool; 4],
    /// Last year's volume.
    pub last_year: Decimal,
    /// The volume agreed as last year's.
    pub agreed: Option<Decimal>,
    /// Only the volume above the agreed one counts.
    pub incremental: bool,
    /// A growth calculated elsewhere, such as by weight.
    pub growth: Option<Decimal>,
    /// What the levels are measured in: volume or growth.
    pub levels_in: Unit,
    /// The levels, the lowest first.
    pub levels: Vec<Level>,
    /// What the discounts are measured in.
    pub discount_in: Unit,
    /// The percentage rises evenly between two levels.
    pub interpolated: bool,
    /// The purchases that decide the level, if other conditions share it.
    pub combined: Option<Combined>,
    /// When it is invoiced.
    pub invoicing: Invoicing,
    /// Only signed conditions are invoiced.
    pub signed: bool,
}

/// What a condition is worth, step by step, in its currency.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Worth {
    /// The volume that counts.
    pub base: Decimal,
    /// The growth on last year, if the levels need it and it is known.
    pub growth: Option<Decimal>,
    /// The number of the level reached, counted from 1.
    pub level: Option<usize>,
    /// The percentage reached.
    pub percent: Option<Decimal>,
    /// The value for the year.
    pub value: Decimal,
    /// The amounts to be invoiced for the four quarters.
    pub quarters: [Decimal; 4],
}

impl Terms {
    /// Calculates the condition as the workbook's rules do.
    pub fn worth(&self) -> Worth {
        let base = if self.incremental {
            self.estimate - self.agreed.unwrap_or_default()
        } else {
            self.estimate
        };
        // Shared levels are reached together.
        let volume = self.combined.map_or(base, |combined| combined.volume);
        let growth = match self.levels_in {
            Unit::Percent => self.growth.or_else(|| self.growth_of(volume)),
            Unit::Amount => None,
        };
        let measured = match self.levels_in {
            Unit::Percent => growth,
            Unit::Amount => Some(volume),
        };
        let reached = measured.and_then(|measured| {
            // Excel rounds an amount up first, so that a last digit cannot
            // cost a level.
            let rounded = match self.levels_in {
                Unit::Percent => measured,
                Unit::Amount => {
                    measured.round_dp_with_strategy(DIGITS, RoundingStrategy::AwayFromZero)
                }
            };
            let number = self
                .levels
                .iter()
                .take_while(|level| level.from <= rounded)
                .count();
            let level = self.levels.get(number.checked_sub(1)?)?;
            Some((number, *level, measured))
        });
        let Some((number, level, measured)) = reached else {
            return Worth {
                base,
                growth,
                ..Worth::default()
            };
        };
        let (percent, value) = match self.discount_in {
            Unit::Percent => {
                let next = self.levels.get(number).filter(|_| self.interpolated);
                let percent = next
                    .map_or(level.discount, |next| between(level, *next, measured))
                    .round_dp_with_strategy(DIGITS, RoundingStrategy::MidpointAwayFromZero);
                (Some(percent), base * percent)
            }
            Unit::Amount => (None, level.discount),
        };
        Worth {
            base,
            growth,
            level: Some(number),
            percent,
            value,
            quarters: self.quarters(percent, value),
        }
    }

    /// The growth of a volume; `None` if there is nothing to compare it with.
    fn growth_of(&self, volume: Decimal) -> Option<Decimal> {
        let before = if let Some(combined) = self.combined {
            combined.last_year
        } else if self.incremental {
            self.agreed?
        } else {
            self.agreed.unwrap_or(self.last_year)
        };
        let ratio = volume.checked_div(before)?;
        Some(if self.incremental {
            ratio
        } else {
            ratio - Decimal::ONE
        })
    }

    /// The amounts to be invoiced for the four quarters.
    fn quarters(&self, percent: Option<Decimal>, value: Decimal) -> [Decimal; 4] {
        let nothing = Decimal::ZERO;
        // The workbook invoices nothing for a condition without a value.
        if !self.signed || value.is_zero() {
            return [nothing; 4];
        }
        let [first, second, third, fourth] = self.volumes;
        match self.invoicing {
            Invoicing::Quarterly => match percent {
                Some(percent) => self.volumes.map(|volume| volume * percent),
                None => [value / Decimal::from(4); 4],
            },
            Invoicing::BiAnnually => {
                let half = value / Decimal::TWO;
                let [middle, end] = percent.map_or([half; 2], |percent| {
                    [(first + second) * percent, (third + fourth) * percent]
                });
                [nothing, middle, nothing, end]
            }
            Invoicing::Annually => [nothing, nothing, nothing, value],
            Invoicing::OneOff(date) => [1, 2, 3, 4].map(|quarter| {
                if date == Some(quarter) {
                    value
                } else {
                    nothing
                }
            }),
        }
    }
}

/// The percentage between two levels, by how far the volume or growth is on
/// its way to the next one.
fn between(level: Level, next: Level, measured: Decimal) -> Decimal {
    (measured - level.from)
        .checked_div(next.from - level.from)
        .map_or(level.discount, |way| {
            level.discount + way * (next.discount - level.discount)
        })
}
