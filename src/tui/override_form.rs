//! The override: every long-term lot a donation could draw on, and the shares
//! to take from each, typed by hand.

use super::cursor::{Cursor, Scroll, Viewport, scroll_key};
use super::form::Outcome;
use super::text::{Edit, TextBuffer, edit_key, is_bare};
use super::{centered, viewport};
use crate::calc::select::{Candidate, Pick};
use crate::calc::term::is_long_term;
use crate::db::{Db, Donation};
use crate::donate;
use crate::id::DonationId;
use crate::shares::Shares;
use anyhow::{Context, Result, ensure};
use jluszcz_finance_utils::impl_scroll;
use ratatui::Frame;
use ratatui::crossterm::event::{KeyCode, KeyEvent};
use ratatui::layout::Rect;
use ratatui::style::{Color, Style};
use ratatui::text::Line;
use ratatui::widgets::{Block, Clear, Paragraph};

pub(super) struct Row {
    pub(super) candidate: Candidate,
    pub(super) long_term: bool,
    pub(super) losing: bool,
    pub(super) text: TextBuffer,
    pub(super) manual: bool,
}

pub(super) struct OverrideForm {
    pub(super) donation: Donation,
    pub(super) rows: Vec<Row>,
    cursor: Cursor,
    /// Whether the selected row is as it was when the selection reached it:
    /// a character typed then replaces its shares instead of appending.
    fresh: bool,
}

impl_scroll!(OverrideForm, rows);

impl OverrideForm {
    /// Every lot of the ticker that is long-term on the donation's date, with
    /// shares to spare, in the order the selection would take them. Donating a
    /// short-term lot deducts only its basis, so one is listed only when the
    /// donation already draws on it, to be seen and cleared.
    pub(super) fn open(db: &Db, id: DonationId) -> Result<OverrideForm> {
        let donation = db.donation(id)?;
        let price = if donation.is_plan() {
            Some(donate::current_price(db, &donation.ticker)?)
        } else {
            None
        };
        let valuation = donation
            .valuation(price)
            .context("a donation with no valuation")?;
        let allocations = db.allocations(id)?;
        let mut candidates = db.candidates(&donation.ticker, Some(id))?;
        candidates.retain(|c| {
            is_long_term(c.bought, donation.date)
                || (c.bought <= donation.date && allocations.iter().any(|a| a.lot == c.lot))
        });
        candidates.sort_by_key(|c| (c.price, c.bought, c.lot));
        for a in &allocations {
            ensure!(
                candidates.iter().any(|c| c.lot == a.lot),
                "the donation draws on a lot this screen cannot list"
            );
        }
        let rows = candidates
            .into_iter()
            .map(|c| {
                let a = allocations.iter().find(|a| a.lot == c.lot);
                Row {
                    long_term: is_long_term(c.bought, donation.date),
                    losing: !valuation.gains_over(c.price),
                    text: a.map_or_else(TextBuffer::default, |a| {
                        TextBuffer::from(a.shares.to_string())
                    }),
                    manual: a.is_some_and(|a| a.manual),
                    candidate: c,
                }
            })
            .collect();
        Ok(OverrideForm {
            donation,
            rows,
            cursor: Cursor::new(),
            fresh: true,
        })
    }

    pub(super) fn on_key(&mut self, key: KeyEvent, db: &Db) -> Result<Outcome> {
        match key.code {
            KeyCode::Esc => return Ok(Outcome::Cancel),
            KeyCode::Enter => return Ok(Outcome::Submit),
            code if scroll_key(self, code) => self.fresh = true,
            KeyCode::Char('A') if is_bare(key) => {
                self.automatic(db)?;
                self.fresh = true;
            }
            _ => {
                let selected = self.selected_index();
                if let Some(row) = self.rows.get_mut(selected) {
                    match key.code {
                        KeyCode::Left if is_bare(key) => {
                            row.text.step(-1);
                            self.fresh = false;
                        }
                        KeyCode::Right if is_bare(key) => {
                            row.text.step(1);
                            self.fresh = false;
                        }
                        _ => {
                            if self.fresh && matches!(key.code, KeyCode::Char(_)) && is_bare(key) {
                                row.text.clear();
                            }
                            // A key the buffer ignores leaves the row as it
                            // was, so the next character still replaces it.
                            match edit_key(&mut row.text, key) {
                                Edit::Changed => {
                                    row.manual = true;
                                    self.fresh = false;
                                }
                                Edit::Moved => self.fresh = false,
                                Edit::Ignored => {}
                            }
                        }
                    }
                }
            }
        }
        Ok(Outcome::Continue)
    }

