//! GitHub as one of the forges Glean speaks to: everything a forge is asked, answered by its client.

use std::ops::RangeInclusive;
use std::path::{Path, PathBuf};
use std::sync::mpsc::{Receiver, channel};
use std::thread;

use sift::diff::Side;

use crate::forge::{Cursor, Error, Features, Forge, Page, Result};
use crate::github::Client;
use crate::model::{
    Artifact, Counts, Details, Filter, MergeMethod, PullRequest, Repository, Standing, Verdict,
};

impl Forge for Client {
    fn features(&self) -> Features {
        Features::all()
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
        let ids: Vec<String> =
            pull_requests.iter().map(|pull_request| pull_request.id.clone()).collect();
        let found = Self::standings(self, &ids);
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

    fn viewed(&self, repository: &Repository, number: u64) -> Result<Vec<PathBuf>> {
        Ok(Self::viewed(self, repository, number)?)
    }

    fn fetch(
        &self,
        clone: &Path,
        repository: &Repository,
        pull_request: &PullRequest,
    ) -> Result<()> {
        Ok(Self::fetch(self, clone, repository, pull_request)?)
    }

    fn log(&self, repository: &Repository, job: &str) -> Result<String> {
        Ok(Self::log(self, repository, job)?)
    }

    fn artifacts(&self, repository: &Repository, run: &str) -> Result<Vec<Artifact>> {
        Ok(Self::artifacts(self, repository, run)?)
    }

    fn rerun(&self, repository: &Repository, run: &str, failed: bool) -> Result<()> {
        Ok(Self::rerun(self, repository, run, failed)?)
    }

    fn mark(&self, pull_request: &PullRequest, path: &Path, viewed: bool) -> Result<()> {
        Ok(Self::mark(self, pull_request, path, viewed)?)
    }

    fn comment(&self, pull_request: &PullRequest, body: &str) -> Result<()> {
        Ok(Self::comment(self, pull_request, body)?)
    }

    fn reply(&self, thread: &str, body: &str) -> Result<()> {
        Ok(Self::reply(self, thread, body)?)
    }

    fn resolve(&self, thread: &str, resolved: bool) -> Result<()> {
        Ok(Self::resolve(self, thread, resolved)?)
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

    fn edit(&self, comment: &str, threaded: bool, body: &str) -> Result<()> {
        Ok(Self::edit(self, comment, threaded, body)?)
    }

    fn delete(&self, comment: &str, threaded: bool) -> Result<()> {
        Ok(Self::delete(self, comment, threaded)?)
    }

    fn merge(&self, pull_request: &PullRequest, method: MergeMethod, _bypass: bool) -> Result<()> {
        Ok(Self::merge(self, pull_request, method)?)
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
