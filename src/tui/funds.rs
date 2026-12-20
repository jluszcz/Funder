//! The Funds screen: each ticker held, its name, its price, and its undonated shares
//! valued at that price.

use super::cursor::{Cursor, Scroll, Viewport};
use super::lots::{dollars, percent};
use super::table::{self, Column};
use super::{signed, viewport, visible_rows};
use crate::summary::TickerSummary;
use jluszcz_finance_utils::impl_scroll;
use ratatui::Frame;
use ratatui::layout::Rect;
use ratatui::style::{Modifier, Style};
use ratatui::text::Span;
use ratatui::widgets::Paragraph;

#[derive(Debug, Default)]
pub(super) struct FundsView {
    pub(super) cursor: Cursor,
    pub(super) rows: Vec<TickerSummary>,
}

impl_scroll!(FundsView, rows);

impl FundsView {
    /// Take a fresh read of the funds, keeping the selection on its ticker:
    /// a lot of a new ticker sorts in among them.
    pub(super) fn load(&mut self, rows: Vec<TickerSummary>) {
        let selected = self.selected().map(|t| t.ticker.clone());
        self.rows = rows;
        self.cursor.clamp(self.rows.len());
        if let Some(i) = selected.and_then(|s| self.rows.iter().position(|t| t.ticker == s)) {
            self.cursor.select(i);
        }
    }

    pub(super) fn selected(&self) -> Option<&TickerSummary> {
        self.rows.get(self.cursor.index())
    }
}

const COLUMNS: [Column; 9] = [
    Column::left("Ticker"),
    Column::shrinking("Name"),
    Column::right("Price"),
    Column::left("As of"),
    Column::right("Left"),
    Column::right("Basis"),
    Column::right("Value"),
    Column::right("Gain"),
    Column::right("Gain %"),
];

/// The columns given up, in turn, when a row will not fit: the gain's percent,
/// since the gain itself stays, then the price's date, and the fund's name only
/// when the figures would otherwise be cut off.
const GIVEN_UP: [&str; 3] = ["Gain %", "As of", "Name"];

fn cells(t: &TickerSummary) -> Vec<Span<'static>> {
    vec![
        t.ticker.clone().into(),
        t.name.clone().unwrap_or_default().into(),
        t.price
            .as_ref()
            .map_or_else(|| "—".to_string(), |p| p.price.usd())
            .into(),
        t.price
            .as_ref()
            .map_or_else(|| "none yet".to_string(), |p| p.date.to_string())
            .into(),
        t.left.to_string().into(),
        t.basis.usd_whole().into(),
        dollars(t.value).into(),
        signed(dollars(t.gain), t.gain),
        signed(percent(t.gain, t.basis), t.gain),
    ]
}

/// Returns the [`Viewport`] it drew, which `App` records on the view.
pub(super) fn render(frame: &mut Frame, area: Rect, view: &FundsView) -> Viewport {
    let rows = &view.rows;
    if rows.is_empty() {
        frame.render_widget(Paragraph::new("No funds yet: a lot adds one"), area);
        return Viewport::of_height(usize::from(area.height));
    }
    let width = usize::from(area.width);
    let cells = rows.iter().map(cells).collect();
    let mut table = table::fitted(&COLUMNS, cells, &GIVEN_UP, width).into_iter();
    let room = usize::from(area.height).saturating_sub(1).max(1);
    let viewport = viewport(view, rows.len(), room);
    let mut lines = vec![
        table
            .next()
            .unwrap_or_default()
            .style(Style::new().add_modifier(Modifier::BOLD)),
    ];
    lines.extend(visible_rows(table, viewport, view.selected_index()));
    frame.render_widget(Paragraph::new(lines), area);
    viewport
}

#[cfg(test)]
mod tests {
    use crate::db::NewLot;
    use crate::money::Cents;
    use crate::shares::Shares;
    use crate::tui::app::{App, FUND_NAME, Modal};
    use crate::tui::lots::tests::app_with_large_figures;
    use crate::tui::test_support::{app, ctrl, day, fixture_db, press, screen, today, type_text};
    use jluszcz_finance_utils::tui::app::App as _;
    use ratatui::crossterm::event::KeyCode;

    #[test]
    fn each_fund_shows_its_price_date_and_what_is_left_at_that_price() {
        let mut app = app();
        press(&mut app, KeyCode::Char('3'));
        let text = screen(&mut app, 120, 20);
        let line = text.lines().find(|l| l.contains("TDF45")).unwrap();
        for cell in [
            "$50.00",
            "2026-06-01",
            "20.000",
            "$350",
            "$1,000",
            "$650",
            "185.7%",
        ] {
            assert!(line.contains(cell), "{cell} missing from {line:?}");
        }
    }

