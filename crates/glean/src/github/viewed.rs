//! Which files of a pull request the signed-in user has marked viewed, read a page at a time.

use std::path::PathBuf;

use serde::{Deserialize, Serialize};

use crate::github::{Client, Error, Result};
use crate::model::Repository;

const QUERY: &str = include_str!("viewed.graphql");

const VIEWED: &str = "VIEWED";

#[derive(Serialize)]
struct Variables<'repository> {
    owner: &'repository str,
    name: &'repository str,
    number: u64,
    after: Option<String>,
}

#[derive(Deserialize)]
struct Data {
    repository: Hosted,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Hosted {
    pull_request: Option<Found>,
}

#[derive(Deserialize)]
struct Found {
    files: Option<Files>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Files {
    page_info: PageInfo,
    nodes: Vec<File>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct PageInfo {
    has_next_page: bool,
    end_cursor: Option<String>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct File {
    path: PathBuf,
    viewer_viewed_state: String,
}

impl Client {
    pub fn viewed(&self, repository: &Repository, number: u64) -> Result<Vec<PathBuf>> {
        let mut viewed = Vec::new();
        let mut after = None;
        loop {
            let data: Data = self.query(
                QUERY,
                Variables { owner: &repository.owner, name: &repository.name, number, after },
            )?;
            let found = data.repository.pull_request.ok_or_else(|| {
                Error::NotFound(format!("{repository} has no pull request #{number}"))
            })?;
            let Some(files) = found.files else {
                return Ok(viewed);
            };
            viewed.extend(
                files
                    .nodes
                    .into_iter()
                    .filter(|file| file.viewer_viewed_state == VIEWED)
                    .map(|file| file.path),
            );
            after = files.page_info.end_cursor.filter(|_| files.page_info.has_next_page);
            if after.is_none() {
                return Ok(viewed);
            }
        }
    }
}
