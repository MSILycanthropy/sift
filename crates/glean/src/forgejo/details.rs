//! Everything about one pull request beyond its row: its body, its timeline, its threads and its checks.

use std::path::PathBuf;

use jiff::Timestamp;
use serde::Deserialize;
use sift::diff::Side;

use crate::forgejo::client::within;
use crate::forgejo::pull_requests::Pull;
use crate::forgejo::standings::{Combined, Reviewed, opinions};
use crate::forgejo::{Client, Error, Result, User, moment, nullable, printable, prose, who};
use crate::model::{
    Activity, Change, ChangeKind, Check, Comment, Commit, Details, MergeMethod, Mergeability,
    Placement, Readiness, Repository, Review, ReviewState, Reviewer, Role, State, Thread,
};

pub(super) const DRAFTS: [&str; 2] = ["wip:", "[wip]"];

#[derive(Deserialize)]
struct Hosted {
    #[serde(default)]
    allow_merge_commits: bool,
    #[serde(default)]
    allow_squash_merge: bool,
    #[serde(default)]
    allow_rebase: bool,
    #[serde(default)]
    default_merge_style: String,
    #[serde(default)]
    permissions: Option<Allowed>,
}

#[derive(Deserialize)]
struct Allowed {
    #[serde(default)]
    admin: bool,
}

#[derive(Deserialize)]
#[expect(
    clippy::struct_excessive_bools,
    reason = "the shape of Forgejo's answer, one flag a field"
)]
struct Rule {
    #[serde(default, rename = "rule_name", deserialize_with = "nullable")]
    pattern: String,
    #[serde(default, rename = "branch_name", deserialize_with = "nullable")]
    branch: String,
    #[serde(default)]
    required_approvals: usize,
    #[serde(default)]
    block_on_rejected_reviews: bool,
    #[serde(default)]
    block_on_official_review_requests: bool,
    #[serde(default)]
    enable_status_check: bool,
    #[serde(default, deserialize_with = "nullable")]
    status_check_contexts: Vec<String>,
    #[serde(default)]
    apply_to_admins: bool,
}

#[derive(Deserialize)]
struct Entry {
    id: u64,
    #[serde(rename = "type")]
    kind: String,
    user: Option<User>,
    #[serde(default, deserialize_with = "nullable")]
    body: String,
    created_at: String,
    #[serde(default, deserialize_with = "nullable")]
    updated_at: String,
    #[serde(default, deserialize_with = "nullable")]
    old_title: String,
    #[serde(default, deserialize_with = "nullable")]
    new_title: String,
    #[serde(default)]
    assignee: Option<User>,
}

#[derive(Deserialize)]
struct Pushed {
    #[serde(default)]
    is_force_push: bool,
}

#[derive(Deserialize)]
struct Written {
    sha: String,
    commit: Message,
    author: Option<User>,
}

#[derive(Deserialize)]
struct Message {
    #[serde(default)]
    message: String,
    author: Signature,
}

#[derive(Deserialize)]
struct Signature {
    #[serde(default)]
    name: String,
    date: String,
}

#[derive(Deserialize)]
pub(super) struct Remark {
    id: u64,
    #[serde(default, deserialize_with = "nullable")]
    body: String,
    pub path: String,
    #[serde(default)]
    pub position: usize,
    #[serde(default)]
    pub original_position: usize,
    #[serde(default, deserialize_with = "nullable")]
    diff_hunk: String,
    #[serde(default)]
    resolver: Option<User>,
    user: Option<User>,
    created_at: String,
    #[serde(default, deserialize_with = "nullable")]
    updated_at: String,
}

