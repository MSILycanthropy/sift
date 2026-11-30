//! Everything about one pull request beyond its row: its body, its timeline, its threads and its checks.

use std::path::PathBuf;

use jiff::Timestamp;
use serde::{Deserialize, Serialize};
use sift::diff::Side;

use crate::github::{Client, Error, Result, moment, printable};
use crate::model::{
    Activity, Annotation, Change, ChangeKind, Check, CheckState, Comment, Commit, Details,
    MergeMethod, Placement, Readiness, Repository, Review, ReviewState, Reviewer, Role, Run,
    Severity, State, Step, Thread,
};

const QUERY: &str = concat!(
    include_str!("details.graphql"),
    include_str!("entries.graphql"),
    include_str!("conversations.graphql"),
    include_str!("said.graphql"),
    include_str!("contexts.graphql"),
);

const CHECKS: &str = concat!(include_str!("checks.graphql"), include_str!("contexts.graphql"));

const TIMELINE: &str = concat!(include_str!("timeline.graphql"), include_str!("entries.graphql"));

const THREADS: &str = concat!(
    include_str!("threads.graphql"),
    include_str!("conversations.graphql"),
    include_str!("said.graphql"),
);

const REPLIES: &str = concat!(include_str!("replies.graphql"), include_str!("said.graphql"));

const GHOST: &str = "ghost";

#[derive(Serialize)]
struct Variables<'repository> {
    owner: &'repository str,
    name: &'repository str,
    number: u64,
}

#[derive(Serialize)]
struct Onward<'repository> {
    owner: &'repository str,
    name: &'repository str,
    number: u64,
    after: String,
}

#[derive(Deserialize)]
struct Data {
    repository: Hosted,
}