    fn automatic(&mut self, db: &Db) -> Result<()> {
        let selection = donate::automatic(db, self.donation.id)?;
        for row in &mut self.rows {
            let pick = selection.picks.iter().find(|p| p.lot == row.candidate.lot);
            row.text = pick.map_or_else(TextBuffer::default, |p| {
                TextBuffer::from(p.shares.to_string())
            });
            row.manual = false;
        }
        Ok(())
    }

    /// The rows with shares typed, as picks; blank and zero rows take nothing.
    pub(super) fn picks(&self) -> Result<Vec<Pick>> {
        let mut picks = Vec::new();
        for r in &self.rows {
            if r.text.value().trim().is_empty() {
                continue;
            }
            let shares: Shares = r
                .text
                .value()
                .parse()
                .with_context(|| format!("the lot bought {}", r.candidate.bought))?;
            ensure!(
                shares <= r.candidate.available,
                "the lot bought {} has {} shares available",
                r.candidate.bought,
                r.candidate.available
            );
            if shares > Shares::ZERO {
                picks.push(Pick {
                    lot: r.candidate.lot,
                    shares,
                    manual: r.manual,
                });
            }
        }
        Ok(picks)
    }

    pub(super) fn allocated(&self) -> Result<Shares> {
        Ok(self.picks()?.iter().map(|p| p.shares).sum())
    }
}

