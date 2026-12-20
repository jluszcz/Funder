//! The `fund` table: a ticker's human-readable name. A fund with no name has
//! no row.

use super::Db;
use crate::fund;
use crate::money::Cents;
use anyhow::Result;
use chrono::NaiveDate;
use rusqlite::params;
use std::collections::BTreeMap;

impl Db {
    /// Names the fund, replacing any name it has; a blank name removes it.
    pub fn set_fund_name(&self, ticker: &str, name: &str) -> Result<()> {
        match fund::normalize(name)? {
            Some(name) => self.conn.execute(
                "INSERT INTO fund (ticker, name) VALUES (?1, ?2)
                 ON CONFLICT (ticker) DO UPDATE SET name = excluded.name",
                params![ticker, name],
            )?,
            None => self
                .conn
                .execute("DELETE FROM fund WHERE ticker = ?1", params![ticker])?,
        };
        Ok(())
    }

    /// Names the fund as [`Db::set_fund_name`] does and, given a price, sets it
    /// for its day: both or neither.
    pub fn save_fund(
        &self,
        ticker: &str,
        name: &str,
        price: Option<(NaiveDate, Cents)>,
    ) -> Result<()> {
        self.transaction(|_| {
            self.set_fund_name(ticker, name)?;
            if let Some((date, price)) = price {
                self.set_price(ticker, date, price)?;
            }
            Ok(())
        })
    }

    /// Names each fund that has no name, all or none, and returns how many
    /// that was.
    pub fn add_fund_names(&self, names: &BTreeMap<String, String>) -> Result<usize> {
        self.transaction(|tx| {
            let mut stmt = tx.prepare(
                "INSERT INTO fund (ticker, name) VALUES (?1, ?2)
                 ON CONFLICT (ticker) DO NOTHING",
            )?;
            let mut added = 0;
            for (ticker, name) in names {
                if let Some(name) = fund::normalize(name)? {
                    added += stmt.execute(params![ticker, name])?;
                }
            }
            Ok(added)
        })
    }

    /// Each named fund's name, by ticker.
    pub fn fund_names(&self) -> Result<BTreeMap<String, String>> {
        let mut stmt = self.conn.prepare("SELECT ticker, name FROM fund")?;
        let names = stmt
            .query_map([], |r| Ok((r.get(0)?, r.get(1)?)))?
            .collect::<rusqlite::Result<_>>()?;
        Ok(names)
    }
}

#[cfg(test)]
mod tests {
    use crate::db::open_in_memory;
    use crate::money::Cents;
    use chrono::NaiveDate;
    use std::collections::BTreeMap;

    #[test]
    fn a_name_set_twice_is_the_second() {
        let db = open_in_memory().unwrap();
        db.set_fund_name("TDF45", "Target date").unwrap();
        db.set_fund_name("TDF45", " Target  date 2045 ").unwrap();
        assert_eq!(db.fund_names().unwrap()["TDF45"], "Target date 2045");
    }

    #[test]
    fn a_blank_name_removes_the_one_held() {
        let db = open_in_memory().unwrap();
        db.set_fund_name("TDF45", "Target date 2045").unwrap();
        db.set_fund_name("TDF45", " ").unwrap();
        assert!(db.fund_names().unwrap().is_empty());
    }

    #[test]
    fn a_refused_price_leaves_the_name_as_it_was() {
        let db = open_in_memory().unwrap();
        db.set_fund_name("TDF45", "Target date 2045").unwrap();
        let day = NaiveDate::from_ymd_opt(2026, 6, 1).unwrap();
        let saved = db.save_fund("TDF45", "A fund", Some((day, Cents(0))));
        assert!(saved.is_err());
        assert_eq!(db.fund_names().unwrap()["TDF45"], "Target date 2045");
    }

    #[test]
    fn adding_names_leaves_a_fund_already_named_alone() {
        let db = open_in_memory().unwrap();
        db.set_fund_name("TDF45", "Target date 2045").unwrap();
        let names = BTreeMap::from([
            ("TDF45".to_string(), "A fund".to_string()),
            ("USM".to_string(), "US total market".to_string()),
        ]);
        assert_eq!(db.add_fund_names(&names).unwrap(), 1);
        let held = db.fund_names().unwrap();
        assert_eq!(held["TDF45"], "Target date 2045");
        assert_eq!(held["USM"], "US total market");
    }
}
