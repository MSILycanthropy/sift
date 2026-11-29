//! Everything about one pull request beyond its row: its description, its timeline, its threads and its checks.

use std::collections::HashMap;
use std::path::PathBuf;

use jiff::Timestamp;
use serde::Deserialize;
use sift::diff::Side;

use crate::bitbucket::client::within;
use crate::bitbucket::pull_requests::Pull;
use crate::bitbucket::{Account, Client, Paged, Result, moment, nullable, who};
use crate::forge::{printable, prose};
use crate::model::{
    Activity, Change, ChangeKind, Comment, Commit, Details, MergeMethod, Placement, Readiness,
    Repository, Review, ReviewState, Reviewer, Role, State, Thread,
};

const STRATEGIES: &str = "+destination.branch.merge_strategies";

#[derive(Deserialize)]
struct Entry {
    #[serde(default)]
    update: Option<Update>,
    #[serde(default)]
    approval: Option<Stamp>,
    #[serde(default)]
    changes_requested: Option<Stamp>,
}

#[derive(Deserialize)]
struct Update {
    #[serde(default)]
    state: String,
    #[serde(default)]
    draft: bool,
    date: String,
    author: Option<Account>,
    #[serde(default)]
    changes: Changes,
}

#[derive(Default, Deserialize)]
struct Changes {
    #[serde(default)]
    title: Option<Swap>,
    #[serde(default)]
    reviewers: Option<Roster>,
}

#[derive(Deserialize)]
struct Swap {
    #[serde(default, deserialize_with = "nullable")]
    old: String,
    #[serde(default, deserialize_with = "nullable")]
    new: String,
}

#[derive(Deserialize)]
struct Roster {
    #[serde(default, deserialize_with = "nullable")]
    added: Vec<Account>,
}

#[derive(Deserialize)]
struct Stamp {
    date: String,
    user: Option<Account>,
}

#[derive(Deserialize)]
struct Remark {
    id: u64,
    content: Text,
    user: Option<Account>,
    created_on: String,
    #[serde(default)]
    deleted: bool,
    #[serde(default)]
    pending: bool,
    #[serde(default)]
    inline: Option<Inline>,
    #[serde(default)]
    parent: Option<Parent>,
    #[serde(default)]
    resolution: Option<serde_json::Value>,
}

#[derive(Deserialize)]
struct Text {
    #[serde(default, deserialize_with = "nullable")]
    raw: String,
}

#[derive(Deserialize)]
struct Parent {
    id: u64,
}

#[derive(Deserialize)]
struct Inline {
    path: String,
    #[serde(default)]
    from: Option<usize>,
    #[serde(default)]
    to: Option<usize>,
    #[serde(default)]
    start_from: Option<usize>,
    #[serde(default)]
    start_to: Option<usize>,
    #[serde(default)]
    outdated: bool,
}

#[derive(Deserialize)]
struct Written {
    hash: String,
    date: String,
    #[serde(default, deserialize_with = "nullable")]
    message: String,
    #[serde(default)]
    author: Option<Signature>,
}

#[derive(Deserialize)]
struct Signature {
    #[serde(default, deserialize_with = "nullable")]
    raw: String,
    #[serde(default)]
    user: Option<Account>,
}

#[derive(Deserialize)]
struct Gate {
    #[serde(rename = "type", default)]
    kind: String,
    #[serde(default)]
    status: String,
    #[serde(default)]
    blocking: bool,
}

impl Client {
    pub fn details(&self, repository: &Repository, number: u64) -> Result<Details> {
        let place = within(repository, &format!("/pullrequests/{number}"));
        let pull: Pull = self.get(&place, &[("fields", STRATEGIES.to_owned())])?;
        let entries: Vec<Entry> = self.every(&format!("{place}/activity"))?;
        let remarks: Vec<Remark> = self.every(&format!("{place}/comments"))?;
        let commits: Vec<Written> = self.every(&format!("{place}/commits"))?;
        let checks = self.checks(&place)?;
        let state = pull.state();
        let readiness =
            if state == State::Open { self.readiness(&place) } else { Readiness::Unknown };

        let (said, threads) = discussed(&place, remarks)?;
        let mut timeline = changes(entries)?;
        timeline.extend(said);
        for commit in commits {
            timeline.push(commit.into_model()?);
        }
        timeline.sort_by_key(|(at, _)| *at);

        let reviewers = pull
            .reviewers()
            .map(|reviewer| Reviewer {
                login: who(reviewer.user.clone()),
                state: match (reviewer.approved, reviewer.rejected()) {
                    (true, _) => Some(ReviewState::Approved),
                    (_, true) => Some(ReviewState::ChangesRequested),
                    _ => None,
                },
            })
            .collect();
        let participants =
            pull.participants.iter().map(|participant| who(participant.user.clone())).collect();
        let merge_methods = [
            ("merge_commit", MergeMethod::Merge),
            ("squash", MergeMethod::Squash),
            ("rebase_merge", MergeMethod::Rebase),
        ];
        let offered = &pull.destination.branch.merge_strategies;
        let merge_methods = merge_methods
            .into_iter()
            .filter(|(name, _)| offered.iter().any(|strategy| strategy == name))
            .map(|(_, method)| method)
            .collect();

        Ok(Details {
            body: prose(pull.description),
            role: Role::None,
            pending: None,
            timeline: timeline.into_iter().map(|(_, activity)| activity).collect(),
            threads,
            reviewers,
            assignees: Vec::new(),
            participants,
            checks,
            merge_methods,
            state: Some(state),
            auto_merge: None,
            auto_merge_allowed: false,
            readiness,
            can_bypass: false,
        })
    }

