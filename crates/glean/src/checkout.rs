//! The clone Glean is run in, and a pull request's changes read out of it the way Sift reads any.

use std::path::{Path, PathBuf};

use sift::git::{Comparison, Content, FileChange, Snapshot};

use crate::model::{PullRequest, Remote, Repository};

#[derive(Debug, thiserror::Error)]
pub enum Error {
    #[error("no clone of {repository} in {directory}")]
    NotAClone { directory: PathBuf, repository: Repository },
    #[error(transparent)]
    Git(Box<sift::git::Error>),
}

impl From<sift::git::Error> for Error {
    fn from(error: sift::git::Error) -> Self {
        Self::Git(Box::new(error))
    }
}

pub type Result<T> = std::result::Result<T, Error>;

/// A clone of the repository on screen, found from the directory Glean was
/// started in.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct Checkout {
    root: PathBuf,
}

/// A pull request as Sift reviews it: what its head is compared against, the
/// files that changed, and every file its head holds.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Changes {
    pub comparison: Comparison,
    pub changes: Vec<FileChange>,
    pub files: Vec<PathBuf>,
}

impl Checkout {
    pub fn of(directory: &Path, repository: &Repository) -> Result<Self> {
        let unrelated = || Error::NotAClone {
            directory: directory.to_path_buf(),
            repository: repository.clone(),
        };
        let cloned = Remote::of(directory).map_err(|_| unrelated())?;
        if cloned.repository != *repository {
            return Err(unrelated());
        }
        let root = sift::git::Repository::discover(directory)?.workdir().to_path_buf();

        Ok(Self { root })
    }

    pub fn root(&self) -> &Path {
        &self.root
    }

    pub fn changes(&self, pull_request: &PullRequest) -> Result<Changes> {
        let repository = sift::git::Repository::discover(&self.root)?;
        let base = repository.merge_base(&pull_request.base.commit, &pull_request.head.commit)?;
        let head = Snapshot::Revision(pull_request.head.commit.clone());
        let comparison = Comparison { old: base, new: head };
        let changes = repository.changes(&comparison)?;
        let files = repository.files(&comparison)?;

        Ok(Changes { comparison, changes, files })
    }

    pub fn commit(&self, commit: &str) -> Result<Changes> {
        let repository = sift::git::Repository::discover(&self.root)?;
        let comparison =
            Comparison { old: format!("{commit}^"), new: Snapshot::Revision(commit.to_owned()) };
        let changes = repository.changes(&comparison)?;
        let files = repository.files(&comparison)?;

        Ok(Changes { comparison, changes, files })
    }

    pub fn file(&self, comparison: &Comparison, path: &Path) -> Result<Content> {
        Ok(sift::git::Repository::discover(&self.root)?.file(comparison, path)?)
    }
}