impl Client {
    pub fn details(&self, repository: &Repository, number: u64) -> Result<Details> {
        let place = within(repository, &format!("/pulls/{number}"));
        let pull: Pull = self.get(&place, &[])?;
        let hosted: Hosted = self.get(&within(repository, ""), &[])?;
        let reviews = self.reviews(repository, number)?;
        let entries: Vec<Entry> =
            self.every(&within(repository, &format!("/issues/{number}/timeline")))?;
        let commits: Vec<Written> =
            self.every(&within(repository, &format!("/pulls/{number}/commits")))?;
        let checks = self.combined(repository, &pull.head.sha)?;
        let threads = self.threads(&place, &reviews)?;
        let rule = self.rule(repository, &pull.base.name)?;

        let state = pull.state();
        let held = rule.as_ref().is_some_and(|rule| {
            rule.holds(&reviews, &checks, !pull.requested_reviewers.is_empty())
        });
        let readiness = match pull.mergeability() {
            Mergeability::Conflicting => Readiness::Conflicting,
            Mergeability::Clean if held => Readiness::Blocked,
            Mergeability::Clean => Readiness::Clean,
            Mergeability::Unknown => Readiness::Unknown,
        };
        let admin = hosted.permissions.as_ref().is_some_and(|allowed| allowed.admin);
        let can_bypass = admin && rule.is_some_and(|rule| !rule.apply_to_admins);
        let queued = entries.iter().rfind(|entry| {
            entry.kind.starts_with("pull_") && entry.kind.ends_with("scheduled_merge")
        });
        let queued = state == State::Open
            && queued.is_some_and(|entry| entry.kind == "pull_scheduled_merge");

        let mut timeline = Vec::new();
        for entry in entries {
            timeline.extend(entry.into_model(repository)?);
        }
        for review in &reviews {
            timeline.extend(submitted(&place, review)?);
        }
        for commit in commits {
            timeline.push(commit.into_model()?);
        }
        timeline.sort_by_key(|(at, _)| *at);

        let (merge_methods, auto_merge) = hosted.landing(queued);
        let mine = |review: &&Reviewed| {
            review.state == "PENDING"
                && review.user.as_ref().map(|user| &user.login) == self.viewer.as_ref()
        };
        let reviewed = opinions(&reviews).into_iter().map(|review| Reviewer {
            login: review
                .user
                .as_ref()
                .map_or_else(String::new, |user| printable(user.login.clone())),
            state: Some(review_state(&review.state)),
        });
        let awaited = pull
            .requested_reviewers
            .into_iter()
            .map(|reviewer| Reviewer { login: printable(reviewer.login), state: None });
        let mut participants = vec![who(pull.user)];
        for (_, activity) in &timeline {
            if let Activity::Comment(comment) = activity
                && !participants.contains(&comment.author)
            {
                participants.push(comment.author.clone());
            }
        }

        Ok(Details {
            body: prose(pull.body),
            role: Role::None,
            pending: reviews
                .iter()
                .find(mine)
                .map(|review| format!("{place}/reviews/{}", review.id)),
            reviewers: reviewed.chain(awaited).collect(),
            timeline: timeline.into_iter().map(|(_, activity)| activity).collect(),
            threads,
            assignees: pull.assignees.into_iter().map(|user| printable(user.login)).collect(),
            participants,
            checks: checks
                .statuses
                .into_iter()
                .map(|status| Check {
                    state: status.check(),
                    name: printable(status.context),
                    url: Some(status.target_url).filter(|url| !url.is_empty()),
                    ..Check::default()
                })
                .collect(),
            merge_methods,
            state: Some(state),
            auto_merge,
            auto_merge_allowed: state == State::Open && readiness != Readiness::Conflicting,
            readiness,
            can_bypass,
        })
    }

    fn rule(&self, repository: &Repository, base: &str) -> Result<Option<Rule>> {
        if self.token.is_none() {
            return Ok(None);
        }
        let rules: Vec<Rule> = match self.every(&within(repository, "/branch_protections")) {
            Ok(rules) => rules,
            Err(Error::NotFound(_) | Error::Status { status: 403, .. }) => Vec::new(),
            Err(error) => return Err(error),
        };

        Ok(rules.into_iter().find(|rule| {
            let pattern = if rule.pattern.is_empty() { &rule.branch } else { &rule.pattern };
            matches(pattern, base)
        }))
    }

    fn threads(&self, place: &str, reviews: &[Reviewed]) -> Result<Vec<Thread>> {
        let mut remarks = Vec::new();
        for review in reviews.iter().filter(|review| review.comments_count > 0) {
            let within = format!("{place}/reviews/{}", review.id);
            let said: Vec<Remark> = self.every(&format!("{within}/comments"))?;
            for remark in said {
                let at = moment(&remark.created_at)?;
                remarks.push((at, review, within.clone(), remark));
            }
        }
        remarks.sort_by_key(|(at, ..)| *at);

        let mut threads: Vec<Thread> = Vec::new();
        for (at, review, within, remark) in remarks {
            let path = PathBuf::from(printable(remark.path));
            let placement = if remark.position > 0 {
                Placement::Lines { side: Side::New, lines: remark.position..=remark.position }
            } else if remark.original_position > 0 {
                let line = remark.original_position;
                Placement::Lines { side: Side::Old, lines: line..=line }
            } else {
                Placement::File
            };
            let comment = Comment {
                id: format!("{within}/comments/{}", remark.id),
                author: who(remark.user),
                role: Role::None,
                body: prose(remark.body),
                created: at,
                edited: !remark.updated_at.is_empty() && remark.updated_at != remark.created_at,
                pending: review.state == "PENDING",
            };
            let same = |thread: &&mut Thread| thread.path == path && thread.placement == placement;
            match threads.iter_mut().find(same) {
                Some(thread) => thread.comments.push(comment),
                None => threads.push(Thread {
                    id: comment.id.clone(),
                    review: Some(within),
                    path,
                    placement,
                    excerpt: prose(remark.diff_hunk),
                    comments: vec![comment],
                    resolved: remark.resolver.is_some(),
                }),
            }
        }

        Ok(threads)
    }
}

