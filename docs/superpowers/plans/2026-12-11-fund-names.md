# Fund Names Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** Each fund carries a short name, filled in by `funder import`, editable on the Funds
screen, and shown beside its ticker.

**Architecture:** `src/fund.rs` holds the pure rules for a name; `src/db/fund.rs` stores it in a new
`fund` table. `summary` puts the name on every row it builds, and the screens draw it in a column
that shrinks before it is given up.

**Tech Stack:** Rust 2024, rusqlite, ratatui, calamine, anyhow.

**Spec:** `docs/superpowers/specs/2026-12-11-fund-names-design.md`

## Global Constraints

- Nothing committed may carry a real figure, a ticker the owner holds, a real institution, or a real
  fund's name. Fixtures use `TDF45`, `TDF35`, `USM`, named `Target date 2045`, `Target date 2035`,
  `US total market`.
- `rusqlite` only under `src/db/`, `calamine` only under `src/import/`, `ratatui` only under
  `src/tui/`.
- `schema.sql` is frozen; the schema changes by an appended migration arm.
- A name is at most 40 characters, counted as `char`s, never bytes.
- Test names are full sentences, in `mod tests` at the bottom of the file under test.
- Comments describe the code as it is.
- Before each commit: `cargo fmt`, `cargo clippy --all-targets -- -D warnings`,
  `cargo clippy --all-targets --no-default-features -- -D warnings`, `cargo test`,
  `cargo test --no-default-features`.
- Commit with the `jluszcz:commit` skill, on the branch `fund-names`.

## Review Focus

1. An existing version-1 database with lots opens, keeps them, and can be named (Task 1).
2. A non-ASCII name is measured and cut by character without panicking (Tasks 1 and 3).
3. A 40-character name at 120 columns leaves large figures whole on Funds (Task 3).
4. A report with no `Name` column, or a blank name cell, still imports (Task 2).
5. A name the owner typed survives a later import (Task 2).

---

### Task 1: Names in the database

**Files:**
- Create: `src/fund.rs`, `src/db/fund.rs`
- Modify: `src/lib.rs`, `src/db/mod.rs`, `src/db/migration.rs`

**Interfaces (produces):**
- `fund::MAX_NAME: usize = 40`
- `fund::normalize(raw: &str) -> Result<Option<String>>`: whitespace collapsed; `None` when blank;
  an error over `MAX_NAME`
- `fund::shortened(raw: &str) -> Option<String>`: the same, but cut at the last whole word that
  fits; a single word too long is cut at `MAX_NAME`
- `Db::set_fund_name(&self, ticker: &str, name: &str) -> Result<()>`: normalizes; blank deletes
- `Db::add_fund_names(&self, names: &BTreeMap<String, String>) -> Result<usize>`: names only funds
  with no name, in one transaction; returns how many it named
- `Db::fund_names(&self) -> Result<BTreeMap<String, String>>`

- [ ] **Step 1: Write the failing tests**
  - `src/fund.rs`: `"  US   total market "` normalizes to `US total market`; `"  "` to `None`;
    40 `é`s are accepted and 41 refused; `shortened` of eight `"abcdefg"` words joined by spaces is
    the first five (39 characters); `shortened` of 41 `é`s is 40 of them.
  - `src/db/fund.rs`: a name set twice reads back as the second; a blank one removes it;
    `add_fund_names` for TDF45 (already named) and USM returns 1 and leaves TDF45's name alone.
  - `src/db/mod.rs`: `a_version_one_database_keeps_its_lots_and_can_name_a_fund`: build a file from
    `schema.sql` with `user_version` 1 and one lot, `open` it, then assert the lot and a name set.
    `a_new_database_is_at_schema_version_one` becomes `..._two`, expecting 2.
- [ ] **Step 2: Run `cargo test fund`.** Expected: does not compile, the functions being missing.
- [ ] **Step 3: Implement**, with this arm in `MIGRATIONS` (`version: 2`, `data: None`):

```sql
CREATE TABLE fund (
    ticker TEXT PRIMARY KEY CHECK (ticker <> '' AND ticker = upper(ticker)),
    name   TEXT NOT NULL CHECK (name <> '')
);
```

- [ ] **Step 4: Run `cargo test`.** Expected: all pass.
- [ ] **Step 5: Commit** `feat(db): store a name for each fund`, with AGENTS.md rows for `src/fund.rs`.

### Task 2: Names from the import

**Files:**
- Modify: `src/import/report.rs`, `src/import/mod.rs`, `src/bin/funder.rs`

**Interfaces:**
- Consumes: `fund::shortened`, `Db::add_fund_names`, `Db::set_fund_name`, `Db::fund_names`
- Produces: `Report.names: BTreeMap<String, String>` (ticker to shortened name) and
  `Summary.named: usize`

