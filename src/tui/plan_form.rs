//! The plan form: a ticker and a dollar target, the shares that buys at the
//! current price, and a live preview of the lots it would draw on. A blank
//! ticker leaves the fund to [`donate::best_fund`].

use super::form::{Field, Form, Outcome};
use super::lots::percent;
use crate::calc::best::Choice;
use crate::db::Db;
use crate::donate::{self, BestFund, Plan};
use crate::shares::Shares;
use anyhow::{Result, bail};
use chrono::NaiveDate;
use ratatui::crossterm::event::{KeyCode, KeyEvent};

pub(super) const TICKER: usize = 0;
pub(super) const TARGET: usize = 1;
pub(super) const SHARES: usize = 2;

pub(super) struct PlanForm {
    pub(super) form: Form,
    /// The name of the fund typed or chosen, when it has one.
    name: Option<String>,
    /// The fund chosen for the target while the ticker is blank, or why
    /// none could be; none while the target is blank too.
    best: Option<std::result::Result<BestFund, String>>,
    /// The preview, or why there is none; empty while nothing is typed.
    pub(super) preview: std::result::Result<Plan, String>,
    today: NaiveDate,
}

impl PlanForm {
    /// Opens on the target, with the ticker blank so the fund is chosen for
    /// it.
    pub(super) fn new(db: &Db, today: NaiveDate) -> PlanForm {
        let form = Form::new(
            " Plan a donation ",
            vec![
                Field::text("Ticker", ""),
                Field::text("Target $", ""),
                Field::text("Shares", ""),
            ],
            today,
        );
        let mut plan = PlanForm {
            form,
            name: None,
            best: None,
            preview: Err(String::new()),
            today,
        };
        plan.form.focus = TARGET;
        plan.refresh(db);
        plan
    }

    /// A change to the ticker or the target refills the shares; any key
    /// refreshes the preview.
    pub(super) fn on_key(&mut self, key: KeyEvent, db: &Db) -> Outcome {
        let before = (
            self.form.text(TICKER).to_string(),
            self.form.text(TARGET).to_string(),
        );
        let outcome = self.form.on_key(key);
        if self.form.text(TICKER) != before.0 || self.form.text(TARGET) != before.1 {
            self.fill_shares(db);
        }
        if key.code != KeyCode::Esc {
            self.refresh(db);
        }
        outcome
    }

    fn fill_shares(&mut self, db: &Db) {
        self.best = None;
        if self.form.text(TICKER).trim().is_empty() {
            if !self.form.text(TARGET).trim().is_empty() {
                self.best = Some(
                    self.form
                        .cents(TARGET)
                        .and_then(|target| donate::best_fund(db, target, self.today))
                        .map_err(|e| format!("{e:#}")),
                );
            }
            let shares = match &self.best {
                Some(Ok(BestFund {
                    choice: Choice::Best { shares, .. },
                    ..
                })) => shares.to_string(),
                _ => String::new(),
            };
            self.form.set(SHARES, shares);
            return;
        }
        let shares = (|| -> Result<Shares> {
            let ticker = self.form.ticker(TICKER)?;
            let target = self.form.cents(TARGET)?;
            donate::shares_for(db, &ticker, target, self.today)
        })();
        // Shares derived from a target that no longer prices are cleared, not
        // left behind for Enter to save.
        self.form
            .set(SHARES, shares.map(|s| s.to_string()).unwrap_or_default());
    }

    fn refresh(&mut self, db: &Db) {
        self.name = self
            .ticker()
            .and_then(|ticker| Ok(db.fund_names()?.remove(&ticker)))
            .unwrap_or_default();
        if self.form.text(SHARES).trim().is_empty() {
            self.preview = Err(String::new());
            return;
        }
        self.preview = self
            .parsed()
            .and_then(|(ticker, shares)| donate::preview_plan(db, &ticker, shares, self.today))
            .map_err(|e| format!("{e:#}"));
    }

