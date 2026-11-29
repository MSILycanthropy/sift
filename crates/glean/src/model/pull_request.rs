//! A pull request: the row it gets in a list, and everything loaded when it is opened.

use hue::Rgb;
use jiff::Timestamp;

use crate::model::{Activity, Check, CheckState, Reviewer, Role, Thread};

/// Where a pull request stands. A draft is open but not yet asking for review.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum State {
    Draft,
    #[default]
    Open,
    Closed,
    Merged,
}

/// What the reviews add up to, in a repository that requires them.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum ReviewDecision {
    #[default]
    ReviewRequired,
    Approved,
    ChangesRequested,
}

/// Whether the pull request merges cleanly into its base as it stands. A forge
/// works this out in the background, so it can be unknown for a while.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum Mergeability {
    #[default]
    Unknown,
    Clean,
    Conflicting,
}

/// What stands between a pull request and its base, as its forge sums it up.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum Readiness {
    #[default]
    Unknown,
    Clean,
    Blocked,
    Behind,
    Conflicting,
    Unstable,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum MergeMethod {
    #[default]
    Merge,
    Squash,
    Rebase,
}

/// How a review lands when it is submitted.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum Verdict {
    #[default]
    Comment,
    Approve,
    RequestChanges,
}

/// Which of a repository's pull requests a list shows.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum Filter {
    #[default]
    Open,
    Mine,
    ReviewRequested,
    Drafts,
    Closed,
}

impl Filter {
    pub const ALL: [Self; 5] =
        [Self::Open, Self::Mine, Self::ReviewRequested, Self::Drafts, Self::Closed];
}

/// How many pull requests each filter holds.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub struct Counts {
    pub open: usize,
    pub mine: usize,
    pub review_requested: usize,
    pub drafts: usize,
    pub closed: usize,
}

impl Counts {
    pub const fn of(&self, filter: Filter) -> usize {
        match filter {
            Filter::Open => self.open,
            Filter::Mine => self.mine,
            Filter::ReviewRequested => self.review_requested,
            Filter::Drafts => self.drafts,
            Filter::Closed => self.closed,
        }
    }
}

/// A branch, and the commit it pointed at when it was read.
#[derive(Clone, Debug, Default, PartialEq, Eq, Hash)]
pub struct Branch {
    pub name: String,
    pub commit: String,
}

/// A label, and the colour its repository gave it.
#[derive(Clone, Debug, Default, PartialEq, Eq, Hash)]
pub struct Label {
    pub name: String,
    pub color: Rgb,
}

/// A pull request as a list shows it. Its standing is slow for a forge to work
/// out, so it arrives after the row, and is `None` until then.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct PullRequest {
    pub id: String,
    pub number: u64,
    pub url: String,
    pub title: String,
    pub author: String,
    pub state: State,
    pub base: Branch,
    pub head: Branch,
    pub created: Timestamp,
    pub updated: Timestamp,
    pub labels: Vec<Label>,
    pub comments: usize,
    pub standing: Option<Standing>,
}

/// Where a pull request stands with its reviewers, its checks, and its base.
#[derive(Clone, Debug, Default, PartialEq, Eq, Hash)]
pub struct Standing {
    pub review_decision: Option<ReviewDecision>,
    pub checks: Option<CheckState>,
    pub mergeability: Mergeability,
    pub requested_reviewers: Vec<String>,
    pub added: usize,
    pub removed: usize,
    pub changed_files: usize,
}

/// Everything about a pull request beyond its row in a list, loaded when it is opened.
#[derive(Clone, Debug, Default, PartialEq, Eq, Hash)]
pub struct Details {
    pub body: String,
    pub role: Role,
    pub pending: Option<String>,
    pub timeline: Vec<Activity>,
    pub threads: Vec<Thread>,
    pub reviewers: Vec<Reviewer>,
    pub assignees: Vec<String>,
    pub participants: Vec<String>,
    pub checks: Vec<Check>,
    pub merge_methods: Vec<MergeMethod>,
    pub state: Option<State>,
    pub auto_merge: Option<MergeMethod>,
    pub auto_merge_allowed: bool,
    pub readiness: Readiness,
    pub can_bypass: bool,
}
