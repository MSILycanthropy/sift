//! Threads opened on lines of the diff, a review's verdict, and taking back what is still pending.

use std::ops::RangeInclusive;
use std::path::Path;

use serde::Serialize;
use sift::diff::Side;

use crate::github::{Client, Result};
use crate::model::{PullRequest, Verdict};

const POSTING: &str = include_str!("posting.graphql");
const THREADING: &str = include_str!("threading.graphql");
const SUBMITTING: &str = include_str!("submitting.graphql");
const JUDGING: &str = include_str!("judging.graphql");
const DISCARDING: &str = include_str!("discarding.graphql");
const DELETING: &str = include_str!("deleting.graphql");

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct Threading<'said> {
    pull_request: &'said str,
    path: &'said Path,
    line: usize,
    side: &'static str,
    start_line: Option<usize>,
    start_side: Option<&'static str>,
    body: &'said str,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct Posting<'said> {
    pull_request: &'said str,
    thread: Drafted<'said>,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct Drafted<'said> {
    path: &'said Path,
    line: usize,
    side: &'static str,
    start_line: Option<usize>,
    start_side: Option<&'static str>,
    body: &'said str,
}

#[derive(Serialize)]
struct Submitting<'said> {
    review: &'said str,
    event: &'static str,
    body: &'said str,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct Judging<'said> {
    pull_request: &'said str,
    event: &'static str,
    body: &'said str,
}

#[derive(Serialize)]
struct Discarding<'review> {
    review: &'review str,
}

#[derive(Serialize)]
struct Deleting<'comment> {
    comment: &'comment str,
}

impl Client {
    pub fn thread(
        &self,
        pull_request: &PullRequest,
        path: &Path,
        side: Side,
        lines: &RangeInclusive<usize>,
        body: &str,
        pending: bool,
    ) -> Result<()> {
        let side = match side {
            Side::Old => "LEFT",
            Side::New => "RIGHT",
        };
        let several = lines.start() < lines.end();
        let (line, start_line, start_side) =
            (*lines.end(), several.then_some(*lines.start()), several.then_some(side));
        let pull_request = pull_request.id.as_str();
        if pending {
            let variables =
                Threading { pull_request, path, line, side, start_line, start_side, body };
            return self.written(THREADING, variables);
        }
        let thread = Drafted { path, line, side, start_line, start_side, body };

        self.written(POSTING, Posting { pull_request, thread })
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
            Verdict::Approve => "APPROVE",
            Verdict::RequestChanges => "REQUEST_CHANGES",
        };
        match pending {
            Some(review) => self.written(SUBMITTING, Submitting { review, event, body }),
            None => self.written(JUDGING, Judging { pull_request: &pull_request.id, event, body }),
        }
    }

    pub fn discard(&self, review: &str) -> Result<()> {
        self.written(DISCARDING, Discarding { review })
    }

    pub fn delete(&self, comment: &str) -> Result<()> {
        self.written(DELETING, Deleting { comment })
    }
}
