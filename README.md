# Funder

A terminal application for tracking the cost basis of appreciated shares donated to a
donor-advised fund. Purchases are recorded as whole lots; a donation draws on the lots with the
highest long-term gain, and the app shows each donation's cost basis and the gain it avoids. It
replaces a personal spreadsheet.

## Usage

```bash
cargo install --path .
funder                      # opens ~/.local/share/funder/funder.db
funder --db /tmp/demo.db    # a scratch database
funder --scratch            # a throwaway copy of the default database
funder backup               # upload the database to S3 if a backup is due
funder import <report.xlsx> # add a brokerage activity report's purchases and gifts
```

`1` shows the Lots: every purchase with shares left, what is left of it, and its gain, in dollars
and percent, at the current price; `s` sorts them by date, by gain, or by gain percent, and `h`
shows the used-up ones too. `a`, `e`, and `d` add, edit, and delete a lot; `/` filters them by date,
ticker, or fund name; `?` lists every key.

`2` shows the Donations. `n` plans one from a dollar target, taking the fewest whole shares that
reach it from the long-term lots with the highest gain. The ticker starts blank, which picks the one
fund whose long-term lots remove the most gain per dollar given without going more than 10% past the
target, or the one closest to it when all do; typing one gives from that fund. `r` records it once
the shares have moved; `c` marks it claimed. `o` lists every long-term lot a donation could draw on,
losing ones in red, and takes the shares typed against each; those choices survive recording. A
short-term lot is listed, also in red, only if the donation already draws on it. `A` restores the
automatic choice.

`3` shows the Funds: each ticker's name, its price and the date it was set, with what is left of it
valued at that price. `e` edits the selected fund's price and name. Saving a price dates it today
and opens the next fund, so a run down the list prices them all; `Esc` stops. A new name alone
closes the form and leaves the price's date as it was. The name is shown beside its
ticker wherever the terminal is wide enough.

`import` reads the Buy and Reinvestment rows of a brokerage activity report, dated by trade
date. Rows bought the same day at the same price are one lot. A lot already held with the same
purchase date, ticker and shares is skipped, so a report can be imported again as it grows.

Its `Transfer (outgoing)` rows are taken as gifts to the fund and added as plans dated the
transfer's date, merged by date and ticker. The report has no value for them: `r` records each
with the value from the fund's acknowledgment, at the transfer's date. A donation already held
with the same date, ticker and shares is skipped, so a gift recorded at another date is added
again on the next import, as is a transfer whose plan was deleted. `import` lists each plan it
adds.

The report's `Name` column names each fund that has no name yet, cut to 40 characters; a name
already there is kept.

## Backups

`funder` uploads a copy of the database to S3 when the last upload is older than `interval_days`.
The check runs after the screen is torn down, so a slow network only holds up the prompt, and a
failure prints to stderr without failing the run. A run given `--db` or `--scratch` skips it: the
state file records when a backup last ran, not which file. `--today` does not skip it, since the
schedule reads the real clock.

Off until a config file switches it on:

```toml
# ~/.config/funder/config.toml
[backup]
bucket        = "..."       # required
profile       = "funder"    # default; a profile in ~/.aws/config
interval_days = 7           # default
```

A backup is `funder-<timestamp>.db.zst`, a zstd-compressed copy of the database, at the root of a
bucket that holds nothing else. The backup role can only `PutObject`, and only as a conditional write
that never replaces an existing backup.

One-time setup: `terraform apply` creates the bucket, the `funder.backup` role, and a Roles Anywhere profile for it. The
`funder` AWS profile (dotfiles' `~/.aws/config`) exchanges the `CN=finance-backup` certificate in the login
keychain (dotfiles' `roles-anywhere-cert`) for one-hour credentials for that role, so no static key exists:

```ini
[profile funder]
region = us-east-2
credential_process = aws_signing_helper credential-process --cert-selector Key=x509Subject,Value=CN=finance-backup --trust-anchor-arn <from /roles-anywhere/trust-anchor-arn> --profile-arn <terraform output -raw backup_profile_arn> --role-arn <terraform output -raw backup_role_arn>
```

`terraform output -raw backup_bucket` goes in config.toml's `bucket`.

`funder backup --status` prints the last upload and the next due date; `funder backup --force`
uploads regardless of the schedule.

To restore, quit `funder`, then under your own AWS identity (`zstd` must be installed):

```bash
aws s3 ls s3://<bucket>/
rm -f ~/.local/share/funder/funder.db-wal ~/.local/share/funder/funder.db-shm
aws s3 cp s3://<bucket>/funder-20260820T140305Z.db.zst .
zstd -d -f funder-20260820T140305Z.db.zst -o ~/.local/share/funder/funder.db
```

## No real data in the repository

This repository is public and the owner's holdings are not. Nothing committed here carries a real
amount, ticker, institution, or name, and test fixtures use invented figures. `AGENTS.md` states
the rule in full.

## License

[MIT](LICENSE)
