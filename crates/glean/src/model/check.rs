//! What CI says about a pull request, job by job and as a whole.

use jiff::Timestamp;

/// Where a CI job stands, ordered from least to most urgent, so that a whole
/// run stands wherever its most urgent job does.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum CheckState {
    Skipped,
    Passed,
    #[default]
    Pending,
    Running,
    Cancelled,
    Failed,
}

/// One thing a job did, in the order it did it.
#[derive(Clone, Debug, Default, PartialEq, Eq, Hash)]
pub struct Step {
    pub number: u32,
    pub name: String,
    pub state: CheckState,
    pub started: Option<Timestamp>,
    pub completed: Option<Timestamp>,
}

/// How much an annotation matters, as the job that made it said.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum Severity {
    Notice,
    Warning,
    #[default]
    Failure,
}

/// Something a job pointed out about a line of a file.
#[derive(Clone, Debug, Default, PartialEq, Eq, Hash)]
pub struct Annotation {
    pub path: String,
    pub line: usize,
    pub title: Option<String>,
    pub message: String,
    pub severity: Severity,
}

/// One run of a workflow, which the jobs of that workflow share.
#[derive(Clone, Debug, Default, PartialEq, Eq, Hash)]
pub struct Run {
    pub id: String,
    pub number: u64,
    pub attempt: u64,
    pub event: String,
    pub actor: Option<String>,
    pub started: Option<Timestamp>,
    pub updated: Option<Timestamp>,
}

/// A file a run left behind.
#[derive(Clone, Debug, Default, PartialEq, Eq, Hash)]
pub struct Artifact {
    pub name: String,
    pub size: u64,
    pub digest: Option<String>,
    pub expired: bool,
}

/// One job CI ran on a pull request's head. `group` is the workflow or app it
/// ran under, and `job` is what its log is asked for by, where the forge keeps one.
#[derive(Clone, Debug, Default, PartialEq, Eq, Hash)]
pub struct Check {
    pub name: String,
    pub state: CheckState,
    pub url: Option<String>,
    pub group: Option<String>,
    pub summary: Option<String>,
    pub started: Option<Timestamp>,
    pub completed: Option<Timestamp>,
    pub job: Option<String>,
    pub run: Option<Run>,
    pub steps: Vec<Step>,
    pub annotations: Vec<Annotation>,
}

impl Check {
    pub fn rollup(checks: &[Self]) -> Option<CheckState> {
        checks.iter().map(|check| check.state).max()
    }
}
