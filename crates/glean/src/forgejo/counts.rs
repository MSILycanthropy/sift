//! How many pull requests each filter holds, read from the totals Forgejo sends with a listing.

use crate::forgejo::client::within;
use crate::forgejo::{Client, Result};
use crate::model::{Counts, Filter, Repository};

impl Client {
    pub fn counts(&self, repository: &Repository) -> Result<Counts> {
        let mine = match self.viewer {
            Some(_) => self.total(repository, Filter::Mine)?,
            None => 0,
        };

        Ok(Counts {
            open: self.total(repository, Filter::Open)?,
            mine,
            closed: self.total(repository, Filter::Closed)?,
            ..Counts::default()
        })
    }

    fn total(&self, repository: &Repository, filter: Filter) -> Result<usize> {
        let (listed, total): (Vec<serde_json::Value>, Option<usize>) =
            self.counted(&within(repository, "/pulls"), &self.matching(filter, 1, 1))?;

        Ok(total.unwrap_or(listed.len()))
    }
}
