//! Forgejo as one of the forges Glean speaks to: everything a forge is asked, answered by its client where Forgejo has an answer.

use std::ops::RangeInclusive;
use std::path::{Path, PathBuf};
use std::sync::mpsc::{Receiver, channel};
use std::thread;

use sift::diff::Side;

use crate::fetch::{self, Login};
use crate::forge::{Cursor, Error, Feature, Features, Forge, Page, Result};
use crate::forgejo::{self, Client};
use crate::model::{
    Counts, Details, Filter, MergeMethod, PullRequest, Repository, Standing, Verdict,
};

const USERNAME: &str = "glean";

impl Forge for Client {
    fn features(&self) -> Features {
        let filters = match self.viewer {
            Some(_) => vec![Filter::Open, Filter::Mine, Filter::Closed],
            None => vec![Filter::Open, Filter::Closed],
        };

        Features::of([Feature::Drafts, Feature::Reopen, Feature::RequestChanges], filters)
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
        Err(forgejo::Error::Unsupported.into())
    }

    fn comment(&self, pull_request: &PullRequest, body: &str) -> Result<()> {
        Ok(Self::comment(self, pull_request, body)?)
    }

    fn reply(&self, thread: &str, body: &str) -> Result<()> {
        Ok(Self::reply(self, thread, body)?)
    }

    fn resolve(&self, _thread: &str, _resolved: bool) -> Result<()> {
        Err(forgejo::Error::Unsupported.into())
    }

    fn thread(
        &self,
        pull_request: &PullRequest,
        path: &Path,
        side: Side,
        lines: &RangeInclusive<usize>,
        body: &str,
        pending: bool,
    ) -> Result<()> {
        Ok(Self::thread(self, pull_request, path, side, lines, body, pending)?)
    }

    fn review(
        &self,
        pull_request: &PullRequest,
        pending: Option<&str>,
        verdict: Verdict,
        body: &str,
    ) -> Result<()> {
        Ok(Self::review(self, pull_request, pending, verdict, body)?)
    }

    fn discard(&self, review: &str) -> Result<()> {
        Ok(Self::discard(self, review)?)
    }

    fn edit(&self, comment: &str, _threaded: bool, body: &str) -> Result<()> {
        Ok(Self::edit(self, comment, body)?)
    }

    fn delete(&self, comment: &str, _threaded: bool) -> Result<()> {
        Ok(Self::delete(self, comment)?)
    }

    fn merge(&self, pull_request: &PullRequest, method: MergeMethod, bypass: bool) -> Result<()> {
        Ok(Self::merge(self, pull_request, method, bypass)?)
    }

    fn automerge(&self, pull_request: &PullRequest, method: Option<MergeMethod>) -> Result<()> {
        Ok(Self::automerge(self, pull_request, method)?)
    }

    fn close(&self, pull_request: &PullRequest, closed: bool) -> Result<()> {
        Ok(Self::close(self, pull_request, closed)?)
    }

    fn draft(&self, pull_request: &PullRequest, draft: bool) -> Result<()> {
        Ok(Self::draft(self, pull_request, draft)?)
    }
}
