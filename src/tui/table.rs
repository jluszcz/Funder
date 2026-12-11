//! Text tables that fill the width they are given: every column as wide as
//! its widest cell, and the room left over shared among the gaps, so a wider
//! terminal spreads the columns rather than leaving the right side empty.
//! A cell is a [`Span`], so it carries its own color, as a gain does.

use ratatui::text::{Line, Span};

/// The least space between two columns.
const MIN_GAP: usize = 3;

/// The least a shrinking column is cut to, its `…` included.
const MIN_SHRUNK: usize = 12;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Align {
    Left,
    Right,
}

pub(super) struct Column {
    pub(super) header: &'static str,
    pub(super) align: Align,
    /// Whether its cells are cut to fit before any column is given up.
    shrinks: bool,
}

impl Column {
    pub(super) const fn left(header: &'static str) -> Column {
        Column {
            header,
            align: Align::Left,
            shrinks: false,
        }
    }

    pub(super) const fn right(header: &'static str) -> Column {
        Column {
            header,
            align: Align::Right,
            shrinks: false,
        }
    }

    /// A left-aligned column of free text, cut with `…` when the table is too
    /// wide and left out when no row has any.
    pub(super) const fn shrinking(header: &'static str) -> Column {
        Column {
            header,
            align: Align::Left,
            shrinks: true,
        }
    }
}