    /// The fund chosen, or else its name; the preview; then the funds that
    /// could not be weighed.
    pub(super) fn notes(&self) -> Vec<String> {
        let best = match &self.best {
            None => {
                let mut notes: Vec<String> = self.name.iter().cloned().collect();
                notes.extend(self.preview_notes());
                return notes;
            }
            Some(Err(e)) => return vec![e.clone()],
            Some(Ok(best)) => best,
        };
        let mut notes = match &best.choice {
            Choice::Best { ticker, .. } => {
                let mut notes = vec![match &self.name {
                    Some(name) => format!("Best: {ticker} ({name})"),
                    None => format!("Best: {ticker}"),
                }];
                notes.extend(self.preview_notes());
                notes
            }
            Choice::NoneCovers { .. } => vec![self.none_covers()],
        };
        notes.extend(best.unpriced.iter().map(|t| format!("{t} has no price")));
        notes
    }

    fn none_covers(&self) -> String {
        let target = self.form.cents(TARGET).map(|c| c.usd()).unwrap_or_default();
        match &self.best {
            Some(Ok(BestFund {
                choice:
                    Choice::NoneCovers {
                        closest: Some((ticker, value)),
                    },
                ..
            })) => format!(
                "No one fund covers {target}; {ticker} comes closest at {}",
                value.usd()
            ),
            _ => format!("No one fund covers {target}"),
        }
    }

    /// The ticker typed, or the one chosen while the field is blank.
    fn ticker(&self) -> Result<String> {
        match &self.best {
            Some(Ok(BestFund {
                choice: Choice::Best { ticker, .. },
                ..
            })) => Ok(ticker.clone()),
            Some(Ok(_)) => bail!("{}", self.none_covers()),
            Some(Err(e)) => bail!("{e}"),
            // Shares with no target name no fund to choose by, and a target
            // typed now would replace them.
            None if self.form.text(TICKER).trim().is_empty()
                && !self.form.text(SHARES).trim().is_empty() =>
            {
                bail!("Ticker: needed to plan by shares; a blank one needs a target")
            }
            // A blank ticker asks for the fund to be chosen, so what is
            // missing is the target it is chosen for.
            None if self.form.text(TICKER).trim().is_empty() => {
                self.form.cents(TARGET)?;
                bail!("a target is needed to choose the fund")
            }
            None => self.form.ticker(TICKER),
        }
    }

    fn preview_notes(&self) -> Vec<String> {
        match &self.preview {
            Err(e) if e.is_empty() => Vec::new(),
            Err(e) => vec![e.clone()],
            Ok(plan) => {
                let t = &plan.totals;
                let lots = match plan.selection.picks.len() {
                    1 => "1 lot".to_string(),
                    n => format!("{n} lots"),
                };
                let pct = match percent(Some(t.gain), t.basis) {
                    p if p == "—" => String::new(),
                    p => format!(" (~{p})"),
                };
                let mut notes = vec![format!(
                    "{lots} · basis {} · value ~{} · gain ~{}{pct}",
                    t.basis.usd(),
                    t.value.usd(),
                    t.gain.usd(),
                )];
                if plan.selection.shortfall > Shares::ZERO {
                    notes.push(format!(
                        "{} shares short: o picks lots by hand once saved, those at a loss included",
                        plan.selection.shortfall
                    ));
                }
                notes
            }
        }
    }