impl Hosted {
    fn landing(&self, queued: bool) -> (Vec<MergeMethod>, Option<MergeMethod>) {
        let methods = [
            (self.allow_merge_commits, MergeMethod::Merge),
            (self.allow_squash_merge, MergeMethod::Squash),
            (self.allow_rebase, MergeMethod::Rebase),
        ];
        let methods: Vec<MergeMethod> =
            methods.into_iter().filter(|(allowed, _)| *allowed).map(|(_, method)| method).collect();
        let usual = match self.default_merge_style.as_str() {
            "squash" => MergeMethod::Squash,
            "rebase" | "rebase-merge" => MergeMethod::Rebase,
            _ => MergeMethod::Merge,
        };
        let usual =
            if methods.contains(&usual) { usual } else { *methods.first().unwrap_or(&usual) };

        (methods, queued.then_some(usual))
    }
}

impl Rule {
    fn holds(&self, reviews: &[Reviewed], checks: &Combined, awaited: bool) -> bool {
        let opinions = opinions(reviews);
        let approvals = opinions.iter().filter(|review| review.state == "APPROVED").count();
        let rejected = opinions.len() > approvals;
        let passed = |pattern: &String| {
            let mut reported = checks
                .statuses
                .iter()
                .filter(|status| matches(pattern, &status.context))
                .peekable();
            reported.peek().is_some() && reported.all(|status| status.state == "success")
        };

        approvals < self.required_approvals
            || (self.block_on_rejected_reviews && rejected)
            || (self.block_on_official_review_requests && awaited)
            || (self.enable_status_check && !self.status_check_contexts.iter().all(passed))
    }
}

fn matches(pattern: &str, name: &str) -> bool {
    match pattern.split_once('*') {
        None => pattern == name,
        Some((before, after)) => {
            let after = after.trim_start_matches('*');
            name.strip_prefix(before).is_some_and(|rest| {
                (0..=rest.len())
                    .filter(|at| rest.is_char_boundary(*at))
                    .any(|at| matches(after, &rest[at..]))
            })
        }
    }
}

impl Entry {
    fn into_model(self, repository: &Repository) -> Result<Option<(Timestamp, Activity)>> {
        let at = moment(&self.created_at)?;
        let kind = match self.kind.as_str() {
            "comment" => {
                let comment = Comment {
                    id: within(repository, &format!("/issues/comments/{}", self.id)),
                    author: who(self.user),
                    role: Role::None,
                    body: prose(self.body),
                    created: at,
                    edited: !self.updated_at.is_empty() && self.updated_at != self.created_at,
                    pending: false,
                };
                return Ok(Some((at, Activity::Comment(comment))));
            }
            "close" => ChangeKind::Closed,
            "reopen" => ChangeKind::Reopened,
            "merge_pull" => ChangeKind::Merged,
            "review_request" => ChangeKind::ReviewRequested {
                reviewer: self.assignee.map_or_else(String::new, |user| printable(user.login)),
            },
            "change_title" => match (draft(&self.old_title), draft(&self.new_title)) {
                (true, false) => ChangeKind::ReadyForReview,
                (false, true) => ChangeKind::ConvertedToDraft,
                _ => ChangeKind::Retitled {
                    from: printable(self.old_title),
                    to: printable(self.new_title),
                },
            },
            "pull_push" => {
                let forced = serde_json::from_str::<Pushed>(&self.body)
                    .is_ok_and(|pushed| pushed.is_force_push);
                if !forced {
                    return Ok(None);
                }
                ChangeKind::ForcePushed
            }
            _ => return Ok(None),
        };

        Ok(Some((at, Activity::Change(Change { actor: who(self.user), at, kind }))))
    }
}

impl Written {
    fn into_model(self) -> Result<(Timestamp, Activity)> {
        let at = moment(&self.commit.author.date)?;
        let author = match self.author {
            Some(user) => printable(user.login),
            None => printable(self.commit.author.name),
        };
        let headline = self.commit.message.lines().next().unwrap_or_default().to_owned();
        let commit = Commit {
            id: self.sha,
            headline: printable(headline),
            author,
            created: at,
            checks: None,
        };

        Ok((at, Activity::Commit(commit)))
    }
}

fn submitted(place: &str, review: &Reviewed) -> Result<Option<(Timestamp, Activity)>> {
    let (Some(at), "APPROVED" | "REQUEST_CHANGES" | "COMMENT") =
        (review.submitted_at.as_deref(), review.state.as_str())
    else {
        return Ok(None);
    };
    let at = moment(at)?;
    let author = review.user.as_ref().map(|user| User { login: user.login.clone() });
    let review = Review {
        id: format!("{place}/reviews/{}", review.id),
        author: who(author),
        state: if review.dismissed { ReviewState::Dismissed } else { review_state(&review.state) },
        body: prose(review.body.clone()),
        submitted: Some(at),
    };

    Ok(Some((at, Activity::Review(review))))
}

fn review_state(state: &str) -> ReviewState {
    match state {
        "APPROVED" => ReviewState::Approved,
        "REQUEST_CHANGES" => ReviewState::ChangesRequested,
        "PENDING" => ReviewState::Pending,
        _ => ReviewState::Commented,
    }
}

pub(super) fn draft(title: &str) -> bool {
    let title = title.trim_start().to_ascii_lowercase();
    DRAFTS.iter().any(|prefix| title.starts_with(prefix))
}