/// Returns the [`Viewport`] it drew, which `App` records on the form.
pub(super) fn render(frame: &mut Frame, area: Rect, o: &OverrideForm) -> Viewport {
    let what = if o.donation.is_plan() {
        "plan"
    } else {
        "donation"
    };
    let title = format!(" Lots for the {what} of {} ", o.donation.date);
    let mut lines = vec![Line::from(format!(
        "  {:<10} {:>9} {:>10}  {:<7} {}",
        "Bought", "Free", "Price", "Term", "Take"
    ))];
    // Header, blank, and the total stay pinned; the border takes two more.
    let room = usize::from(area.height).saturating_sub(5).max(1);
    let selected = o.selected_index();
    let viewport = viewport(o, o.rows.len(), room);
    let offset = viewport.offset;
    lines.extend(
        o.rows
            .iter()
            .enumerate()
            .skip(offset)
            .take(room)
            .map(|(i, r)| {
                let marker = if i == selected { "›" } else { " " };
                let term = match (r.long_term, r.losing) {
                    (true, false) => "LT",
                    (true, true) => "LT loss",
                    (false, false) => "ST",
                    (false, true) => "ST loss",
                };
                let style = if r.long_term && !r.losing {
                    Style::new()
                } else {
                    Style::new().fg(Color::Red)
                };
                Line::styled(
                    format!(
                        "{marker} {} {:>9} {:>10}  {term:<7} {}",
                        r.candidate.bought,
                        r.candidate.available.to_string(),
                        r.candidate.price.usd(),
                        r.text.value()
                    ),
                    style,
                )
            }),
    );
    lines.push(Line::default());
    lines.push(Line::from(match o.allocated() {
        Ok(a) => format!("Taking {a} of {} shares", o.donation.shares),
        Err(e) => format!("{e:#}"),
    }));
    let width = lines
        .iter()
        .map(Line::width)
        .max()
        .unwrap_or(0)
        .max(title.chars().count()) as u16
        + 6;
    let popup = centered(area, width, lines.len() as u16 + 2);
    frame.render_widget(Clear, popup);
    frame.render_widget(
        Paragraph::new(lines).block(Block::bordered().title(title)),
        popup,
    );
    if let Some(r) = o.rows.get(selected) {
        // Marker, date, two right-aligned columns, the term, and the gaps between.
        let x = popup.x + 1 + (2 + 10 + 1 + 9 + 1 + 8 + 2 + 7 + 1 + r.text.caret()) as u16;
        frame.set_cursor_position((
            x.min(popup.right().saturating_sub(2)),
            popup.y + 2 + (selected - offset) as u16,
        ));
    }
    viewport
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::db::{DonationInput, NewLot};
    use crate::id::LotId;
    use crate::money::Cents;
    use crate::tui::test_support::{day, draw, draw_buffer, fixture_db, key, today};
    use jluszcz_finance_utils::tui::testing::buffer_text;

    fn plan(db: &Db, shares: i64) -> DonationId {
        crate::donate::save_plan(db, "TDF45", Shares::whole(shares), today()).unwrap()
    }

    fn type_into(o: &mut OverrideForm, db: &Db, text: &str) {
        for c in text.chars() {
            o.on_key(key(KeyCode::Char(c)), db).unwrap();
        }
    }

    #[test]
    fn the_override_lists_each_lot_with_this_donations_shares_filled_in() {
        let db = fixture_db();
        let id = plan(&db, 12);
        let o = OverrideForm::open(&db, id).unwrap();
        let typed: Vec<&str> = o.rows.iter().map(|r| r.text.value()).collect();
        assert_eq!(typed, ["10.000", "2.000"]);
        assert_eq!(o.allocated().unwrap(), Shares::whole(12));
    }

    #[test]
    fn typing_into_a_row_makes_it_manual() {
        let db = fixture_db();
        let id = plan(&db, 12);
        let mut o = OverrideForm::open(&db, id).unwrap();
        o.on_key(key(KeyCode::Down), &db).unwrap();
        o.rows[1].text.clear();
        type_into(&mut o, &db, "1");
        let picks = o.picks().unwrap();
        assert!(
            picks
                .iter()
                .any(|p| p.shares == Shares::whole(1) && p.manual)
        );
        assert!(
            picks
                .iter()
                .any(|p| p.shares == Shares::whole(10) && !p.manual)
        );
    }

    #[test]
    fn the_first_digit_typed_on_a_row_replaces_its_shares() {
        let db = fixture_db();
        let id = plan(&db, 12);
        let mut o = OverrideForm::open(&db, id).unwrap();
        o.on_key(key(KeyCode::Down), &db).unwrap();
        type_into(&mut o, &db, "5");
        assert_eq!(o.rows[1].text.value(), "5");
        type_into(&mut o, &db, "1");
        assert_eq!(o.rows[1].text.value(), "51");
    }

    #[test]
    fn the_first_digit_typed_after_opening_replaces_the_first_rows_shares() {
        let db = fixture_db();
        let id = plan(&db, 12);
        let mut o = OverrideForm::open(&db, id).unwrap();
        type_into(&mut o, &db, "7");
        assert_eq!(o.rows[0].text.value(), "7");
    }

    #[test]
    fn a_key_the_buffer_ignores_does_not_stop_the_next_digit_replacing_the_shares() {
        let db = fixture_db();
        let id = plan(&db, 12);
        let mut o = OverrideForm::open(&db, id).unwrap();
        o.on_key(key(KeyCode::Tab), &db).unwrap();
        o.on_key(key(KeyCode::F(2)), &db).unwrap();
        type_into(&mut o, &db, "5");
        assert_eq!(o.rows[0].text.value(), "5");
    }

    #[test]
    fn backspace_on_a_fresh_row_edits_its_shares_rather_than_replacing_them() {
        let db = fixture_db();
        let id = plan(&db, 12);
        let mut o = OverrideForm::open(&db, id).unwrap();
        o.on_key(key(KeyCode::Backspace), &db).unwrap();
        type_into(&mut o, &db, "5");
        assert_eq!(o.rows[0].text.value(), "10.005");
    }

    #[test]
    fn home_and_end_select_the_first_and_last_lots() {
        let db = fixture_db();
        let id = plan(&db, 12);
        let mut o = OverrideForm::open(&db, id).unwrap();
        o.on_key(key(KeyCode::End), &db).unwrap();
        assert_eq!(o.selected_index(), 1);
        o.on_key(key(KeyCode::Home), &db).unwrap();
        assert_eq!(o.selected_index(), 0);
    }

    #[test]
    fn more_than_a_lot_has_available_is_refused() {
        let db = fixture_db();
        let id = plan(&db, 12);
        let mut o = OverrideForm::open(&db, id).unwrap();
        o.rows[0].text.set("11");
        assert!(o.picks().unwrap_err().to_string().contains("available"));
    }

    #[test]
    fn capital_a_restores_the_automatic_choice() {
        let db = fixture_db();
        let id = plan(&db, 12);
        let mut o = OverrideForm::open(&db, id).unwrap();
        o.rows[0].text.set("3");
        o.rows[0].manual = true;
        o.on_key(key(KeyCode::Char('A')), &db).unwrap();
        assert_eq!(o.rows[0].text.value(), "10.000");
        assert!(!o.rows[0].manual);
    }

    fn many_lots_db(count: u32) -> Db {
        let db = fixture_db();
        for n in 0..count {
            db.insert_lot(&NewLot {
                ticker: "TDF45".into(),
                bought: day(2022, 1, 1) + chrono::Days::new(u64::from(n) * 5),
                shares: Shares::whole(1),
                price: Cents(1_600 + i64::from(n)),
            })
            .unwrap();
        }
        db
    }

    #[test]
    fn many_lots_scroll_with_the_selection_and_keep_the_total_in_view() {
        let db = many_lots_db(30);
        let id = plan(&db, 12);
        let mut o = OverrideForm::open(&db, id).unwrap();
        for _ in 0..o.rows.len() {
            o.on_key(key(KeyCode::Down), &db).unwrap();
        }
        let area = Rect::new(0, 0, 120, 23);
        let text = draw(120, 24, |f| {
            render(f, area, &o);
        });
        assert!(text.contains("›"), "{text}");
        assert!(text.contains("Taking"), "{text}");
        assert!(text.contains("Bought"), "{text}");
        let last = o.rows.last().unwrap().candidate.bought.to_string();
        assert!(text.contains(&last), "{text}");
    }

    #[test]
    fn a_lot_this_donation_takes_whole_still_counts_its_shares_as_free() {
        let db = fixture_db();
        let id = plan(&db, 10);
        let o = OverrideForm::open(&db, id).unwrap();
        assert_eq!(o.rows[0].candidate.available, Shares::whole(10));
        assert_eq!(o.rows[0].text.value(), "10.000");
    }

    #[test]
    fn a_lot_bought_after_the_donation_date_is_not_listed() {
        let db = fixture_db();
        let id = plan(&db, 12);
        db.insert_lot(&NewLot {
            ticker: "TDF45".into(),
            bought: day(2026, 7, 1),
            shares: Shares::whole(5),
            price: Cents(1_000),
        })
        .unwrap();
        let o = OverrideForm::open(&db, id).unwrap();
        assert_eq!(o.rows.len(), 2);
    }

    #[test]
    fn a_row_edited_back_to_blank_or_zero_takes_nothing() {
        let db = fixture_db();
        let id = plan(&db, 12);
        let mut o = OverrideForm::open(&db, id).unwrap();
        o.rows[0].text.set("");
        o.rows[1].text.set("0");
        assert!(o.picks().unwrap().is_empty());
    }

    /// A 12-share plan for TDF45, and a short-term lot of it bought at `price`.
    fn plan_with_short_term_lot(db: &Db, price: Cents) -> (DonationId, LotId) {
        let lot = db
            .insert_lot(&NewLot {
                ticker: "TDF45".into(),
                bought: day(2026, 1, 5),
                shares: Shares::whole(5),
                price,
            })
            .unwrap();
        (plan(db, 12), lot)
    }

    fn draw_on(db: &Db, id: DonationId, lot: LotId) {
        let input = DonationInput::of(&db.donation(id).unwrap());
        let pick = Pick {
            lot,
            shares: Shares::whole(1),
            manual: true,
        };
        db.write_donation(Some(id), &input, &[pick]).unwrap();
    }

    #[test]
    fn a_short_term_lot_is_not_listed() {
        let db = fixture_db();
        let (id, lot) = plan_with_short_term_lot(&db, Cents(1_000));
        let o = OverrideForm::open(&db, id).unwrap();
        assert_eq!(o.rows.len(), 2);
        assert!(o.rows.iter().all(|r| r.candidate.lot != lot));
    }

    #[test]
    fn a_short_term_lot_the_donation_already_draws_on_is_still_listed() {
        let db = fixture_db();
        let (id, lot) = plan_with_short_term_lot(&db, Cents(1_000));
        draw_on(&db, id, lot);
        let o = OverrideForm::open(&db, id).unwrap();
        let row = o.rows.iter().find(|r| r.candidate.lot == lot).unwrap();
        assert!(!row.long_term);
        assert_eq!(row.text.value(), "1.000");
    }

    #[test]
    fn short_term_and_losing_rows_are_labelled_and_drawn_red() {
        let db = fixture_db();
        let (id, lot) = plan_with_short_term_lot(&db, Cents(6_000));
        draw_on(&db, id, lot);
        let o = OverrideForm::open(&db, id).unwrap();
        let area = Rect::new(0, 0, 120, 23);
        let buffer = draw_buffer(120, 24, |f| {
            render(f, area, &o);
        });
        let text = buffer_text(&buffer);
        assert!(text.contains("ST loss"), "{text}");
        let y = (0..24)
            .find(|&y| {
                (0..120)
                    .map(|x| buffer[(x, y)].symbol().to_string())
                    .collect::<String>()
                    .contains("ST loss")
            })
            .unwrap();
        let x = (0..120).find(|&x| buffer[(x, y)].symbol() == "S").unwrap();
        assert_eq!(buffer[(x, y)].fg, Color::Red);
    }

    #[test]
    fn a_total_over_a_lots_availability_says_so_instead_of_not_parsing() {
        let db = fixture_db();
        let id = plan(&db, 12);
        let mut o = OverrideForm::open(&db, id).unwrap();
        o.rows[0].text.set("11");
        let area = Rect::new(0, 0, 120, 23);
        let text = draw(120, 24, |f| {
            render(f, area, &o);
        });
        assert!(text.contains("available"), "{text}");
        assert!(!text.contains("does not parse"), "{text}");
    }
}