    fn readiness(&self, place: &str) -> Readiness {
        let Ok(gates) = self.get::<Paged<Gate>>(&format!("{place}/mergeability/checks"), &[])
        else {
            return Readiness::Unknown;
        };
        let failed = |gate: &&Gate| gate.status == "FAILED";
        let personal = ["current_user_permission_check", "pullrequest_state_check"];
        if gates.values.iter().filter(failed).any(|gate| gate.kind == "git_mergeability_check") {
            Readiness::Conflicting
        } else if gates
            .values
            .iter()
            .any(|gate| gate.blocking && !personal.contains(&gate.kind.as_str()))
        {
            Readiness::Blocked
        } else {
            Readiness::Clean
        }
    }
}

fn changes(entries: Vec<Entry>) -> Result<Vec<(Timestamp, Activity)>> {
    let mut timeline = Vec::new();
    let mut updates = Vec::new();
    for entry in entries {
        let verdicts = [
            (entry.approval, ReviewState::Approved),
            (entry.changes_requested, ReviewState::ChangesRequested),
        ];
        for (stamp, state) in verdicts {
            let Some(stamp) = stamp else {
                continue;
            };
            let at = moment(&stamp.date)?;
            let author = who(stamp.user);
            let review = Review {
                id: format!("{author}@{}", stamp.date),
                author,
                state,
                body: String::new(),
                submitted: Some(at),
            };
            timeline.push((at, Activity::Review(review)));
        }
        if let Some(update) = entry.update {
            updates.push((moment(&update.date)?, update));
        }
    }

    updates.sort_by_key(|(at, _)| *at);
    let mut before: Option<(String, bool)> = None;
    for (at, update) in updates {
        let actor = who(update.author);
        let mut kinds = Vec::new();
        if let Some((state, draft)) = &before {
            match (state.as_str(), update.state.as_str()) {
                (was, now) if was == now => {}
                (_, "MERGED") => kinds.push(ChangeKind::Merged),
                (_, "OPEN") => kinds.push(ChangeKind::Reopened),
                _ => kinds.push(ChangeKind::Closed),
            }
            match (*draft, update.draft) {
                (true, false) => kinds.push(ChangeKind::ReadyForReview),
                (false, true) => kinds.push(ChangeKind::ConvertedToDraft),
                _ => {}
            }
        }
        if let Some(title) = update.changes.title {
            kinds.push(ChangeKind::Retitled {
                from: printable(title.old),
                to: printable(title.new),
            });
        }
        for reviewer in update.changes.reviewers.map_or_else(Vec::new, |roster| roster.added) {
            kinds.push(ChangeKind::ReviewRequested { reviewer: who(Some(reviewer)) });
        }
        before = Some((update.state, update.draft));
        for kind in kinds {
            timeline.push((at, Activity::Change(Change { actor: actor.clone(), at, kind })));
        }
    }

    Ok(timeline)
}

type Said = Vec<(Timestamp, Activity)>;

fn discussed(place: &str, remarks: Vec<Remark>) -> Result<(Said, Vec<Thread>)> {
    let mut dated = Vec::new();
    for remark in remarks.into_iter().filter(|remark| !remark.deleted) {
        dated.push((moment(&remark.created_on)?, remark));
    }
    dated.sort_by_key(|(at, _)| *at);

    let mut said = Vec::new();
    let mut threads: Vec<Thread> = Vec::new();
    let mut roots: HashMap<u64, usize> = HashMap::new();
    for (at, remark) in dated {
        let comment = Comment {
            id: format!("{place}/comments/{}", remark.id),
            author: who(remark.user),
            role: Role::None,
            body: prose(remark.content.raw),
            created: at,
            edited: false,
            pending: remark.pending,
        };
        let root = remark.parent.and_then(|parent| roots.get(&parent.id).copied());
        match (root, remark.inline) {
            (Some(root), _) => {
                roots.insert(remark.id, root);
                threads[root].comments.push(comment);
            }
            (None, Some(inline)) => {
                roots.insert(remark.id, threads.len());
                threads.push(Thread {
                    id: comment.id.clone(),
                    review: None,
                    path: PathBuf::from(printable(inline.path.clone())),
                    placement: inline.placement(),
                    excerpt: String::new(),
                    comments: vec![comment],
                    resolved: remark.resolution.is_some(),
                });
            }
            (None, None) => said.push((at, Activity::Comment(comment))),
        }
    }

    Ok((said, threads))
}

impl Inline {
    fn placement(&self) -> Placement {
        let (side, lines) = match (self.to, self.from) {
            (Some(to), _) => (Side::New, self.start_to.unwrap_or(to).min(to)..=to),
            (None, Some(from)) => (Side::Old, self.start_from.unwrap_or(from).min(from)..=from),
            (None, None) => return Placement::File,
        };
        if self.outdated {
            Placement::Outdated { side, lines }
        } else {
            Placement::Lines { side, lines }
        }
    }
}

impl Written {
    fn into_model(self) -> Result<(Timestamp, Activity)> {
        let at = moment(&self.date)?;
        let author = match self.author {
            Some(Signature { user: Some(user), .. }) => who(Some(user)),
            Some(Signature { raw, .. }) => {
                printable(raw.split('<').next().unwrap_or_default().trim().to_owned())
            }
            None => who(None),
        };
        let headline = self.message.lines().next().unwrap_or_default().to_owned();
        let commit = Commit {
            id: self.hash,
            headline: printable(headline),
            author,
            created: at,
            checks: None,
        };

        Ok((at, Activity::Commit(commit)))
    }
}
