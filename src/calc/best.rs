//! Which single fund a dollar target is best given from: the most gain removed
//! per dollar given.

use super::gain::{self, Part, Valuation};
use super::plan_shares;
use super::select::{self, Candidate};
use crate::money::Cents;
use crate::shares::{SCALE, Shares};
use chrono::NaiveDate;
use std::cmp::Ordering;

/// A priced fund and the lots a donation could draw on.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Fund {
    pub ticker: String,
    pub price: Cents,
    pub candidates: Vec<Candidate>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Choice {
    /// The fund [`best_fund`] ranks first of those that reach the target.
    Best {
        ticker: String,
        shares: Shares,
        gain: Cents,
    },
    /// No fund covers the target alone; the one whose selection reaches the
    /// most value, when any reaches any.
    NoneCovers { closest: Option<(String, Cents)> },
}

/// How far past the target, as a percent of it, a plan may go and still
/// compete on gain.
const MAX_OVERSHOOT_PERCENT: i128 = 10;

/// What a fund whose lots reach the target would give.
struct Cover<'a> {
    ticker: &'a str,
    shares: Shares,
    value: Cents,
    gain: Cents,
}

impl Cover<'_> {
    fn is_close(&self, target: Cents) -> bool {
        i128::from(self.value.0) * 100 <= i128::from(target.0) * (100 + MAX_OVERSHOOT_PERCENT)
    }

    /// `Less` when this is the better choice.
    fn compare(&self, other: &Cover, target: Cents) -> Ordering {
        let close = self.is_close(target);
        let by_value = if close {
            Ordering::Equal
        } else {
            self.value.cmp(&other.value)
        };
        // `gain / value` against the other's, cross-multiplied.
        let rate = i128::from(self.gain.0) * i128::from(other.value.0);
        let other_rate = i128::from(other.gain.0) * i128::from(self.value.0);
        other
            .is_close(target)
            .cmp(&close)
            .then(by_value)
            .then(other_rate.cmp(&rate))
            .then(self.ticker.cmp(other.ticker))
    }
}

/// The fund to give `target` from: of those whose long-term gaining lots
/// reach it without going far past it, the one removing the most gain per
/// dollar given. When every fund goes far past it, as when a share costs more
/// than the target, the one giving the least. Ties go to the first ticker, so
/// the choice does not move between runs.
pub fn best_fund(funds: &[Fund], target: Cents, on: NaiveDate) -> Choice {
    let mut best: Option<Cover> = None;
    let mut closest: Option<(&str, Cents)> = None;
    for f in funds {
        let shares = plan_shares(target, f.price);
        if shares <= Shares::ZERO {
            continue;
        }
        let valuation = Valuation::AtPrice(f.price);
        let selection = select::automatic(&f.candidates, shares, valuation, on);
        // Every share of a fund can reach the target and still fall short of
        // the whole share it was rounded up to.
        let shares = shares - selection.shortfall;
        let value = shares.at(f.price);
        if reaches(shares, f.price, target) {
            let parts: Vec<Part> = selection
                .picks
                .iter()
                .filter_map(|p| {
                    let c = f.candidates.iter().find(|c| c.lot == p.lot)?;
                    Some(Part {
                        lot: p.lot,
                        shares: p.shares,
                        price: c.price,
                    })
                })
                .collect();
            let gain = gain::totals(&parts, valuation).gain;
            let cover = Cover {
                ticker: &f.ticker,
                shares,
                value,
                gain,
            };
            if best
                .as_ref()
                .is_none_or(|b| cover.compare(b, target).is_lt())
            {
                best = Some(cover);
            }
        } else if value > Cents::ZERO
            && closest.is_none_or(|(t, v)| beats((value, &f.ticker), (v, t)))
        {
            closest = Some((&f.ticker, value));
        }
    }
    match best {
        Some(c) => Choice::Best {
            ticker: c.ticker.to_string(),
            shares: c.shares,
            gain: c.gain,
        },
        None => Choice::NoneCovers {
            closest: closest.map(|(t, v)| (t.to_string(), v)),
        },
    }
}

