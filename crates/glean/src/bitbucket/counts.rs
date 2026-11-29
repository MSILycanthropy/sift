//! How many pull requests each filter holds, read from the size Bitbucket gives a listing.

use std::time::Duration;

use serde::Deserialize;

use crate::bitbucket::client::within;
use crate::bitbucket::{Client, Result};
use crate::forge::Forge;
use crate::model::{Counts, Filter, Repository};

const KEEP: Duration = Duration::from_mins(5);

#[derive(Deserialize)]
struct Sized {
    #[serde(default)]
    size: usize,
}

impl Client {
    pub fn counts(&self, repository: &Repository) -> Result<Counts> {
        let mut counts = Counts::default();
        for filter in self.features().filters() {
            let query = [
                ("q", self.matching(*filter)),
                ("pagelen", "1".to_owned()),
                ("fields", "size".to_owned()),
            ];
            let Sized { size } = self.kept(&within(repository, "/pullrequests"), &query, KEEP)?;
            match filter {
                Filter::Open => counts.open = size,
                Filter::Mine => counts.mine = size,
                Filter::ReviewRequested => counts.review_requested = size,
                Filter::Drafts => counts.drafts = size,
                Filter::Closed => counts.closed = size,
            }
        }

        Ok(counts)
    }
}
