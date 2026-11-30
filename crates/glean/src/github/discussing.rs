//! Saying something on a pull request or in one of its threads, changing or deleting what was said, and resolving a thread or opening it again.

use serde::Serialize;

use crate::github::{Client, Result};
use crate::model::PullRequest;

const COMMENTING: &str = include_str!("commenting.graphql");
const REPLYING: &str = include_str!("replying.graphql");
const RESOLVING: &str = include_str!("resolving.graphql");
const AMENDING: &str = include_str!("amending.graphql");
const REVISING: &str = include_str!("revising.graphql");
const REMOVING: &str = include_str!("removing.graphql");
const DELETING: &str = include_str!("deleting.graphql");

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct Commenting<'said> {
    pull_request: &'said str,
    body: &'said str,
}

#[derive(Serialize)]
struct Replying<'said> {
    thread: &'said str,
    body: &'said str,
}

#[derive(Serialize)]
struct Resolving<'thread> {
    thread: &'thread str,
    resolved: bool,
}

#[derive(Serialize)]
struct Editing<'said> {
    comment: &'said str,
    body: &'said str,
}

#[derive(Serialize)]
struct Deleting<'comment> {
    comment: &'comment str,
}

impl Client {
    pub fn edit(&self, comment: &str, threaded: bool, body: &str) -> Result<()> {
        let mutation = if threaded { REVISING } else { AMENDING };

        self.written(mutation, Editing { comment, body })
    }

    pub fn delete(&self, comment: &str, threaded: bool) -> Result<()> {
        let mutation = if threaded { DELETING } else { REMOVING };

        self.written(mutation, Deleting { comment })
    }

    pub fn comment(&self, pull_request: &PullRequest, body: &str) -> Result<()> {
        self.written(COMMENTING, Commenting { pull_request: &pull_request.id, body })
    }

    pub fn reply(&self, thread: &str, body: &str) -> Result<()> {
        self.written(REPLYING, Replying { thread, body })
    }

    pub fn resolve(&self, thread: &str, resolved: bool) -> Result<()> {
        self.written(RESOLVING, Resolving { thread, resolved })
    }

    pub(super) fn written(&self, mutation: &str, variables: impl Serialize) -> Result<()> {
        let _: serde_json::Value = self.query(mutation, variables)?;

        Ok(())
    }
}