- [ ] **Step 1: Write the failing tests**
  - `report.rs`: the existing grid gives TDF45 and USM the name `A fund`; of two TDF45 rows with
    different names, the newer trade date's is used even when it is listed first; a blank name on
    the newest row leaves the older name; a grid with no `Name` column parses its purchases with
    `names` empty.
  - `mod.rs`: a report imported twice, with the names cleared in between, has `lots: 0, named: 1`
    the second time; a name set by hand is unchanged by an import, with `named: 0`.
- [ ] **Step 2: Run `cargo test import`.** Expected: does not compile, the fields being missing.
- [ ] **Step 3: Implement.** Find `Name` apart from `COLUMNS`, which lists the required columns.
  `add` writes the names after the plans. `funder import` prints `named {n} funds` after the
  donation counts, only when `n > 0`.
- [ ] **Step 4: Run `cargo test` and `cargo test --no-default-features`.** Expected: all pass.
- [ ] **Step 5: Commit** `feat(import): name funds from the report`, with README's and AGENTS.md's
  import text.

### Task 3: Names on the screens

**Files:**
- Modify: `src/summary.rs`, `src/tui/table.rs`, `src/tui/lots.rs`, `src/tui/donations.rs`,
  `src/tui/funds.rs`, `src/tui/plan_form.rs`

**Interfaces:**
- Consumes: `Db::fund_names`, `Db::set_fund_name`
- Produces: `name: Option<String>` on `LotRow`, `TickerSummary`, and `DonationRow`;
  `Column::shrinking(header: &'static str) -> Column`, left-aligned

`table::fitted` keeps its signature and follows this order:
1. Remove a shrinking column whose cells are all empty.
2. If the table fits, stop.
3. If shortening the shrinking column to no less than `MIN_SHRUNK` (12) makes it fit, shorten it
   just enough, ending each cut cell in `…`, and stop.
4. Otherwise give up the next column in `given_up` and go back to 2. With none left, shorten to
   `MIN_SHRUNK`.

- [ ] **Step 1: Write the failing tests**
  - `table.rs`: an all-empty shrinking column is absent, header included; one too wide by 5 loses
    exactly 5 characters and the line is exactly `width` wide; `é`s are cut without panicking; one
    that would go under 12 is given up when listed in `given_up`, and is 12 wide when not.
  - `summary.rs`: a named fund's name is on its lot, ticker, and donation rows; an unnamed one is
    `None`.
  - `lots.rs`: the name is drawn at 160 columns; searching `total` leaves only the USM lot once USM
    is named `US total market`.
  - `donations.rs`: the heading reads `── 2026-01-05 TDF45 · Target date 2045 ──`, also at 80
    columns.
  - `funds.rs`: with TDF45 given a 40-character name, at 120 columns the row has `…` and every
    figure `at_a_hundred_and_twenty_columns_large_figures_stay_whole` lists.
  - `plan_form.rs`: the first note is the fund's name, including for USM with no price and for a
    ticker typed in lower case; an unnamed fund adds no note.
- [ ] **Step 2: Run `cargo test`.** Expected: does not compile, `Column::shrinking` being missing.
- [ ] **Step 3: Implement.** `Name` follows `Ticker` on each screen. `GIVEN_UP` starts with `Name`
  on Lots and for the Donations table; the lines table and Funds do not list it. Update the search
  key's help text to name the fund's name.
- [ ] **Step 4: Run `cargo test`.** Expected: all pass, the existing width tests unchanged.
- [ ] **Step 5: Commit** `feat(tui): show each fund's name`, with README's and AGENTS.md's screen text.

### Task 4: Editing a name

**Files:**
- Modify: `src/tui/app.rs`, `src/tui/help.rs`, `src/tui/funds.rs` (tests)

**Interfaces:**
- Consumes: `Db::set_fund_name`, `TickerSummary.name`
- Produces: `Modal::FundName { form: Form, ticker: String }`

- [ ] **Step 1: Write the failing tests** in `funds.rs`, through `app()` and key presses
  - `3`, `e`, type `Target date 2045`, Enter: the row has the name, TDF45 is still selected, and
    the Lots rows have the name too.
  - `e` on a named fund opens with the name in the field; `Ctrl+U`, Enter clears it.
  - 41 characters and Enter keep the form open with the text in it and an error showing.
  - Esc leaves the name as it was.
  - The Funds footer contains `e name`.
- [ ] **Step 2: Run `cargo test funds`.** Expected: the new tests fail.
- [ ] **Step 3: Implement**, following `Modal::Price` in every `match` that names it, without its
  move to the next fund. The form is titled ` Name {ticker} ` with one `Name` field. The status
  reads `{ticker} is {name}`, or `{ticker} has no name`. Help entry: `e`, `name`, `Name the
  selected fund; a blank name clears it`.
- [ ] **Step 4: Run every command in Global Constraints.** Expected: all pass.
- [ ] **Step 5: Try it** with `cargo run --bin funder -- --db <scratch dir>/names.db --today
  2026-01-16`: add a lot, name its fund, and see the name on all three screens.
- [ ] **Step 6: Commit** `feat(tui): edit a fund's name`, with README's Funds paragraph.
