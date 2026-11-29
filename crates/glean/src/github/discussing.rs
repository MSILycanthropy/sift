//! Saying something on a pull request or in one of its threads, and resolving a thread or opening it again.

use serde::Serialize;

use crate::github::{Client, Result};
use crate::model::PullRequest;

const COMMENTING: &str = include_str!("commenting.graphql");
const REPLYING: &str = include_str!("replying.graphql");
const RESOLVING: &str = include_str!("resolving.graphql");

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

impl Client {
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
