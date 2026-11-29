//! A page of a repository's pull requests that match a filter, as a list shows them.

use serde::Deserialize;

use crate::bitbucket::client::within;
use crate::bitbucket::{Account, Client, Paged, Result, moment, nullable, who};
use crate::forge::{Cursor, Page, printable};
use crate::model::{
    Branch, Filter, Mergeability, PullRequest, Repository, ReviewDecision, Standing, State,
};

const ROWS: usize = 20;
const EXTRA: &str = "+values.participants,+values.reviewers";

#[derive(Deserialize)]
pub(super) struct Pull {
    pub id: u64,
    pub title: String,
    #[serde(default, deserialize_with = "nullable")]
    pub description: String,
    pub state: String,
    #[serde(default)]
    pub draft: bool,
    pub author: Option<Account>,
    pub source: End,
    pub destination: End,
    pub created_on: String,
    pub updated_on: String,
    #[serde(default)]
    pub comment_count: usize,
    pub links: Links,
    #[serde(default, deserialize_with = "nullable")]
    pub participants: Vec<Participant>,
}

#[derive(Deserialize)]
pub(super) struct End {
    pub branch: Named,
    #[serde(default)]
    pub commit: Option<Hashed>,
}

#[derive(Deserialize)]
pub(super) struct Named {
    #[serde(default, deserialize_with = "nullable")]
    pub name: String,
    #[serde(default, deserialize_with = "nullable")]
    pub merge_strategies: Vec<String>,
}

#[derive(Deserialize)]
pub(super) struct Hashed {
    pub hash: String,
}

#[derive(Deserialize)]
pub(super) struct Links {
    pub html: Href,
}

#[derive(Deserialize)]
pub(super) struct Href {
    pub href: String,
}

#[derive(Deserialize)]
pub(super) struct Participant {
    pub user: Option<Account>,
    #[serde(default)]
    pub role: String,
    #[serde(default)]
    pub approved: bool,
    #[serde(default)]
    pub state: Option<String>,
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
            let query = [
                ("q", self.matching(filter)),
                ("sort", "-updated_on".to_owned()),
                ("pagelen", ROWS.to_string()),
                ("page", page.to_string()),
                ("fields", EXTRA.to_owned()),
            ];
            let paged: Paged<Pull> = self.get(&within(repository, "/pullrequests"), &query)?;
            let more = paged.next.is_some() && !paged.values.is_empty();
            for pull in paged.values {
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
        let viewer = self.viewer.as_ref().map_or_else(String::new, |viewer| viewer.name.clone());

        Ok(Page { pull_requests, viewer, next })
    }

    pub(super) fn matching(&self, filter: Filter) -> String {
        let uuid = self.viewer.as_ref().map(|viewer| viewer.uuid.as_str());
        match (filter, uuid) {
            (Filter::Mine, Some(uuid)) => format!(r#"state="OPEN" AND author.uuid="{uuid}""#),
            (Filter::ReviewRequested, Some(uuid)) => {
                format!(r#"state="OPEN" AND reviewers.uuid="{uuid}""#)
            }
            (Filter::Drafts, _) => r#"state="OPEN" AND draft=true"#.to_owned(),
            (Filter::Closed, _) => {
                r#"(state="MERGED" OR state="DECLINED" OR state="SUPERSEDED")"#.to_owned()
            }
            _ => r#"state="OPEN""#.to_owned(),
        }
    }
}

impl Pull {
    pub(super) fn state(&self) -> State {
        match (self.state.as_str(), self.draft) {
            ("MERGED", _) => State::Merged,
            ("OPEN", true) => State::Draft,
            ("OPEN", false) => State::Open,
            _ => State::Closed,
        }
    }

    pub(super) fn reviewers(&self) -> impl Iterator<Item = &Participant> {
        self.participants.iter().filter(|participant| participant.role == "REVIEWER")
    }

    pub(super) fn decision(&self) -> Option<ReviewDecision> {
        if self.participants.iter().any(Participant::rejected) {
            return Some(ReviewDecision::ChangesRequested);
        }

        self.participants
            .iter()
            .any(|participant| participant.approved)
            .then_some(ReviewDecision::Approved)
    }

    fn into_model(self, repository: &Repository) -> Result<PullRequest> {
        let standing = Standing {
            review_decision: self.decision(),
            checks: None,
            mergeability: Mergeability::Unknown,
            requested_reviewers: self
                .reviewers()
                .filter(|reviewer| !reviewer.approved && !reviewer.rejected())
                .map(|reviewer| who(reviewer.user.clone()))
                .collect(),
            added: 0,
            removed: 0,
            changed_files: 0,
        };
        let tip = |end: End| Branch {
            name: printable(end.branch.name),
            commit: end.commit.map_or_else(String::new, |commit| commit.hash),
        };

        let state = self.state();

        Ok(PullRequest {
            id: within(repository, &format!("/pullrequests/{}", self.id)),
            number: self.id,
            url: printable(self.links.html.href),
            state,
            title: printable(self.title),
            author: who(self.author),
            base: tip(self.destination),
            head: tip(self.source),
            created: moment(&self.created_on)?,
            updated: moment(&self.updated_on)?,
            labels: Vec::new(),
            comments: self.comment_count,
            standing: Some(standing),
        })
    }
}

impl Participant {
    pub(super) fn rejected(&self) -> bool {
        self.state.as_deref() == Some("changes_requested")
    }
}