    #[test]
    fn at_a_hundred_and_twenty_columns_large_figures_stay_whole() {
        let mut app = app_with_large_figures();
        press(&mut app, KeyCode::Char('3'));
        let text = screen(&mut app, 120, 20);
        let line = text.lines().find(|l| l.contains("TDF45")).unwrap();
        for cell in ["$3,000.00", "1020.000", "$1,200,350", "$1,859,650"] {
            assert!(line.contains(cell), "{cell} missing from {line:?}");
        }
    }

    #[test]
    fn at_a_hundred_and_twenty_columns_a_long_name_shrinks_and_large_figures_stay_whole() {
        let app = app_with_large_figures();
        let name = "x".repeat(crate::fund::MAX_NAME);
        app.db.set_fund_name("TDF45", &name).unwrap();
        let mut app = App::new(app.db, today()).unwrap();
        press(&mut app, KeyCode::Char('3'));
        let text = screen(&mut app, 120, 20);
        let line = text.lines().find(|l| l.contains("TDF45")).unwrap();
        for cell in ["x…", "$3,000.00", "1020.000", "$1,200,350", "$1,859,650"] {
            assert!(line.contains(cell), "{cell} missing from {line:?}");
        }
    }

    /// TDF45's row, with the fund named, on a screen `width` wide.
    fn named_row(app: App, width: u16) -> String {
        app.db.set_fund_name("TDF45", "Target date 2045").unwrap();
        let mut app = App::new(app.db, today()).unwrap();
        press(&mut app, KeyCode::Char('3'));
        let text = screen(&mut app, width, 20);
        let line = text.lines().find(|l| l.contains("TDF45")).unwrap();
        line.to_string()
    }

    #[test]
    fn at_eighty_columns_a_named_fund_keeps_its_name_and_its_whole_gain() {
        let db = fixture_db();
        db.insert_lot(&NewLot {
            ticker: "TDF45".into(),
            bought: day(2020, 6, 1),
            shares: Shares::whole(400),
            price: Cents(6_000),
        })
        .unwrap();
        db.set_price("TDF45", today(), Cents(15_000)).unwrap();
        let line = named_row(App::new(db, today()).unwrap(), 80);
        assert!(line.contains("Target date 2045"), "{line}");
        assert!(line.ends_with("$38,650│"), "{line}");
    }

    #[test]
    fn a_funds_name_is_given_up_before_a_figure_is_cut_off() {
        let line = named_row(app_with_large_figures(), 80);
        assert!(!line.contains("Target"), "{line}");
        assert!(line.ends_with("$1,859,650│"), "{line}");
    }

    #[test]
    fn a_fund_with_no_price_says_it_has_none_yet() {
        let mut app = app();
        press(&mut app, KeyCode::Char('3'));
        let text = screen(&mut app, 120, 20);
        let line = text.lines().find(|l| l.contains("USM")).unwrap();
        assert!(line.contains("none yet") && line.contains('—'), "{line}");
    }

    /// The Funds screen with the form open on TDF45, its name focused.
    fn naming(mut app: App) -> App {
        press(&mut app, KeyCode::Char('3'));
        press(&mut app, KeyCode::Char('e'));
        press(&mut app, KeyCode::Tab);
        app
    }

    fn app_with_a_name() -> App {
        let db = fixture_db();
        db.set_fund_name("TDF45", "Target date 2045").unwrap();
        App::new(db, today()).unwrap()
    }

    #[test]
    fn naming_a_fund_shows_its_name_everywhere_and_keeps_it_selected() {
        let mut app = naming(app());
        type_text(&mut app, "Target date 2045");
        press(&mut app, KeyCode::Enter);
        assert!(app.modal.is_none());
        let fund = app.funds_view.selected().unwrap();
        assert_eq!(fund.ticker, "TDF45");
        assert_eq!(fund.name.as_deref(), Some("Target date 2045"));
        let lot = &app.lots_view.rows[0];
        assert_eq!(lot.name.as_deref(), Some("Target date 2045"));
    }

    #[test]
    fn a_blank_name_clears_the_one_the_form_opened_with() {
        let mut app = naming(app_with_a_name());
        let Some(Modal::Fund { form, .. }) = &app.modal else {
            panic!("no fund form");
        };
        assert_eq!(form.text(FUND_NAME), "Target date 2045");
        app.on_key(ctrl('u'));
        press(&mut app, KeyCode::Enter);
        assert!(app.modal.is_none());
        assert_eq!(app.funds_view.rows[0].name, None);
    }

    #[test]
    fn a_name_too_long_keeps_the_form_open_with_its_text() {
        let mut app = naming(app());
        let long = "x".repeat(crate::fund::MAX_NAME + 1);
        type_text(&mut app, &long);
        press(&mut app, KeyCode::Enter);
        assert!(app.status.message().unwrap().error);
        let Some(Modal::Fund { form, .. }) = &app.modal else {
            panic!("the form closed");
        };
        assert_eq!(form.text(FUND_NAME), long);
    }

