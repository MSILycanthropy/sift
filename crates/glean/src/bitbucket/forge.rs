//! Bitbucket Cloud as one of the forges Glean speaks to: what it can read answered by its client, and every write refused for now.

use std::ops::RangeInclusive;
use std::path::{Path, PathBuf};
use std::sync::mpsc::{Receiver, channel};
use std::thread;
use std::time::Duration;

use serde::Deserialize;
use sift::diff::Side;

use crate::bitbucket::client::within;
use crate::bitbucket::{self, Client, Sign};
use crate::fetch::{self, Login};
use crate::forge::{Cursor, Error, Features, Forge, Page, Result};
use crate::model::{
    Counts, Details, Filter, MergeMethod, PullRequest, Repository, Standing, Verdict,
};

const API_TOKEN: &str = "x-bitbucket-api-token-auth";
const ACCESS_TOKEN: &str = "x-token-auth";
const KEEP: Duration = Duration::from_hours(1);

#[derive(Deserialize)]
struct Full {
    hash: String,
}

fn refused() -> Result<()> {
    Err(bitbucket::Error::ReadOnly.into())
}

impl Client {
    fn full(&self, repository: &Repository, commit: &str) -> bitbucket::Result<String> {
        let query = [("fields", "hash".to_owned())];
        let full: Full =
            self.kept(&within(repository, &format!("/commit/{commit}")), &query, KEEP)?;

        Ok(full.hash)
    }
}

impl Forge for Client {
    fn features(&self) -> Features {
        let filters = match self.viewer {
            Some(_) => Filter::ALL.to_vec(),
            None => vec![Filter::Open, Filter::Drafts, Filter::Closed],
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
        _repository: &Repository,
        pull_requests: &[PullRequest],
    ) -> Receiver<Result<Vec<(String, Standing)>>> {
        let found = Self::standings(self, pull_requests);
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
        let base = self.full(repository, &pull_request.base.commit)?;
        let head = self.full(repository, &pull_request.head.commit)?;
        let url = format!("{}/{repository}.git", self.host);
        let login = self.sign.clone().map(|sign| match sign {
            Sign::Token(password) => Login { username: ACCESS_TOKEN.to_owned(), password },
            Sign::Account { token, .. } => {
                Login { username: API_TOKEN.to_owned(), password: token }
            }
        });

        Ok(fetch::commits(clone, &url, &[&base, &head], login).map_err(bitbucket::Error::Fetch)?)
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

    fn edit(&self, _comment: &str, _threaded: bool, _body: &str) -> Result<()> {
        refused()
    }

    fn delete(&self, _comment: &str, _threaded: bool) -> Result<()> {
        refused()
    }

    fn merge(
        &self,
        _pull_request: &PullRequest,
        _method: MergeMethod,
        _bypass: bool,
    ) -> Result<()> {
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