#[derive(Deserialize)]
struct Continued {
    repository: Resumed,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Resumed {
    pull_request: Option<Rest>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Rest {
    timeline_items: Option<Paged<Item>>,
    review_threads: Option<Paged<Conversation>>,
    commits: Option<Nodes<Pushed>>,
}

#[derive(Serialize)]
struct Within {
    id: String,
    after: String,
}

#[derive(Deserialize)]
struct Replied {
    node: Option<Replies>,
}

#[derive(Deserialize)]
struct Replies {
    comments: Option<Paged<Said>>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Paged<Item> {
    #[serde(default)]
    page_info: PageInfo,
    nodes: Vec<Item>,
}

#[derive(Default, Deserialize)]
#[serde(rename_all = "camelCase")]
struct PageInfo {
    has_next_page: bool,
    end_cursor: Option<String>,
}

impl PageInfo {
    fn next(self) -> Option<String> {
        self.end_cursor.filter(|_| self.has_next_page)
    }
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
#[expect(clippy::struct_excessive_bools, reason = "the shape of GitHub's answer, one flag a field")]
struct Hosted {
    merge_commit_allowed: bool,
    squash_merge_allowed: bool,
    rebase_merge_allowed: bool,
    #[serde(default)]
    auto_merge_allowed: bool,
    pull_request: Option<Found>,
}

#[derive(Deserialize)]
struct Nodes<Item> {
    nodes: Vec<Item>,
}

#[derive(Deserialize)]
struct Login {
    login: String,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Queued {
    merge_method: String,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Found {
    body: String,
    #[serde(default)]
    state: Option<String>,
    #[serde(default)]
    is_draft: bool,
    #[serde(default)]
    merge_state_status: String,
    #[serde(default)]
    viewer_can_merge_as_admin: bool,
    #[serde(default)]
    viewer_can_enable_auto_merge: bool,
    #[serde(default)]
    auto_merge_request: Option<Queued>,
    #[serde(default)]
    reviews: Option<Nodes<Identified>>,
    #[serde(default)]
    author_association: String,
    assignees: Nodes<Login>,
    participants: Nodes<Login>,
    latest_opinionated_reviews: Nodes<Opinion>,
    review_requests: Nodes<Asked>,
    commits: Nodes<Pushed>,
    review_threads: Paged<Conversation>,
    timeline_items: Paged<Item>,
}

#[derive(Deserialize)]
struct Opinion {
    author: Option<Login>,
    state: String,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Asked {
    requested_reviewer: Option<Login>,
}

#[derive(Deserialize)]
struct Pushed {
    commit: Tip,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Tip {
    status_check_rollup: Option<Contexts>,
}

#[derive(Deserialize)]
struct Contexts {
    contexts: Paged<Reported>,
}

#[derive(Deserialize)]
#[serde(tag = "__typename", rename_all_fields = "camelCase")]
enum Reported {
    CheckRun(Box<Ran>),
    StatusContext {
        context: String,
        state: String,
        target_url: Option<String>,
        #[serde(default)]
        description: Option<String>,
        #[serde(default)]
        created_at: Option<String>,
    },
    #[serde(other)]
    Other,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Ran {
    name: String,
    status: String,
    conclusion: Option<String>,
    details_url: Option<String>,
    #[serde(default)]
    database_id: Option<u64>,
    #[serde(default)]
    started_at: Option<String>,
    #[serde(default)]
    completed_at: Option<String>,
    #[serde(default)]
    title: Option<String>,
    #[serde(default)]
    check_suite: Option<Suite>,
    #[serde(default)]
    steps: Option<Nodes<Stepped>>,
    #[serde(default)]
    annotations: Option<Nodes<Noted>>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Suite {
    app: Option<Named>,
    #[serde(default)]
    creator: Option<Login>,
    workflow_run: Option<Flowing>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Flowing {
    #[serde(default)]
    database_id: Option<u64>,
    #[serde(default)]
    run_number: u64,
    #[serde(default)]
    run_attempt: u64,
    #[serde(default)]
    event: String,
    #[serde(default)]
    created_at: Option<String>,
    #[serde(default)]
    updated_at: Option<String>,
    workflow: Named,
}

#[derive(Deserialize)]
struct Named {
    name: String,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Stepped {
    number: u32,
    name: String,
    status: String,
    conclusion: Option<String>,
    started_at: Option<String>,
    completed_at: Option<String>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Noted {
    path: String,
    #[serde(default)]
    title: Option<String>,
    message: String,
    #[serde(default)]
    annotation_level: Option<String>,
    location: Location,
}

#[derive(Deserialize)]
struct Location {
    start: Place,
}

#[derive(Deserialize)]
struct Place {
    line: usize,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Conversation {
    id: String,
    path: String,
    line: Option<usize>,
    start_line: Option<usize>,
    original_line: Option<usize>,
    original_start_line: Option<usize>,
    diff_side: String,
    subject_type: String,
    is_resolved: bool,
    is_outdated: bool,
    comments: Paged<Said>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Said {
    id: String,
    author: Option<Login>,
    body: String,
    created_at: String,
    last_edited_at: Option<String>,
    #[serde(default)]
    author_association: String,
    #[serde(default)]
    state: Option<String>,
    #[serde(default)]
    diff_hunk: String,
    #[serde(default)]
    pull_request_review: Option<Identified>,
}

#[derive(Deserialize)]
struct Identified {
    id: String,
}

#[derive(Deserialize)]
#[serde(tag = "__typename", rename_all_fields = "camelCase")]
enum Item {
    IssueComment(Said),
    PullRequestReview {
        id: String,
        author: Option<Login>,
        state: String,
        body: String,
        submitted_at: Option<String>,
    },
    PullRequestCommit {
        commit: Written,
    },
    ClosedEvent(Event),
    ReopenedEvent(Event),
    MergedEvent(Event),
    ReadyForReviewEvent(Event),
    ConvertToDraftEvent(Event),
    HeadRefForcePushedEvent(Event),
    ReviewRequestedEvent {
        actor: Option<Login>,
        created_at: String,
        requested_reviewer: Option<Login>,
    },
    RenamedTitleEvent {
        actor: Option<Login>,
        created_at: String,
        previous_title: String,
        current_title: String,
    },
    #[serde(other)]
    Other,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Event {
    actor: Option<Login>,
    created_at: String,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Written {
    oid: String,
    message_headline: String,
    authored_date: String,
    author: Option<Signature>,
    status_check_rollup: Option<Rollup>,
}

#[derive(Deserialize)]
struct Signature {
    name: Option<String>,
    user: Option<Login>,
}

#[derive(Deserialize)]
struct Rollup {
    state: String,
}

impl Client {
    pub fn details(&self, repository: &Repository, number: u64) -> Result<Details> {
        let variables = Variables { owner: &repository.owner, name: &repository.name, number };
        let data: Data = self.query(QUERY, variables)?;
        let hosted = data.repository;
        let methods = [
            (hosted.merge_commit_allowed, MergeMethod::Merge),
            (hosted.squash_merge_allowed, MergeMethod::Squash),
            (hosted.rebase_merge_allowed, MergeMethod::Rebase),
        ];
        let mut found = hosted.pull_request.ok_or_else(|| {
            Error::NotFound(format!("{repository} has no pull request #{number}"))
        })?;
        self.complete(repository, number, &mut found)?;

        let allowed = hosted.auto_merge_allowed && found.viewer_can_enable_auto_merge;
        let methods =
            methods.into_iter().filter(|(allowed, _)| *allowed).map(|(_, method)| method).collect();

        Ok(Details { auto_merge_allowed: allowed, ..found.into_model(methods)? })
    }
}

impl Client {
    fn complete(&self, repository: &Repository, number: u64, found: &mut Found) -> Result<()> {
        let mut after = std::mem::take(&mut found.timeline_items.page_info).next();
        while let Some(cursor) = after {
            let rest = self.onward(TIMELINE, repository, number, cursor)?;
            let Some(entries) = rest.and_then(|rest| rest.timeline_items) else {
                break;
            };
            found.timeline_items.nodes.extend(entries.nodes);
            after = entries.page_info.next();
        }

        let mut after = std::mem::take(&mut found.review_threads.page_info).next();
        while let Some(cursor) = after {
            let rest = self.onward(THREADS, repository, number, cursor)?;
            let Some(threads) = rest.and_then(|rest| rest.review_threads) else {
                break;
            };
            found.review_threads.nodes.extend(threads.nodes);
            after = threads.page_info.next();
        }

        let reported = |pushed: &mut Vec<Pushed>| {
            pushed.pop().and_then(|pushed| pushed.commit.status_check_rollup)
        };
        if let Some(rollup) = found
            .commits
            .nodes
            .last_mut()
            .and_then(|pushed| pushed.commit.status_check_rollup.as_mut())
        {
            let mut after = std::mem::take(&mut rollup.contexts.page_info).next();
            while let Some(cursor) = after {
                let rest = self.onward(CHECKS, repository, number, cursor)?;
                let Some(more) = rest
                    .and_then(|rest| rest.commits)
                    .and_then(|mut commits| reported(&mut commits.nodes))
                else {
                    break;
                };
                rollup.contexts.nodes.extend(more.contexts.nodes);
                after = more.contexts.page_info.next();
            }
        }

        for thread in &mut found.review_threads.nodes {
            let mut after = std::mem::take(&mut thread.comments.page_info).next();
            while let Some(cursor) = after {
                let within = Within { id: thread.id.clone(), after: cursor };
                let replied: Replied = self.query(REPLIES, within)?;
                let Some(comments) = replied.node.and_then(|replies| replies.comments) else {
                    break;
                };
                thread.comments.nodes.extend(comments.nodes);
                after = comments.page_info.next();
            }
        }

        Ok(())
    }

    fn onward(
        &self,
        query: &str,
        repository: &Repository,
        number: u64,
        after: String,
    ) -> Result<Option<Rest>> {
        let onward = Onward { owner: &repository.owner, name: &repository.name, number, after };
        let continued: Continued = self.query(query, onward)?;

        Ok(continued.repository.pull_request)
    }
}

impl Found {
    fn into_model(self, merge_methods: Vec<MergeMethod>) -> Result<Details> {
        let reviewed = self.latest_opinionated_reviews.nodes.into_iter().map(|opinion| Reviewer {
            login: who(opinion.author),
            state: Some(review_state(&opinion.state)),
        });
        let awaited = self
            .review_requests
            .nodes
            .into_iter()
            .filter_map(|asked| asked.requested_reviewer)
            .map(|reviewer| Reviewer { login: printable(reviewer.login), state: None });
        let checks = self
            .commits
            .nodes
            .into_iter()
            .next_back()
            .and_then(|pushed| pushed.commit.status_check_rollup)
            .map_or_else(Vec::new, |rollup| {
                rollup.contexts.nodes.into_iter().filter_map(Reported::into_model).collect()
            });

        let state = match (self.state.as_deref(), self.is_draft) {
            (Some("MERGED"), _) => Some(State::Merged),
            (Some("CLOSED"), _) => Some(State::Closed),
            (Some("OPEN"), true) => Some(State::Draft),
            (Some("OPEN"), false) => Some(State::Open),
            _ => None,
        };
        let auto_merge = self.auto_merge_request.map(|queued| match queued.merge_method.as_str() {
            "SQUASH" => MergeMethod::Squash,
            "REBASE" => MergeMethod::Rebase,
            _ => MergeMethod::Merge,
        });

        let readiness = match self.merge_state_status.as_str() {
            "CLEAN" | "HAS_HOOKS" => Readiness::Clean,
            "BLOCKED" => Readiness::Blocked,
            "BEHIND" => Readiness::Behind,
            "DIRTY" => Readiness::Conflicting,
            "UNSTABLE" => Readiness::Unstable,
            _ => Readiness::Unknown,
        };

        Ok(Details {
            state,
            auto_merge,
            auto_merge_allowed: false,
            readiness,
            can_bypass: self.viewer_can_merge_as_admin,
            pending: self
                .reviews
                .and_then(|reviews| reviews.nodes.into_iter().next())
                .map(|review| review.id),
            role: role(&self.author_association),
            body: printable_text(self.body),
            timeline: self
                .timeline_items
                .nodes
                .into_iter()
                .filter_map(Item::into_model)
                .collect::<Result<_>>()?,
            threads: self
                .review_threads
                .nodes
                .into_iter()
                .map(Conversation::into_model)
                .collect::<Result<_>>()?,
            reviewers: reviewed.chain(awaited).collect(),
            assignees: self
                .assignees
                .nodes
                .into_iter()
                .map(|login| printable(login.login))
                .collect(),
            participants: self
                .participants
                .nodes
                .into_iter()
                .map(|login| printable(login.login))
                .collect(),
            checks,
            merge_methods,
        })
    }
}

impl Reported {
    fn into_model(self) -> Option<Check> {
        match self {
            Self::CheckRun(ran) => Some(ran.into_model()),
            Self::StatusContext { context, state, target_url, description, created_at } => {
                Some(Check {
                    name: printable(context),
                    state: rolled(&state),
                    url: target_url,
                    summary: description.map(printable).filter(|said| !said.is_empty()),
                    completed: at(created_at),
                    ..Check::default()
                })
            }
            Self::Other => None,
        }
    }
}

impl Ran {
    fn into_model(self) -> Check {
        let suite = self.check_suite;
        let flowing = suite.as_ref().and_then(|suite| suite.workflow_run.as_ref());
        let job = flowing.and(self.database_id).map(|id| id.to_string());
        let actor = suite.as_ref().and_then(|suite| suite.creator.as_ref());
        let actor = actor.map(|creator| printable(creator.login.clone()));
        let run = flowing.and_then(|flowing| {
            Some(Run {
                id: flowing.database_id?.to_string(),
                number: flowing.run_number,
                attempt: flowing.run_attempt,
                event: printable(flowing.event.clone()),
                actor,
                started: at(flowing.created_at.clone()),
                updated: at(flowing.updated_at.clone()),
            })
        });
        let group = match suite {
            Some(Suite { workflow_run: Some(flowing), .. }) => Some(flowing.workflow.name),
            Some(Suite { app: Some(app), .. }) => Some(app.name),
            _ => None,
        };
        let steps = self.steps.map_or_else(Vec::new, |steps| steps.nodes);
        let annotations = self.annotations.map_or_else(Vec::new, |noted| noted.nodes);

        Check {
            name: printable(self.name),
            state: ran(&self.status, self.conclusion.as_deref()),
            url: self.details_url,
            group: group.map(printable),
            summary: self.title.map(printable).filter(|title| !title.is_empty()),
            started: at(self.started_at),
            completed: at(self.completed_at),
            job,
            run,
            steps: steps
                .into_iter()
                .map(|step| Step {
                    number: step.number,
                    name: printable(step.name),
                    state: ran(&step.status, step.conclusion.as_deref()),
                    started: at(step.started_at),
                    completed: at(step.completed_at),
                })
                .collect(),
            annotations: annotations
                .into_iter()
                .map(|noted| Annotation {
                    path: printable(noted.path),
                    line: noted.location.start.line,
                    title: noted.title.map(printable).filter(|title| !title.is_empty()),
                    message: printable_text(noted.message),
                    severity: match noted.annotation_level.as_deref() {
                        Some("NOTICE") => Severity::Notice,
                        Some("WARNING") => Severity::Warning,
                        _ => Severity::Failure,
                    },
                })
                .collect(),
        }
    }
}

fn ran(status: &str, conclusion: Option<&str>) -> CheckState {
    match (status, conclusion) {
        ("COMPLETED", Some("SUCCESS" | "NEUTRAL")) => CheckState::Passed,
        ("COMPLETED", Some("SKIPPED")) => CheckState::Skipped,
        ("COMPLETED", Some("CANCELLED")) => CheckState::Cancelled,
        ("COMPLETED", _) => CheckState::Failed,
        ("IN_PROGRESS", _) => CheckState::Running,
        _ => CheckState::Pending,
    }
}

fn at(moment: Option<String>) -> Option<Timestamp> {
    moment.and_then(|moment| moment.parse().ok())
}

impl Conversation {
    fn into_model(self) -> Result<Thread> {
        let side = if self.diff_side == "LEFT" { Side::Old } else { Side::New };
        let spanning = |last: Option<usize>, first: Option<usize>| {
            last.map(|last| first.unwrap_or(last).min(last)..=last)
        };
        let placement = match (
            self.subject_type.as_str(),
            self.is_outdated,
            spanning(self.line, self.start_line),
            spanning(self.original_line, self.original_start_line),
        ) {
            ("FILE", ..) | (_, _, None, None) => Placement::File,
            (_, false, Some(lines), _) => Placement::Lines { side, lines },
            (_, _, _, Some(lines)) | (_, true, Some(lines), None) => {
                Placement::Outdated { side, lines }
            }
        };
        let opening = self.comments.nodes.first();
        let review = opening.and_then(|said| said.pull_request_review.as_ref());
        let review = review.map(|review| review.id.clone());
        let excerpt =
            opening.map_or_else(String::new, |said| printable_text(said.diff_hunk.clone()));

        Ok(Thread {
            id: self.id,
            review,
            path: PathBuf::from(printable(self.path)),
            placement,
            excerpt,
            comments: self
                .comments
                .nodes
                .into_iter()
                .map(Said::into_model)
                .collect::<Result<_>>()?,
            resolved: self.is_resolved,
        })
    }
}

impl Said {
    fn into_model(self) -> Result<Comment> {
        Ok(Comment {
            id: self.id,
            author: who(self.author),
            role: role(&self.author_association),
            body: printable_text(self.body),
            created: moment(&self.created_at)?,
            edited: self.last_edited_at.is_some(),
            pending: self.state.as_deref() == Some("PENDING"),
        })
    }
}

impl Item {
    fn into_model(self) -> Option<Result<Activity>> {
        let changed = |event: Event, kind: ChangeKind| change(event.actor, &event.created_at, kind);
        Some(match self {
            Self::IssueComment(said) => said.into_model().map(Activity::Comment),
            Self::PullRequestReview { id, author, state, body, submitted_at } => {
                submitted_at.as_deref().map(moment).transpose().map(|submitted| {
                    Activity::Review(Review {
                        id,
                        author: who(author),
                        state: review_state(&state),
                        body: printable_text(body),
                        submitted,
                    })
                })
            }
            Self::PullRequestCommit { commit } => commit.into_model().map(Activity::Commit),
            Self::ClosedEvent(event) => changed(event, ChangeKind::Closed),
            Self::ReopenedEvent(event) => changed(event, ChangeKind::Reopened),
            Self::MergedEvent(event) => changed(event, ChangeKind::Merged),
            Self::ReadyForReviewEvent(event) => changed(event, ChangeKind::ReadyForReview),
            Self::ConvertToDraftEvent(event) => changed(event, ChangeKind::ConvertedToDraft),
            Self::HeadRefForcePushedEvent(event) => changed(event, ChangeKind::ForcePushed),
            Self::ReviewRequestedEvent { actor, created_at, requested_reviewer } => {
                let reviewer = requested_reviewer
                    .map_or_else(String::new, |reviewer| printable(reviewer.login));
                change(actor, &created_at, ChangeKind::ReviewRequested { reviewer })
            }
            Self::RenamedTitleEvent { actor, created_at, previous_title, current_title } => {
                let kind = ChangeKind::Retitled {
                    from: printable(previous_title),
                    to: printable(current_title),
                };
                change(actor, &created_at, kind)
            }
            Self::Other => return None,
        })
    }
}

impl Written {
    fn into_model(self) -> Result<Commit> {
        let author = self.author.map_or_else(
            || GHOST.to_owned(),
            |signature| match (signature.user, signature.name) {
                (Some(user), _) => printable(user.login),
                (None, Some(name)) => printable(name),
                (None, None) => GHOST.to_owned(),
            },
        );

        Ok(Commit {
            id: self.oid,
            headline: printable(self.message_headline),
            author,
            created: moment(&self.authored_date)?,
            checks: self.status_check_rollup.map(|rollup| rolled(&rollup.state)),
        })
    }
}

fn change(actor: Option<Login>, at: &str, kind: ChangeKind) -> Result<Activity> {
    Ok(Activity::Change(Change { actor: who(actor), at: moment(at)?, kind }))
}

fn who(login: Option<Login>) -> String {
    login.map_or_else(|| GHOST.to_owned(), |login| printable(login.login))
}

fn rolled(state: &str) -> CheckState {
    match state {
        "SUCCESS" => CheckState::Passed,
        "FAILURE" | "ERROR" => CheckState::Failed,
        _ => CheckState::Pending,
    }
}

fn review_state(state: &str) -> ReviewState {
    match state {
        "APPROVED" => ReviewState::Approved,
        "CHANGES_REQUESTED" => ReviewState::ChangesRequested,
        "DISMISSED" => ReviewState::Dismissed,
        "PENDING" => ReviewState::Pending,
        _ => ReviewState::Commented,
    }
}

fn role(association: &str) -> Role {
    match association {
        "OWNER" => Role::Owner,
        "MEMBER" => Role::Member,
        "COLLABORATOR" => Role::Collaborator,
        "CONTRIBUTOR" => Role::Contributor,
        _ => Role::None,
    }
}

fn printable_text(text: String) -> String {
    let harmless = |character: char| !character.is_control() || matches!(character, '\n' | '\t');
    if text.chars().all(harmless) {
        return text;
    }

    text.chars().filter(|character| harmless(*character)).collect()
}