    pub(super) fn parsed(&self) -> Result<(String, Shares)> {
        Ok((self.ticker()?, self.form.shares(SHARES)?))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::db::NewLot;
    use crate::money::Cents;
    use crate::tui::test_support::{ctrl, day, fixture_db, key, shift, today};

    fn type_into(p: &mut PlanForm, db: &Db, text: &str) {
        for c in text.chars() {
            p.on_key(key(KeyCode::Char(c)), db);
        }
    }

    /// A plan form with `ticker` typed, focused on the target.
    fn on_ticker(db: &Db, ticker: &str) -> PlanForm {
        let mut p = PlanForm::new(db, today());
        p.on_key(shift(KeyCode::BackTab), db);
        type_into(&mut p, db, ticker);
        p.on_key(key(KeyCode::Tab), db);
        p
    }

    #[test]
    fn a_blank_ticker_chooses_the_best_fund_and_fills_its_shares() {
        let db = fixture_db();
        let mut p = PlanForm::new(&db, today());
        type_into(&mut p, &db, "620");
        assert_eq!(p.form.text(SHARES), "13.000");
        let notes = p.notes();
        assert_eq!(notes[0], "Best: TDF45");
        let all = notes.join("\n");
        assert!(all.contains("2 lots"), "{all}");
        assert!(all.contains("USM has no price"), "{all}");
        assert_eq!(
            p.parsed().unwrap(),
            ("TDF45".to_string(), Shares::whole(13))
        );
    }

    #[test]
    fn a_named_best_fund_shows_its_name() {
        let db = fixture_db();
        db.set_fund_name("TDF45", "Target date 2045").unwrap();
        let mut p = PlanForm::new(&db, today());
        type_into(&mut p, &db, "620");
        assert_eq!(p.notes()[0], "Best: TDF45 (Target date 2045)");
    }

    #[test]
    fn a_target_no_one_fund_covers_says_so_and_cannot_be_saved() {
        let db = fixture_db();
        let mut p = PlanForm::new(&db, today());
        type_into(&mut p, &db, "2000");
        let all = p.notes().join("\n");
        assert!(
            all.contains("No one fund covers $2,000.00; TDF45 comes closest at $1,000.00"),
            "{all}"
        );
        assert_eq!(p.form.text(SHARES), "");
        assert!(p.parsed().is_err());
    }

    #[test]
    fn a_blank_ticker_with_an_unreadable_target_blames_the_target() {
        let db = fixture_db();
        let mut p = PlanForm::new(&db, today());
        type_into(&mut p, &db, "6x0");
        let err = format!("{:#}", p.parsed().unwrap_err());
        assert!(err.starts_with("Target $"), "{err}");
        assert_eq!(p.notes(), [err]);
    }

    #[test]
    fn a_blank_ticker_with_no_target_asks_for_the_target() {
        let db = fixture_db();
        let p = PlanForm::new(&db, today());
        let err = format!("{:#}", p.parsed().unwrap_err());
        assert!(err.starts_with("Target $"), "{err}");
        assert!(p.notes().is_empty(), "{:?}", p.notes());
    }

    #[test]
    fn typing_a_ticker_after_a_best_choice_drops_the_best_note() {
        let db = fixture_db();
        let mut p = PlanForm::new(&db, today());
        type_into(&mut p, &db, "620");
        p.on_key(shift(KeyCode::BackTab), &db);
        type_into(&mut p, &db, "TDF45");
        assert!(
            !p.notes().iter().any(|n| n.starts_with("Best:")),
            "{:?}",
            p.notes()
        );
        assert_eq!(p.form.text(SHARES), "13.000");
    }

    #[test]
    fn clearing_the_ticker_again_resumes_choosing_the_fund() {
        let db = fixture_db();
        let mut p = on_ticker(&db, "TDF45");
        type_into(&mut p, &db, "620");
        p.on_key(shift(KeyCode::BackTab), &db);
        p.on_key(ctrl('u'), &db);
        assert_eq!(p.notes()[0], "Best: TDF45");
        assert_eq!(p.form.text(SHARES), "13.000");
    }

    #[test]
    fn typing_a_target_fills_the_whole_shares_that_reach_it() {
        let db = fixture_db();
        let mut p = on_ticker(&db, "TDF45");
        type_into(&mut p, &db, "620");
        assert_eq!(p.form.text(SHARES), "13.000");
        let notes = p.notes().join("\n");
        assert!(notes.contains("2 lots"), "{notes}");
        assert!(notes.contains("gain ~"), "{notes}");
        assert!(notes.contains("%)"), "{notes}");
    }

    #[test]
    fn a_typed_ticker_whose_last_part_share_reaches_the_target_is_not_short() {
        let db = fixture_db();
        db.insert_lot(&NewLot {
            ticker: "TDF35".into(),
            bought: day(2020, 1, 10),
            shares: Shares(8_500),
            price: Cents(2_000),
        })
        .unwrap();
        db.set_price("TDF35", today(), Cents(5_000)).unwrap();
        let mut p = on_ticker(&db, "TDF35");
        type_into(&mut p, &db, "420");
        assert_eq!(p.form.text(SHARES), "8.500");
        let notes = p.notes().join("\n");
        assert!(!notes.contains("short"), "{notes}");
        type_into(&mut p, &db, "0");
        assert_eq!(p.form.text(SHARES), "84.000");
        let notes = p.notes().join("\n");
        assert!(notes.contains("75.500 shares short"), "{notes}");
    }

    #[test]
    fn shares_typed_with_no_ticker_or_target_ask_for_the_ticker() {
        let db = fixture_db();
        let mut p = PlanForm::new(&db, today());
        p.on_key(key(KeyCode::Tab), &db);
        type_into(&mut p, &db, "5");
        let err = format!("{:#}", p.parsed().unwrap_err());
        assert!(err.starts_with("Ticker"), "{err}");
        assert_eq!(p.notes(), [err]);
    }

    #[test]
    fn a_plan_on_one_lot_says_lot() {
        let db = fixture_db();
        let mut p = on_ticker(&db, "TDF45");
        type_into(&mut p, &db, "100");
        let notes = p.notes().join("\n");
        assert!(notes.starts_with("1 lot ·"), "{notes}");
    }

    #[test]
    fn shares_typed_by_hand_are_previewed_as_typed() {
        let db = fixture_db();
        let mut p = on_ticker(&db, "TDF45");
        p.on_key(key(KeyCode::Tab), &db);
        type_into(&mut p, &db, "25");
        let notes = p.notes().join("\n");
        assert!(notes.contains("5.000 shares short"), "{notes}");
    }

    #[test]
    fn a_named_funds_name_is_the_first_note_with_or_without_a_price() {
        let db = fixture_db();
        db.set_fund_name("TDF45", "Target date 2045").unwrap();
        db.set_fund_name("USM", "US total market").unwrap();
        let priced = on_ticker(&db, "TDF45");
        assert_eq!(priced.notes()[0], "Target date 2045");
        let mut p = PlanForm::new(&db, today());
        p.on_key(shift(KeyCode::BackTab), &db);
        type_into(&mut p, &db, "usm");
        assert_eq!(p.notes()[0], "US total market");
    }

    #[test]
    fn an_unnamed_fund_adds_no_note() {
        let db = fixture_db();
        assert!(on_ticker(&db, "TDF45").notes().is_empty());
    }

    #[test]
    fn a_ticker_with_no_price_previews_how_to_set_one() {
        let db = fixture_db();
        let mut p = on_ticker(&db, "USM");
        p.on_key(key(KeyCode::Tab), &db);
        type_into(&mut p, &db, "1");
        assert!(p.notes().join("\n").contains("e on the Funds screen"));
    }

    #[test]
    fn clearing_the_target_clears_the_shares_it_had_filled() {
        let db = fixture_db();
        let mut p = on_ticker(&db, "TDF45");
        type_into(&mut p, &db, "620");
        p.on_key(ctrl('u'), &db);
        assert_eq!(p.form.text(SHARES), "");
        assert!(p.notes().is_empty());
    }

    #[test]
    fn switching_to_a_ticker_with_no_price_clears_the_shares_it_had_filled() {
        let db = fixture_db();
        let mut p = on_ticker(&db, "TDF45");
        type_into(&mut p, &db, "620");
        p.on_key(shift(KeyCode::BackTab), &db);
        p.on_key(ctrl('u'), &db);
        type_into(&mut p, &db, "USM");
        assert_eq!(p.form.text(SHARES), "");
    }
}
