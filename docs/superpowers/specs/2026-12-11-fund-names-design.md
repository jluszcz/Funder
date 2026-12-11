# Fund names

## Goal

A ticker does not say which fund it is. Each fund gets one short human-readable name, shown beside
its ticker, so the owner never has to decode one.

Not goals: a separate description field, looking names up online, or listing on the Funds screen a
ticker with no lots.

## Approaches

- **Names from the activity report, editable in the app (chosen).** The report already has a `Name`
  column; the import fills in what is missing and the owner fixes what reads badly.
- **Typed names only.** Simpler, but retypes what the report knows.
- **Imported names only.** Leaves the owner with the brokerage's wording, which is often long and
  alike between funds.

## Design

### Storage

A `fund` table, `ticker` to `name`, added as the first migration arm. A fund with no name has no
row. A name is trimmed, its runs of whitespace are single spaces, and it is at most 40 characters.

### Import

- `Name` is read from purchase and transfer rows. It is optional: a report without the column
  imports as before. Where rows disagree, the newest trade date's name is used.
- A name over 40 characters is cut at the last word that fits.
- Only a fund with no name is given one; an existing name is never overwritten. Names are filled in
  even when every lot in the report is already held. A cleared name is therefore filled in again by
  the next import.
- `funder import` prints how many funds it named.

### Screens

- Funds: `e` edits the selected fund's name; saving it blank clears it. A typed name over 40
  characters is refused, not cut. The selection stays on the fund.
- `Name` is a column after `Ticker` on Lots, Donations, and Funds. It is left out when no row has
  a name.
- When a row does not fit, `Name` is first shortened with `…`, to no less than 12 characters. After
  that, Lots and Donations give up `Name` and then the columns they give up today; Funds gives up
  `Gain %`, then `As of`, and `Name` last, so a figure is never cut off to keep a name.
- The heading over a donation's lots carries the name, which stays when the column does not.
- The plan form shows the name of the ticker typed, with or without a price.
- `/` on Lots matches names.
