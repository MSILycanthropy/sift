//! Where a pull request ends up: merged now or once it is ready, closed or opened again, a draft or ready for review.

use serde::Serialize;

use crate::github::{Client, Result};
use crate::model::{MergeMethod, PullRequest};

const MERGING: &str = include_str!("merging.graphql");
const AUTOMERGING: &str = include_str!("automerging.graphql");
const CLOSING: &str = include_str!("closing.graphql");
const DRAFTING: &str = include_str!("drafting.graphql");

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct Merging<'landed> {
    pull_request: &'landed str,
    method: Option<&'static str>,
    #[serde(skip_serializing_if = "Option::is_none")]
    enabled: Option<bool>,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct Closing<'landed> {
    pull_request: &'landed str,
    closed: bool,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct Drafting<'landed> {
    pull_request: &'landed str,
    draft: bool,
}

const fn named(method: MergeMethod) -> &'static str {
    match method {
        MergeMethod::Merge => "MERGE",
        MergeMethod::Squash => "SQUASH",
        MergeMethod::Rebase => "REBASE",
    }
}

impl Client {
    pub fn merge(&self, pull_request: &PullRequest, method: MergeMethod) -> Result<()> {
        let variables =
            Merging { pull_request: &pull_request.id, method: Some(named(method)), enabled: None };

        self.written(MERGING, variables)
    }

    pub fn automerge(&self, pull_request: &PullRequest, method: Option<MergeMethod>) -> Result<()> {
        let variables = Merging {
            pull_request: &pull_request.id,
            method: method.map(named),
            enabled: Some(method.is_some()),
        };

        self.written(AUTOMERGING, variables)
    }

    pub fn close(&self, pull_request: &PullRequest, closed: bool) -> Result<()> {
        self.written(CLOSING, Closing { pull_request: &pull_request.id, closed })
    }

    pub fn draft(&self, pull_request: &PullRequest, draft: bool) -> Result<()> {
        self.written(DRAFTING, Drafting { pull_request: &pull_request.id, draft })
    }
}
