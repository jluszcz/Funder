# Best single fund for a dollar donation

## Intent

The owner types a dollar target and wants Funder to choose the fund to give from: the one fund
whose long-term gaining lots remove the most unrealized gain for that amount. One fund means one
transfer and one acknowledgment; the most gain means the most tax avoided.

## Goals

- Given a target, choose the single fund that removes the most gain while covering the target.
- Fit the existing plan form, with no new key.

## Non-goals

- Splitting a donation across funds.
- Ranking or listing every fund for the owner to choose from.
- Weighing anything beyond gain (allocation, rebalancing).

## Anti-goals

- Silently ignoring a fund: an unpriced fund is named, not dropped quietly.
- Choosing a fund that falls short of the target.

## Approaches

- **A. Best single fund (chosen).** Rank each fund by the gain its automatic selection removes for
  the target; pick the top. One transfer, and the owner makes no call.
- **B. Best mix across funds.** Most gain, but may spread one gift over several funds and transfers.
- **C. Best gain per number of funds.** Shows what each extra fund adds; rejected because the owner
  wants one fund chosen for them, not a tradeoff to decide.

## Design

- **Where:** the plan form (`2` → `n`). A blank ticker with a target typed means "choose the fund".
  The notes lead with `Best: <TICKER> (<name>)`, then the usual lots · basis · value · gain line;
  Enter saves the plan under that ticker. A typed ticker behaves as today.
- **Ranking:** for each priced ticker, `plan_shares(target, price)` shares, `select::automatic` over
  its candidates, ranked by the selection's gain. Only selections with no shortfall qualify. Ties go
  to the alphabetically first ticker.
- **None covers:** the note reads `No one fund covers $X; <TICKER> comes closest at $Y`, and Enter
  refuses. The owner lowers the target or types a ticker and picks by hand with `o`.
- **Unpriced funds:** skipped, and named in a note (`USM has no price`).
- **Layering:** the ranking is a pure function in `calc` over each ticker's candidates and price;
  `donate::best_fund` gathers them from `db`; the plan form calls it while the ticker is blank.

## Left to the builder

- The notes' exact wording.
- The Shares field shows the chosen fund's shares (builder's call: yes, so Enter's effect is visible).
