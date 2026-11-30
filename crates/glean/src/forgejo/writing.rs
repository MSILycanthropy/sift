//! What Glean says and settles on a pull request: comments, reviews, merging, closing, and the title prefix that makes a draft.

use std::ops::RangeInclusive;
use std::path::Path;

use reqwest::Method;
use serde::Serialize;
use sift::diff::Side;

use crate::forgejo::details::{DRAFTS, Remark, draft};
use crate::forgejo::{Client, Error, Result};
use crate::model::{MergeMethod, PullRequest, Verdict};

const DRAFT: &str = "WIP: ";
const HELD: &str = "Draft review";

#[derive(Serialize)]
struct Said<'body> {
    body: &'body str,
}

#[derive(Serialize)]
struct Placed<'body> {
    body: &'body str,
    path: String,
    new_position: usize,
    old_position: usize,
}

#[derive(Serialize)]
struct Judged<'body> {
    event: &'static str,
    body: &'body str,
    comments: Vec<Placed<'body>>,
}

#[derive(Serialize)]
struct Landed {
    #[serde(rename = "Do")]
    method: &'static str,
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    force_merge: bool,
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    merge_when_checks_succeed: bool,
}

fn named(method: MergeMethod) -> &'static str {
    match method {
        MergeMethod::Merge => "merge",
        MergeMethod::Squash => "squash",
        MergeMethod::Rebase => "rebase",
    }
}

#[derive(Serialize)]
struct Stated {
    state: &'static str,
}

#[derive(Serialize)]
struct Titled {
    title: String,
}

impl Client {
    pub fn comment(&self, pull_request: &PullRequest, body: &str) -> Result<()> {
        let place = pull_request.id.replacen("/pulls/", "/issues/", 1);

        self.send(Method::POST, &format!("{place}/comments"), Some(&Said { body }))
    }

    pub fn reply(&self, thread: &str, body: &str) -> Result<()> {
        let opening: Remark = self.get(thread, &[])?;
        let (review, _) = thread.rsplit_once("/comments/").ok_or(Error::Unsupported)?;
        let placed = Placed {
            body,
            path: opening.path,
            new_position: opening.position,
            old_position: opening.original_position,
        };

        self.send(Method::POST, &format!("{review}/comments"), Some(&placed))
    }

    pub fn thread(
        &self,
        pull_request: &PullRequest,
        path: &Path,
        side: Side,
        lines: &RangeInclusive<usize>,
        body: &str,
        pending: bool,
    ) -> Result<()> {
        let line = *lines.end();
        let (new_position, old_position) = match side {
            Side::New => (line, 0),
            Side::Old => (0, line),
        };
        let placed =
            Placed { body, path: path.to_string_lossy().into_owned(), new_position, old_position };
        let (event, body) = if pending { ("PENDING", HELD) } else { ("COMMENT", "") };
        let judged = Judged { event, body, comments: vec![placed] };

        self.send(Method::POST, &format!("{}/reviews", pull_request.id), Some(&judged))
    }

    pub fn review(
        &self,
        pull_request: &PullRequest,
        pending: Option<&str>,
        verdict: Verdict,
        body: &str,
    ) -> Result<()> {
        let event = match verdict {
            Verdict::Comment => "COMMENT",
            Verdict::Approve => "APPROVED",
            Verdict::RequestChanges => "REQUEST_CHANGES",
        };
        let judged = Judged { event, body, comments: Vec::new() };
        let place = pending.map_or_else(|| format!("{}/reviews", pull_request.id), str::to_owned);

        self.send(Method::POST, &place, Some(&judged))
    }

    pub fn discard(&self, review: &str) -> Result<()> {
        self.send(Method::DELETE, review, None::<&()>)
    }

    pub fn edit(&self, comment: &str, body: &str) -> Result<()> {
        let place = match comment.split_once("/pulls/").zip(comment.rsplit_once("/comments/")) {
            Some(((repository, _), (_, number))) => {
                format!("{repository}/issues/comments/{number}")
            }
            None => comment.to_owned(),
        };

        self.send(Method::PATCH, &place, Some(&Said { body }))
    }

    pub fn delete(&self, comment: &str) -> Result<()> {
        self.send(Method::DELETE, comment, None::<&()>)
    }

    pub fn merge(
        &self,
        pull_request: &PullRequest,
        method: MergeMethod,
        bypass: bool,
    ) -> Result<()> {
        let landed =
            Landed { method: named(method), force_merge: bypass, merge_when_checks_succeed: false };

        self.send(Method::POST, &format!("{}/merge", pull_request.id), Some(&landed))
    }

    pub fn automerge(&self, pull_request: &PullRequest, method: Option<MergeMethod>) -> Result<()> {
        let place = format!("{}/merge", pull_request.id);
        let Some(method) = method else {
            return self.send(Method::DELETE, &place, None::<&()>);
        };
        let landed =
            Landed { method: named(method), force_merge: false, merge_when_checks_succeed: true };

        self.send(Method::POST, &place, Some(&landed))
    }

    pub fn close(&self, pull_request: &PullRequest, closed: bool) -> Result<()> {
        let state = if closed { "closed" } else { "open" };

        self.send(Method::PATCH, &pull_request.id, Some(&Stated { state }))
    }

    pub fn draft(&self, pull_request: &PullRequest, drafted: bool) -> Result<()> {
        let mut title = pull_request.title.trim_start();
        while draft(title) {
            let prefix = DRAFTS.iter().find(|prefix| {
                title.get(..prefix.len()).is_some_and(|start| start.eq_ignore_ascii_case(prefix))
            });
            title = prefix.map_or(title, |prefix| title[prefix.len()..].trim_start());
        }
        let title = if drafted { format!("{DRAFT}{title}") } else { title.to_owned() };

        self.send(Method::PATCH, &pull_request.id, Some(&Titled { title }))
    }
}
