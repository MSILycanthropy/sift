//! How many of a repository's pull requests each filter holds, asked in one go.

use serde::{Deserialize, Serialize};

use crate::github::{Client, Result, search};
use crate::model::{Counts, Filter, Repository};

const QUERY: &str = include_str!("counts.graphql");

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct Variables {
    open: String,
    mine: String,
    review_requested: String,
    drafts: String,
    closed: String,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Data {
    open: Found,
    mine: Found,
    review_requested: Found,
    drafts: Found,
    closed: Found,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Found {
    issue_count: usize,
}

impl Client {
    pub fn counts(&self, repository: &Repository) -> Result<Counts> {
        let data: Data = self.query(
            QUERY,
            Variables {
                open: search(repository, Filter::Open),
                mine: search(repository, Filter::Mine),
                review_requested: search(repository, Filter::ReviewRequested),
                drafts: search(repository, Filter::Drafts),
                closed: search(repository, Filter::Closed),
            },
        )?;

        Ok(Counts {
            open: data.open.issue_count,
            mine: data.mine.issue_count,
            review_requested: data.review_requested.issue_count,
            drafts: data.drafts.issue_count,
            closed: data.closed.issue_count,
        })
    }
}