    #[test]
    fn escape_leaves_a_funds_name_as_it_was() {
        let mut app = naming(app_with_a_name());
        type_text(&mut app, " fund");
        press(&mut app, KeyCode::Esc);
        assert!(app.modal.is_none());
        let names = app.db.fund_names().unwrap();
        assert_eq!(names["TDF45"], "Target date 2045");
    }

    #[test]
    fn the_funds_footer_offers_the_edit_key() {
        let mut app = app();
        press(&mut app, KeyCode::Char('3'));
        let text = screen(&mut app, 120, 20);
        assert!(text.lines().last().unwrap().contains("e edit"), "{text}");
    }

    #[test]
    fn pricing_a_fund_opens_the_next_one_until_the_last() {
        let mut app = app();
        press(&mut app, KeyCode::Char('3'));
        press(&mut app, KeyCode::Char('e'));
        app.on_key(ctrl('u'));
        type_text(&mut app, "55");
        press(&mut app, KeyCode::Enter);
        let tdf = &app.funds_view.rows[0];
        assert_eq!(tdf.price.as_ref().unwrap().price, Cents(5_500));
        assert_eq!(app.funds_view.selected().unwrap().ticker, "USM");
        assert!(matches!(&app.modal, Some(Modal::Fund { ticker, .. }) if ticker == "USM"));
        let said = &app.status.message().unwrap().text;
        assert!(said.starts_with("TDF45 is"), "{said}");
        type_text(&mut app, "95");
        press(&mut app, KeyCode::Enter);
        assert!(app.modal.is_none());
        let usm = app.funds_view.selected().unwrap();
        assert_eq!(usm.ticker, "USM");
        assert_eq!(usm.price.as_ref().unwrap().date, today());
    }

    #[test]
    fn one_form_saves_both_the_price_and_the_name() {
        let mut app = app();
        press(&mut app, KeyCode::Char('3'));
        press(&mut app, KeyCode::Char('e'));
        app.on_key(ctrl('u'));
        type_text(&mut app, "55");
        press(&mut app, KeyCode::Tab);
        type_text(&mut app, "Target date 2045");
        press(&mut app, KeyCode::Enter);
        let tdf = &app.funds_view.rows[0];
        assert_eq!(tdf.price.as_ref().unwrap().price, Cents(5_500));
        assert_eq!(tdf.name.as_deref(), Some("Target date 2045"));
    }

    /// TDF45 priced on 2026-06-01, opened the next day.
    fn app_the_next_day() -> App {
        App::new(fixture_db(), day(2026, 6, 2)).unwrap()
    }

    #[test]
    fn a_new_name_alone_leaves_the_prices_date() {
        let mut app = naming(app_the_next_day());
        type_text(&mut app, "Target date 2045");
        press(&mut app, KeyCode::Enter);
        assert!(app.modal.is_none());
        let tdf = app.funds_view.selected().unwrap();
        assert_eq!(tdf.name.as_deref(), Some("Target date 2045"));
        assert_eq!(tdf.price.as_ref().unwrap().date, today());
    }

    #[test]
    fn saving_with_nothing_changed_confirms_the_price_as_todays() {
        let mut app = naming(app_the_next_day());
        press(&mut app, KeyCode::Enter);
        let price = app.funds_view.rows[0].price.as_ref().unwrap();
        assert_eq!((price.price, price.date), (Cents(5_000), day(2026, 6, 2)));
        assert_eq!(app.funds_view.selected().unwrap().ticker, "USM");
    }

    #[test]
    fn a_fund_with_no_price_can_be_named_without_one() {
        let mut app = app();
        press(&mut app, KeyCode::Char('3'));
        press(&mut app, KeyCode::Down);
        press(&mut app, KeyCode::Char('e'));
        press(&mut app, KeyCode::Tab);
        type_text(&mut app, "US total market");
        press(&mut app, KeyCode::Enter);
        assert!(app.modal.is_none());
        let usm = app.funds_view.selected().unwrap();
        assert_eq!(usm.name.as_deref(), Some("US total market"));
        assert!(usm.price.is_none());
    }

    #[test]
    fn a_price_that_does_not_parse_saves_neither_field() {
        let mut app = naming(app());
        type_text(&mut app, "Target date 2045");
        press(&mut app, KeyCode::BackTab);
        app.on_key(ctrl('u'));
        press(&mut app, KeyCode::Enter);
        assert!(app.status.message().unwrap().error);
        assert!(matches!(app.modal, Some(Modal::Fund { .. })));
        assert!(app.db.fund_names().unwrap().is_empty());
    }
}
