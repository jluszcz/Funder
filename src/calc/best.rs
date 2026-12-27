//! Which single fund a dollar target is best given from: the most gain removed
//! per dollar given.

use super::gain::{self, Part, Valuation};
use super::plan_shares;
use super::select::{self, Candidate};
use crate::money::Cents;
use crate::shares::Shares;
use chrono::NaiveDate;

/// A priced fund and the lots a donation could draw on.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Fund {
    pub ticker: String,
    pub price: Cents,
    pub candidates: Vec<Candidate>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Choice {
    /// The fund whose automatic selection covers the target with the most gain
    /// per dollar given.
    Best {
        ticker: String,
        shares: Shares,
        gain: Cents,
    },
    /// No fund covers the target alone; the one whose selection reaches the
    /// most value, when any reaches any.
    NoneCovers { closest: Option<(String, Cents)> },
}

/// The fund to give `target` from: of those whose long-term gaining lots
/// reach it, the one removing the most gain per dollar given, so that a fund
/// is not chosen for overshooting the target. Ties go to the first ticker, so
/// the choice does not move between runs.
pub fn best_fund(funds: &[Fund], target: Cents, on: NaiveDate) -> Choice {
    let mut best: Option<(&str, Shares, Cents, Cents)> = None;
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
        if value >= target {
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
            // `gain / value` against `g / v`, cross-multiplied.
            if best.is_none_or(|(t, _, g, v)| {
                let this = i128::from(gain.0) * i128::from(v.0);
                let other = i128::from(g.0) * i128::from(value.0);
                beats((this, &f.ticker), (other, t))
            }) {
                best = Some((&f.ticker, shares, gain, value));
            }
        } else if value > Cents::ZERO
            && closest.is_none_or(|(t, v)| beats((value, &f.ticker), (v, t)))
        {
            closest = Some((&f.ticker, value));
        }
    }
    match best {
        Some((ticker, shares, gain, _)) => Choice::Best {
            ticker: ticker.to_string(),
            shares,
            gain,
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
    if held.at(fund.price) >= target {
        held
    } else {
        whole
    }
}

/// The larger amount wins; an equal one goes to the earlier ticker.
fn beats<T: Ord>((amount, ticker): (T, &str), (other, other_ticker): (T, &str)) -> bool {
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
