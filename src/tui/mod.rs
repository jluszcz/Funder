//! The terminal UI. `ratatui` is named only under here.

mod app;
mod donations;
mod form;
mod funds;
mod help;
mod lots;
mod override_form;
mod plan_form;
mod table;
mod text;

#[cfg(test)]
mod test_support;

use crate::db::Db;
use crate::money::Cents;
use anyhow::Result;
use app::App;
use chrono::NaiveDate;
use color::{NEGATIVE, POSITIVE};
use cursor::Viewport;
pub(super) use jluszcz_finance_utils::tui::centered;
use jluszcz_finance_utils::tui::{color, cursor, search};
use ratatui::style::Style;
use ratatui::text::{Line, Span};

/// `text` in the color of `gain`'s sign; plain when there is no gain either way.
fn signed(text: String, gain: Option<Cents>) -> Span<'static> {
    match gain.map(|g| g.0.signum()) {
        Some(1) => Span::styled(text, Style::new().fg(POSITIVE)),
        Some(-1) => Span::styled(text, Style::new().fg(NEGATIVE)),
        _ => Span::raw(text),
    }
}

/// Runs the screens until the user quits.
pub fn run(db: Db, today: NaiveDate) -> Result<()> {
    jluszcz_finance_utils::tui::app::run(App::new(db, today)?)?;
    Ok(())
}

/// The table rows `viewport` shows, the selected one reversed.
fn visible_rows(
    rows: impl IntoIterator<Item = Line<'static>>,
    viewport: Viewport,
    selected: usize,
) -> impl Iterator<Item = Line<'static>> {
    use ratatui::style::Modifier;
    rows.into_iter()
        .enumerate()
        .skip(viewport.offset)
        .take(viewport.height)
        .map(move |(i, line)| {
            if i == selected {
                line.patch_style(Style::new().add_modifier(Modifier::REVERSED))
            } else {
                line
            }
        })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_gain_is_green_a_loss_red_and_neither_plain() {
        assert_eq!(signed("+".into(), Some(Cents(1))).style.fg, Some(POSITIVE));
        assert_eq!(signed("-".into(), Some(Cents(-1))).style.fg, Some(NEGATIVE));
        assert_eq!(signed("0".into(), Some(Cents::ZERO)).style.fg, None);
        assert_eq!(signed("—".into(), None).style.fg, None);
    }
}
