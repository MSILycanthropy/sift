//! What Glean asks of any forge that hosts pull requests, and what a forge says it can do.

use std::collections::{BTreeMap, BTreeSet};
use std::ops::RangeInclusive;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::mpsc::Receiver;

use serde::{Deserialize, Serialize};
use sift::diff::Side;

use crate::model::{
    Artifact, Counts, Details, Filter, MergeMethod, PullRequest, Remote, Repository, Standing,
    Verdict,
};
use crate::{bitbucket, forgejo, github};

const CODEBERG: &str = "codeberg.org";
const BITBUCKET: &str = "bitbucket.org";

/// What went wrong asking a forge for something, in that forge's own words.
#[derive(Debug, thiserror::Error)]
pub enum Error {
    #[error(transparent)]
    GitHub(#[from] github::Error),
    #[error(transparent)]
    Forgejo(#[from] forgejo::Error),
    #[error(transparent)]
    Bitbucket(#[from] bitbucket::Error),
    #[error(
        "Glean cannot tell what forge {0} is: if it runs Forgejo, add \"{0}\" = \"forgejo\" under [forges] in config.toml"
    )]
    Unknown(String),
    #[error("Glean cannot do that on this forge")]
    Unsupported,
}

pub type Result<T> = std::result::Result<T, Error>;

/// Which forge a host runs, as `[forges]` in `config.toml` names it.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Deserialize, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Kind {
    GitHub,
    Forgejo,
    Bitbucket,
}

impl Kind {
    pub fn of(host: &str, chosen: &BTreeMap<String, Self>) -> Option<Self> {
        let known = match host {
            Remote::GITHUB => Some(Self::GitHub),
            CODEBERG => Some(Self::Forgejo),
            BITBUCKET => Some(Self::Bitbucket),
            _ => None,
        };

        chosen.get(host).copied().or(known)
    }
}

pub fn connect(remote: &Remote, chosen: &BTreeMap<String, Kind>) -> Result<Arc<dyn Forge>> {
    let address = format!("https://{}", remote.host);
    let kind = match Kind::of(&remote.host, chosen) {
        Some(kind) => kind,
        None if forgejo::Client::answers(&address) => Kind::Forgejo,
        None => return Err(Error::Unknown(remote.host.clone())),
    };

    Ok(match kind {
        Kind::GitHub => Arc::new(github::Client::signed_in()?),
        Kind::Forgejo => Arc::new(forgejo::Client::signed_in(&address)?),
        Kind::Bitbucket => Arc::new(bitbucket::Client::signed_in()?),
    })
}

/// Where the next page of a listing starts, in whatever form the forge that
/// made it reads back.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct Cursor(String);

impl Cursor {
    pub fn new(place: impl Into<String>) -> Self {
        Self(place.into())
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }
}

/// One page of a listing, who asked for it, and where the next one starts if
/// there is more.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct Page {
    pub pull_requests: Vec<PullRequest>,
    pub viewer: String,
    pub next: Option<Cursor>,
}

impl Page {
    pub const ROWS: usize = 20;
    pub const MOST: usize = 100;
}

/// Something a forge may or may not be able to do, which Glean offers only
/// where it can.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Feature {
    ResolveThreads,
    ViewedFiles,
    Drafts,
    Reopen,
    RequestChanges,
    Logs,
    Rerun,
}

impl Feature {
    pub const ALL: [Self; 7] = [
        Self::ResolveThreads,
        Self::ViewedFiles,
        Self::Drafts,
        Self::Reopen,
        Self::RequestChanges,
        Self::Logs,
        Self::Rerun,
    ];
}

/// Everything one forge can do: its features, and the filters its lists come in.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct Features {
    supported: BTreeSet<Feature>,
    filters: Vec<Filter>,
}

impl Features {
    pub fn of(
        supported: impl IntoIterator<Item = Feature>,
        filters: impl IntoIterator<Item = Filter>,
    ) -> Self {
        Self { supported: supported.into_iter().collect(), filters: filters.into_iter().collect() }
    }

