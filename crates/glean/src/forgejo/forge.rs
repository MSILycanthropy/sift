//! Forgejo as one of the forges Glean speaks to: what it can read answered by its client, and every write refused for now.

use std::ops::RangeInclusive;
use std::path::{Path, PathBuf};
use std::sync::mpsc::{Receiver, channel};
use std::thread;

use sift::diff::Side;

use crate::fetch::{self, Login};
use crate::forge::{Cursor, Error, Features, Forge, Page, Result};
use crate::forgejo::{self, Client};
use crate::model::{
    Counts, Details, Filter, MergeMethod, PullRequest, Repository, Standing, Verdict,
};

const USERNAME: &str = "glean";

fn refused() -> Result<()> {
    Err(forgejo::Error::ReadOnly.into())
}

impl Forge for Client {
    fn features(&self) -> Features {
        let filters = match self.viewer {
            Some(_) => vec![Filter::Open, Filter::Mine, Filter::Closed],
            None => vec![Filter::Open, Filter::Closed],
        };

        Features::of([], filters)
    }

    fn pull_requests(
        &self,
        repository: &Repository,
        filter: Filter,
        rows: usize,
        after: Option<&Cursor>,
    ) -> Result<Page> {
        Ok(Self::pull_requests(self, repository, filter, rows, after)?)
    }

    fn standings(
        &self,
        repository: &Repository,
        pull_requests: &[PullRequest],
    ) -> Receiver<Result<Vec<(String, Standing)>>> {
        let found = Self::standings(self, repository, pull_requests);
        let (sender, answers) = channel();
        thread::spawn(move || {
            for answer in found {
                if sender.send(answer.map_err(Error::from)).is_err() {
                    return;
                }
            }
        });

        answers
    }

    fn counts(&self, repository: &Repository) -> Result<Counts> {
        Ok(Self::counts(self, repository)?)
    }

    fn details(&self, repository: &Repository, number: u64) -> Result<Details> {
        Ok(Self::details(self, repository, number)?)
    }

    fn viewed(&self, _repository: &Repository, _number: u64) -> Result<Vec<PathBuf>> {
        Ok(Vec::new())
    }

    fn fetch(
        &self,
        clone: &Path,
        repository: &Repository,
        pull_request: &PullRequest,
    ) -> Result<()> {
        let url = format!("{}/{repository}", self.address);
        let wanted = [pull_request.base.commit.as_str(), pull_request.head.commit.as_str()];
        let login =
            self.token.clone().map(|password| Login { username: USERNAME.to_owned(), password });

        Ok(fetch::commits(clone, &url, &wanted, login).map_err(forgejo::Error::Fetch)?)
    }

    fn mark(&self, _pull_request: &PullRequest, _path: &Path, _viewed: bool) -> Result<()> {
        refused()
    }

    fn comment(&self, _pull_request: &PullRequest, _body: &str) -> Result<()> {
        refused()
    }

    fn reply(&self, _thread: &str, _body: &str) -> Result<()> {
        refused()
    }

    fn resolve(&self, _thread: &str, _resolved: bool) -> Result<()> {
        refused()
    }

    fn thread(
        &self,
        _pull_request: &PullRequest,
        _path: &Path,
        _side: Side,
        _lines: &RangeInclusive<usize>,
        _body: &str,
        _pending: bool,
    ) -> Result<()> {
        refused()
    }

    fn review(
        &self,
        _pull_request: &PullRequest,
        _pending: Option<&str>,
        _verdict: Verdict,
        _body: &str,
    ) -> Result<()> {
        refused()
    }

    fn discard(&self, _review: &str) -> Result<()> {
        refused()
    }

    fn delete(&self, _comment: &str) -> Result<()> {
        refused()
    }

    fn merge(&self, _pull_request: &PullRequest, _method: MergeMethod) -> Result<()> {
        refused()
    }

    fn automerge(&self, _pull_request: &PullRequest, _method: Option<MergeMethod>) -> Result<()> {
        refused()
    }

    fn close(&self, _pull_request: &PullRequest, _closed: bool) -> Result<()> {
        refused()
    }

    fn draft(&self, _pull_request: &PullRequest, _draft: bool) -> Result<()> {
        refused()
    }
}
