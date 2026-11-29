//! A page of a repository's pull requests that match a filter, as a list shows them.

use serde::Deserialize;

use crate::forge::{Cursor, Page};
use crate::forgejo::client::within;
use crate::forgejo::{Client, Result, User, colour, moment, nullable, printable, who};
use crate::model::{Branch, Filter, Label, Mergeability, PullRequest, Repository, Standing, State};

const ROWS: usize = 20;

#[derive(Deserialize)]
pub(super) struct Pull {
    pub number: u64,
    pub html_url: String,
    pub title: String,
    pub user: Option<User>,
    #[serde(default, deserialize_with = "nullable")]
    pub body: String,
    pub state: String,
    #[serde(default)]
    pub draft: bool,
    #[serde(default)]
    pub merged: bool,
    #[serde(default)]
    pub mergeable: bool,
    #[serde(default)]
    pub comments: usize,
    #[serde(default, deserialize_with = "nullable")]
    pub additions: usize,
    #[serde(default, deserialize_with = "nullable")]
    pub deletions: usize,
    #[serde(default, deserialize_with = "nullable")]
    pub changed_files: usize,
    #[serde(default, deserialize_with = "nullable")]
    pub labels: Vec<Tag>,
    #[serde(default, deserialize_with = "nullable")]
    pub requested_reviewers: Vec<User>,
    #[serde(default, deserialize_with = "nullable")]
    pub assignees: Vec<User>,
    pub base: Tip,
    pub head: Tip,
    pub created_at: String,
    pub updated_at: String,
}

#[derive(Deserialize)]
pub(super) struct Tag {
    name: String,
    color: String,
}

#[derive(Deserialize)]
pub(super) struct Tip {
    #[serde(rename = "ref")]
    pub name: String,
    pub sha: String,
}

impl Client {
    pub fn pull_requests(
        &self,
        repository: &Repository,
        filter: Filter,
        rows: usize,
        after: Option<&Cursor>,
    ) -> Result<Page> {
        let mut page = after.and_then(|cursor| cursor.as_str().parse().ok()).unwrap_or(1_usize);
        let mut pull_requests = Vec::new();
        let next = loop {
            let (pulls, total): (Vec<Pull>, Option<usize>) =
                self.counted(&within(repository, "/pulls"), &self.matching(filter, page, ROWS))?;
            let more = match total {
                Some(total) => page * ROWS < total,
                None => pulls.len() == ROWS,
            };
            let more = more && !pulls.is_empty();
            for pull in pulls {
                pull_requests.push(pull.into_model(repository)?);
            }
            page += 1;
            if !more {
                break None;
            }
            if pull_requests.len() >= rows {
                break Some(Cursor::new(page.to_string()));
            }
        };

        Ok(Page { pull_requests, viewer: self.viewer.clone().unwrap_or_default(), next })
    }

    pub(super) fn matching(
        &self,
        filter: Filter,
        page: usize,
        limit: usize,
    ) -> Vec<(&'static str, String)> {
        let state = if filter == Filter::Closed { "closed" } else { "open" };
        let mut query = vec![
            ("state", state.to_owned()),
            ("sort", "recentupdate".to_owned()),
            ("page", page.to_string()),
            ("limit", limit.to_string()),
        ];
        if let (Filter::Mine, Some(viewer)) = (filter, &self.viewer) {
            query.push(("poster", viewer.clone()));
        }

        query
    }
}

impl Pull {
    pub(super) fn state(&self) -> State {
        match (self.merged, self.state.as_str(), self.draft) {
            (true, ..) => State::Merged,
            (_, "closed", _) => State::Closed,
            (_, _, true) => State::Draft,
            _ => State::Open,
        }
    }

    pub(super) fn mergeability(&self) -> Mergeability {
        match (self.state(), self.mergeable) {
            (State::Open, true) => Mergeability::Clean,
            (State::Open, false) => Mergeability::Conflicting,
            _ => Mergeability::Unknown,
        }
    }

    fn into_model(self, repository: &Repository) -> Result<PullRequest> {
        let state = self.state();
        let standing = Standing {
            review_decision: None,
            checks: None,
            mergeability: self.mergeability(),
            requested_reviewers: self
                .requested_reviewers
                .into_iter()
                .map(|reviewer| printable(reviewer.login))
                .collect(),
            added: self.additions,
            removed: self.deletions,
            changed_files: self.changed_files,
        };
        let labels = self
            .labels
            .into_iter()
            .map(|label| Ok(Label { name: printable(label.name), color: colour(&label.color)? }))
            .collect::<Result<_>>()?;

        Ok(PullRequest {
            id: within(repository, &format!("/pulls/{}", self.number)),
            number: self.number,
            url: printable(self.html_url),
            title: printable(self.title),
            author: who(self.user),
            state,
            base: Branch { name: printable(self.base.name), commit: self.base.sha },
            head: Branch { name: printable(self.head.name), commit: self.head.sha },
            created: moment(&self.created_at)?,
            updated: moment(&self.updated_at)?,
            labels,
            comments: self.comments,
            standing: Some(standing),
        })
    }
}