    pub fn all() -> Self {
        Self::of(Feature::ALL, Filter::ALL)
    }

    #[must_use]
    pub fn without(mut self, feature: Feature) -> Self {
        self.supported.remove(&feature);

        self
    }

    #[must_use]
    pub fn listing(self, filters: impl IntoIterator<Item = Filter>) -> Self {
        Self { filters: filters.into_iter().collect(), ..self }
    }

    pub fn has(&self, feature: Feature) -> bool {
        self.supported.contains(&feature)
    }

    pub fn filters(&self) -> &[Filter] {
        &self.filters
    }

    pub fn binds(&self, command: &str) -> bool {
        match command {
            "resolve-thread" | "resolved-threads" => self.has(Feature::ResolveThreads),
            "convert-to-draft" => self.has(Feature::Drafts),
            _ => true,
        }
    }
}

/// A forge Glean is signed in to. Every call blocks until the forge answers,
/// so callers run it off the thread that draws.
pub trait Forge: Send + Sync {
    fn features(&self) -> Features;

    fn pull_requests(
        &self,
        repository: &Repository,
        filter: Filter,
        rows: usize,
        after: Option<&Cursor>,
    ) -> Result<Page>;

    fn standings(
        &self,
        repository: &Repository,
        pull_requests: &[PullRequest],
    ) -> Receiver<Result<Vec<(String, Standing)>>>;

    fn counts(&self, repository: &Repository) -> Result<Counts>;

    fn details(&self, repository: &Repository, number: u64) -> Result<Details>;

    fn viewed(&self, repository: &Repository, number: u64) -> Result<Vec<PathBuf>>;

    fn fetch(
        &self,
        clone: &Path,
        repository: &Repository,
        pull_request: &PullRequest,
    ) -> Result<()>;

    fn log(&self, _repository: &Repository, _job: &str) -> Result<String> {
        Err(Error::Unsupported)
    }

    fn artifacts(&self, _repository: &Repository, _run: &str) -> Result<Vec<Artifact>> {
        Ok(Vec::new())
    }

    fn rerun(&self, _repository: &Repository, _run: &str, _failed: bool) -> Result<()> {
        Err(Error::Unsupported)
    }

    fn mark(&self, pull_request: &PullRequest, path: &Path, viewed: bool) -> Result<()>;

    fn comment(&self, pull_request: &PullRequest, body: &str) -> Result<()>;

    fn reply(&self, thread: &str, body: &str) -> Result<()>;

    fn resolve(&self, thread: &str, resolved: bool) -> Result<()>;

    fn thread(
        &self,
        pull_request: &PullRequest,
        path: &Path,
        side: Side,
        lines: &RangeInclusive<usize>,
        body: &str,
        pending: bool,
    ) -> Result<()>;

    fn review(
        &self,
        pull_request: &PullRequest,
        pending: Option<&str>,
        verdict: Verdict,
        body: &str,
    ) -> Result<()>;

    fn discard(&self, review: &str) -> Result<()>;

    fn edit(&self, comment: &str, threaded: bool, body: &str) -> Result<()>;

    fn delete(&self, comment: &str, threaded: bool) -> Result<()>;

    fn merge(&self, pull_request: &PullRequest, method: MergeMethod, bypass: bool) -> Result<()>;

    fn automerge(&self, pull_request: &PullRequest, method: Option<MergeMethod>) -> Result<()>;

    fn close(&self, pull_request: &PullRequest, closed: bool) -> Result<()>;

    fn draft(&self, pull_request: &PullRequest, draft: bool) -> Result<()>;
}

pub(crate) fn printable(text: String) -> String {
    if text.chars().any(char::is_control) {
        return text.chars().filter(|character| !character.is_control()).collect();
    }

    text
}

pub(crate) fn prose(text: String) -> String {
    let harmless = |character: char| !character.is_control() || matches!(character, '\n' | '\t');
    if text.chars().all(harmless) {
        return text;
    }

    text.chars().filter(|character| harmless(*character)).collect()
}
