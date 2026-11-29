//! Where pull requests stand with their reviewers and their checks, asked a few at a time, all at once.

use std::sync::mpsc::{Receiver, channel};
use std::thread;

use serde::Deserialize;

use crate::forgejo::client::within;
use crate::forgejo::{Client, Result, User, nullable, reported};
use crate::model::{CheckState, PullRequest, Repository, ReviewDecision, Standing};

const GROUP: usize = 5;

#[derive(Deserialize)]
pub(super) struct Combined {
    #[serde(default)]
    pub state: String,
    #[serde(default, deserialize_with = "nullable")]
    pub statuses: Vec<Status>,
}

#[derive(Deserialize)]
pub(super) struct Status {
    #[serde(default)]
    pub context: String,
    #[serde(default, rename = "status")]
    pub state: String,
    #[serde(default, deserialize_with = "nullable")]
    pub target_url: String,
}

#[derive(Deserialize)]
pub(super) struct Reviewed {
    pub id: u64,
    pub user: Option<User>,
    #[serde(default)]
    pub state: String,
    #[serde(default, deserialize_with = "nullable")]
    pub body: String,
    #[serde(default)]
    pub submitted_at: Option<String>,
    #[serde(default)]
    pub dismissed: bool,
    #[serde(default)]
    pub comments_count: usize,
}

impl Client {
    pub fn standings(
        &self,
        repository: &Repository,
        pull_requests: &[PullRequest],
    ) -> Receiver<Result<Vec<(String, Standing)>>> {
        let (sender, answers) = channel();
        for group in pull_requests.chunks(GROUP) {
            let client = self.clone();
            let repository = repository.clone();
            let group = group.to_vec();
            let sender = sender.clone();
            thread::spawn(move || {
                let stood = group
                    .iter()
                    .map(|pull_request| {
                        let standing = client.standing_of(&repository, pull_request)?;
                        Ok((pull_request.id.clone(), standing))
                    })
                    .collect();
                let _ = sender.send(stood);
            });
        }

        answers
    }

    fn standing_of(&self, repository: &Repository, pull_request: &PullRequest) -> Result<Standing> {
        let checks = self.combined(repository, &pull_request.head.commit)?;
        let reviews = self.reviews(repository, pull_request.number)?;

        Ok(Standing {
            review_decision: decision(&reviews),
            checks: reported(&checks.state),
            ..pull_request.standing.clone().unwrap_or_default()
        })
    }

    pub(super) fn combined(&self, repository: &Repository, commit: &str) -> Result<Combined> {
        self.get(&within(repository, &format!("/commits/{commit}/status")), &[])
    }

    pub(super) fn reviews(&self, repository: &Repository, number: u64) -> Result<Vec<Reviewed>> {
        self.every(&within(repository, &format!("/pulls/{number}/reviews")))
    }
}

impl Status {
    pub(super) fn check(&self) -> CheckState {
        reported(&self.state).unwrap_or_default()
    }
}

pub(super) fn opinions(reviews: &[Reviewed]) -> Vec<&Reviewed> {
    let mut latest: Vec<&Reviewed> = Vec::new();
    for review in reviews {
        if review.dismissed || !matches!(review.state.as_str(), "APPROVED" | "REQUEST_CHANGES") {
            continue;
        }
        let login = |review: &Reviewed| review.user.as_ref().map(|user| user.login.clone());
        latest.retain(|earlier| login(earlier) != login(review));
        latest.push(review);
    }

    latest
}

fn decision(reviews: &[Reviewed]) -> Option<ReviewDecision> {
    let opinions = opinions(reviews);
    if opinions.iter().any(|review| review.state == "REQUEST_CHANGES") {
        return Some(ReviewDecision::ChangesRequested);
    }

    (!opinions.is_empty()).then_some(ReviewDecision::Approved)
}