/// The shares to plan from `fund` for `target`: the whole shares that reach
/// it, or every eligible share when those reach it with a part share. A fund
/// that cannot reach it keeps the whole shares, so the plan shows how far
/// short it falls.
pub fn shares_for(fund: &Fund, target: Cents, on: NaiveDate) -> Shares {
    let whole = plan_shares(target, fund.price);
    let valuation = Valuation::AtPrice(fund.price);
    let held = whole - select::automatic(&fund.candidates, whole, valuation, on).shortfall;
    if reaches(held, fund.price, target) {
        held
    } else {
        whole
    }
}

/// Whether `shares` are worth `target`, unrounded: a value rounded up to the
/// target falls short of it.
fn reaches(shares: Shares, price: Cents, target: Cents) -> bool {
    shares.milli_cents(price) >= i128::from(target.0) * i128::from(SCALE)
}

/// The larger amount wins; an equal one goes to the earlier ticker.
fn beats((amount, ticker): (Cents, &str), (other, other_ticker): (Cents, &str)) -> bool {
    amount > other || (amount == other && ticker < other_ticker)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::calc::select::Candidate;
    use crate::id::LotId;
    use crate::money::Cents;
    use crate::shares::Shares;
    use chrono::NaiveDate;
    use jluszcz_finance_utils::testing::day;

    fn on() -> NaiveDate {
        day(2026, 6, 1)
    }

    fn fund(ticker: &str, price: i64, lots: &[(i64, NaiveDate, i64, i64)]) -> Fund {
        Fund {
            ticker: ticker.into(),
            price: Cents(price),
            candidates: lots
                .iter()
                .map(|&(id, bought, price, shares)| Candidate {
                    lot: LotId(id),
                    bought,
                    price: Cents(price),
                    available: Shares::whole(shares),
                })
                .collect(),
        }
    }

    fn old() -> NaiveDate {
        day(2020, 1, 10)
    }

    #[test]
    fn the_fund_that_removes_the_most_gain_is_best() {
        let funds = [
            fund("TDF45", 5_000, &[(1, old(), 2_000, 20)]),
            fund("TDF35", 4_000, &[(2, old(), 1_000, 20)]),
        ];
        assert_eq!(
            best_fund(&funds, Cents(40_000), on()),
            Choice::Best {
                ticker: "TDF35".into(),
                shares: Shares::whole(10),
                gain: Cents(30_000),
            }
        );
    }

    #[test]
    fn a_fund_is_not_best_for_overshooting_the_target() {
        let funds = [
            fund("TDF35", 40_000, &[(1, old(), 30_000, 20)]),
            fund("TDF45", 5_000, &[(2, old(), 500, 20)]),
        ];
        assert_eq!(
            best_fund(&funds, Cents(10_000), on()),
            Choice::Best {
                ticker: "TDF45".into(),
                shares: Shares::whole(2),
                gain: Cents(9_000),
            }
        );
    }

    #[test]
    fn a_steeper_gain_does_not_excuse_going_far_past_the_target() {
        let funds = [
            fund("TDF35", 500_000, &[(1, old(), 50_000, 20)]),
            fund("TDF45", 1_000, &[(2, old(), 800, 20)]),
        ];
        let Choice::Best { ticker, shares, .. } = best_fund(&funds, Cents(10_000), on()) else {
            panic!("no fund chosen");
        };
        assert_eq!((ticker.as_str(), shares), ("TDF45", Shares::whole(10)));
    }

    #[test]
    fn a_small_overshoot_does_not_rule_out_the_steeper_gain() {
        let funds = [
            fund("TDF35", 5_100, &[(1, old(), 1_000, 20)]),
            fund("TDF45", 1_000, &[(2, old(), 800, 20)]),
        ];
        let Choice::Best { ticker, shares, .. } = best_fund(&funds, Cents(10_000), on()) else {
            panic!("no fund chosen");
        };
        assert_eq!((ticker.as_str(), shares), ("TDF35", Shares::whole(2)));
    }

    #[test]
    fn when_every_fund_goes_far_past_the_target_the_one_giving_least_is_best() {
        let funds = [
            fund("TDF35", 40_000, &[(1, old(), 1_000, 20)]),
            fund("TDF45", 20_000, &[(2, old(), 15_000, 20)]),
        ];
        let Choice::Best { ticker, shares, .. } = best_fund(&funds, Cents(10_000), on()) else {
            panic!("no fund chosen");
        };
        assert_eq!((ticker.as_str(), shares), ("TDF45", Shares::whole(1)));
    }

    #[test]
    fn a_part_share_whose_value_only_rounds_up_to_the_target_does_not_reach_it() {
        // 3.002 shares at $33.33 are worth $100.05666.
        let mut f = fund("TDF45", 3_333, &[(1, old(), 2_000, 0)]);
        f.candidates[0].available = Shares(3_002);
        let target = Cents(10_006);
        assert!(matches!(
            best_fund(std::slice::from_ref(&f), target, on()),
            Choice::NoneCovers { .. }
        ));
        assert_eq!(shares_for(&f, target, on()), Shares::whole(4));
    }

    #[test]
    fn a_fund_that_falls_short_is_passed_over_for_one_that_covers() {
        let funds = [
            fund("TDF45", 5_000, &[(1, old(), 2_000, 20)]),
            fund("TDF35", 4_000, &[(2, old(), 1_000, 5)]),
        ];
        assert_eq!(
            best_fund(&funds, Cents(40_000), on()),
            Choice::Best {
                ticker: "TDF45".into(),
                shares: Shares::whole(8),
                gain: Cents(24_000),
            }
        );
    }

    #[test]
    fn equal_gains_go_to_the_first_ticker() {
        let funds = [
            fund("TDF45", 5_000, &[(1, old(), 2_000, 20)]),
            fund("TDF35", 5_000, &[(2, old(), 2_000, 20)]),
        ];
        let Choice::Best { ticker, .. } = best_fund(&funds, Cents(40_000), on()) else {
            panic!("no fund chosen");
        };
        assert_eq!(ticker, "TDF35");
    }

    #[test]
    fn short_term_lots_do_not_count_toward_covering() {
        let funds = [fund("TDF45", 5_000, &[(1, day(2026, 3, 1), 2_000, 20)])];
        assert_eq!(
            best_fund(&funds, Cents(40_000), on()),
            Choice::NoneCovers { closest: None }
        );
    }

    #[test]
    fn when_none_covers_the_closest_is_the_one_reaching_the_most_value() {
        let funds = [
            fund("TDF45", 5_000, &[(1, old(), 2_000, 4)]),
            fund("TDF35", 4_000, &[(2, old(), 1_000, 6)]),
        ];
        assert_eq!(
            best_fund(&funds, Cents(100_000), on()),
            Choice::NoneCovers {
                closest: Some(("TDF35".into(), Cents(24_000))),
            }
        );
    }

    #[test]
    fn a_target_below_the_price_is_covered_by_one_share() {
        let funds = [fund("TDF45", 5_000, &[(1, old(), 2_000, 20)])];
        assert_eq!(
            best_fund(&funds, Cents(4_000), on()),
            Choice::Best {
                ticker: "TDF45".into(),
                shares: Shares::whole(1),
                gain: Cents(3_000),
            }
        );
    }

    #[test]
    fn a_fund_whose_last_part_share_reaches_the_target_covers_it() {
        let mut f = fund("TDF45", 5_000, &[(1, old(), 2_000, 0)]);
        f.candidates[0].available = Shares(8_500);
        assert_eq!(
            best_fund(&[f], Cents(42_000), on()),
            Choice::Best {
                ticker: "TDF45".into(),
                shares: Shares(8_500),
                gain: Cents(25_500),
            }
        );
    }
}