fn widths(columns: &[&Column], rows: &[Vec<Span<'static>>]) -> Vec<usize> {
    let mut widths: Vec<usize> = columns.iter().map(|c| c.header.chars().count()).collect();
    for row in rows {
        for (w, cell) in widths.iter_mut().zip(row) {
            *w = (*w).max(cell.width());
        }
    }
    widths
}

/// The width the table needs with the least gaps.
pub(super) fn natural_width(columns: &[&Column], rows: &[Vec<Span<'static>>]) -> usize {
    widths(columns, rows).iter().sum::<usize>() + columns.len().saturating_sub(1) * MIN_GAP
}

/// The header line, then one line per row, spread across `width`. While the
/// table is too wide, its shrinking column is cut if that is enough to fit it;
/// otherwise the columns headed `given_up` go, in turn.
pub(super) fn fitted(
    columns: &[Column],
    mut rows: Vec<Vec<Span<'static>>>,
    given_up: &[&str],
    width: usize,
) -> Vec<Line<'static>> {
    let mut columns: Vec<&Column> = columns.iter().collect();
    if let Some(i) = columns.iter().position(|c| c.shrinks)
        && rows.iter().all(|r| r[i].content.is_empty())
    {
        remove(&mut columns, &mut rows, i);
    }
    let mut given_up = given_up.iter();
    loop {
        let over = natural_width(&columns, &rows).saturating_sub(width);
        if over == 0 {
            break;
        }
        let shrinking = columns.iter().position(|c| c.shrinks);
        if let Some(i) = shrinking {
            let w = widths(&columns, &rows)[i];
            if w >= MIN_SHRUNK + over {
                cut(&mut rows, i, w - over);
                break;
            }
        }
        let Some(header) = given_up.next() else {
            if let Some(i) = shrinking {
                cut(&mut rows, i, MIN_SHRUNK);
            }
            break;
        };
        if let Some(i) = columns.iter().position(|c| c.header == *header) {
            remove(&mut columns, &mut rows, i);
        }
    }
    lines(&columns, &rows, width)
}

fn remove(columns: &mut Vec<&Column>, rows: &mut [Vec<Span<'static>>], i: usize) {
    columns.remove(i);
    for row in rows {
        row.remove(i);
    }
}

/// Cuts each of column `i`'s cells wider than `width` to fit it, ending in `…`.
fn cut(rows: &mut [Vec<Span<'static>>], i: usize, width: usize) {
    for row in rows {
        let cell = &mut row[i];
        if cell.width() <= width {
            continue;
        }
        let mut text = cell.content.to_string();
        while Span::raw(text.as_str()).width() >= width {
            text.pop();
        }
        cell.content = format!("{}…", text.trim_end()).into();
    }
}

/// The header line, then one line per row, spread across `width`.
pub(super) fn lines(
    columns: &[&Column],
    rows: &[Vec<Span<'static>>],
    width: usize,
) -> Vec<Line<'static>> {
    let widths = widths(columns, rows);
    let gaps = columns.len().saturating_sub(1);
    let extra = width.saturating_sub(natural_width(columns, rows));
    // The first `extra % gaps` gaps take one column more, so the last
    // column ends exactly at `width`.
    let gap = |i: usize| MIN_GAP + extra / gaps.max(1) + usize::from(i < extra % gaps.max(1));
    // Padding goes in spans of its own, so a cell's color stays on its text.
    let line = |cells: &[Span<'static>]| {
        let mut spans = Vec::new();
        let mut pad = 0;
        for (i, ((column, w), cell)) in columns.iter().zip(&widths).zip(cells).enumerate() {
            if i > 0 {
                pad += gap(i - 1);
            }
            let room = w - cell.width();
            match column.align {
                Align::Left => {
                    spans.push(Span::raw(" ".repeat(pad)));
                    spans.push(cell.clone());
                    pad = room;
                }
                Align::Right => {
                    spans.push(Span::raw(" ".repeat(pad + room)));
                    spans.push(cell.clone());
                    pad = 0;
                }
            }
        }
        spans.retain(|s| !s.content.is_empty());
        Line::from(spans)
    };
    let header: Vec<Span<'static>> = columns.iter().map(|c| Span::raw(c.header)).collect();
    std::iter::once(line(&header))
        .chain(rows.iter().map(|r| line(r)))
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use ratatui::style::{Color, Style};

    const NAME: Column = Column::left("Name");
    const AMOUNT: Column = Column::right("Amount");

    fn rows() -> Vec<Vec<Span<'static>>> {
        vec![
            vec!["a".into(), "$1.00".into()],
            vec!["bb".into(), "$20.00".into()],
        ]
    }

    fn text(lines: &[Line]) -> Vec<String> {
        lines.iter().map(ToString::to_string).collect()
    }

    #[test]
    fn a_table_given_only_its_natural_width_keeps_the_least_gap() {
        let lines = text(&lines(&[&NAME, &AMOUNT], &rows(), 0));
        assert_eq!(lines, ["Name   Amount", "a       $1.00", "bb     $20.00"]);
    }

    #[test]
    fn a_wider_table_spreads_its_columns_so_the_last_ends_at_the_edge() {
        let lines = text(&lines(&[&NAME, &AMOUNT], &rows(), 30));
        for line in &lines {
            assert_eq!(line.chars().count(), 30, "{line:?}");
        }
        assert!(lines[1].ends_with("$1.00"), "{lines:?}");
    }

    #[test]
    fn leftover_room_that_does_not_divide_evenly_goes_to_the_first_gaps() {
        const MORE: Column = Column::right("More");
        let rows = vec![vec!["a".into(), "b".into(), "c".into()]];
        let lines = text(&lines(
            &[&NAME, &AMOUNT, &MORE],
            &rows,
            4 + 6 + 4 + 2 * MIN_GAP + 3,
        ));
        assert_eq!(lines[0], "Name     Amount    More");
    }

    #[test]
    fn a_table_too_wide_gives_up_its_columns_in_turn_until_it_fits() {
        let given_up = ["Amount", "Name"];
        let fits = text(&fitted(&[NAME, AMOUNT], rows(), &given_up, 13));
        assert_eq!(fits[0], "Name   Amount");
        let narrow = text(&fitted(&[NAME, AMOUNT], rows(), &given_up, 12));
        assert_eq!(narrow, ["Name", "a", "bb"]);
    }

    const FUND: Column = Column::shrinking("Fund");

    fn fund_rows(name: &str) -> Vec<Vec<Span<'static>>> {
        vec![vec![name.to_string().into(), "$1.00".into()]]
    }

    #[test]
    fn a_shrinking_column_with_nothing_in_it_is_left_out() {
        let lines = text(&fitted(&[FUND, AMOUNT], fund_rows(""), &[], 30));
        assert!(!lines[0].contains("Fund"), "{lines:?}");
    }

    #[test]
    fn a_shrinking_column_gives_up_only_what_the_width_lacks() {
        let name = "abcdefghijklmnopqrst";
        let width = 20 + MIN_GAP + 6;
        let whole = text(&fitted(&[FUND, AMOUNT], fund_rows(name), &["Fund"], width));
        assert!(whole[1].starts_with(name), "{whole:?}");
        let cut = text(&fitted(
            &[FUND, AMOUNT],
            fund_rows(name),
            &["Fund"],
            width - 5,
        ));
        assert_eq!(cut[1], "abcdefghijklmn…    $1.00");
        assert_eq!(cut[1].chars().count(), width - 5);
    }

    #[test]
    fn a_shrinking_column_is_cut_between_characters() {
        let lines = text(&fitted(
            &[FUND, AMOUNT],
            fund_rows(&"é".repeat(20)),
            &[],
            15 + MIN_GAP + 6,
        ));
        assert!(
            lines[1].starts_with(&format!("{}… ", "é".repeat(14))),
            "{lines:?}"
        );
    }

    #[test]
    fn a_column_that_would_shrink_too_far_is_given_up_or_held_at_the_least() {
        let rows = || fund_rows(&"x".repeat(20));
        let width = MIN_SHRUNK - 1 + MIN_GAP + 6;
        let given_up = text(&fitted(&[FUND, AMOUNT], rows(), &["Fund"], width));
        assert!(!given_up[0].contains("Fund"), "{given_up:?}");
        let held = text(&fitted(&[FUND, AMOUNT], rows(), &[], width));
        assert!(
            held[1].starts_with(&format!("{}…  ", "x".repeat(MIN_SHRUNK - 1))),
            "{held:?}"
        );
    }

    #[test]
    fn a_cells_color_stays_on_its_text_and_off_the_padding() {
        let red = Style::new().fg(Color::Red);
        let rows = vec![vec!["a".into(), Span::styled("$1.00", red)]];
        let line = &lines(&[&NAME, &AMOUNT], &rows, 0)[1];
        let colored: Vec<&str> = line
            .spans
            .iter()
            .filter(|s| s.style == red)
            .map(|s| s.content.as_ref())
            .collect();
        assert_eq!(colored, ["$1.00"]);
    }
}
