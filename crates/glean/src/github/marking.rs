//! Marking a file of a pull request viewed on GitHub, or taking the mark away.

use std::path::Path;

use serde::Serialize;

use crate::github::{Client, Result};
use crate::model::PullRequest;

const MUTATION: &str = include_str!("marking.graphql");

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct Variables<'marked> {
    pull_request: &'marked str,
    path: &'marked Path,
    viewed: bool,
}

impl Client {
    pub fn mark(&self, pull_request: &PullRequest, path: &Path, viewed: bool) -> Result<()> {
        let _: serde_json::Value =
            self.query(MUTATION, Variables { pull_request: &pull_request.id, path, viewed })?;

        Ok(())
    }
}
