//! Where pull requests stand with their checks and how much they change, asked a few at a time and kept for a while.

use std::sync::mpsc::{Receiver, channel};
use std::thread;
use std::time::Duration;

use serde::Deserialize;

use crate::bitbucket::{Client, Paged, Result, nullable};
use crate::forge::printable;
use crate::model::{Check, CheckState, PullRequest, Standing};

const GROUP: usize = 5;
const KEEP: Duration = Duration::from_mins(3);
const FILES: usize = 500;

#[derive(Deserialize)]
struct Changed {
    #[serde(default, deserialize_with = "nullable")]
    lines_added: usize,
    #[serde(default, deserialize_with = "nullable")]
    lines_removed: usize,
}

#[derive(Deserialize)]
struct Built {
    #[serde(default, deserialize_with = "nullable")]
    name: String,
    #[serde(default, deserialize_with = "nullable")]
    key: String,
    #[serde(default)]
    state: String,
    #[serde(default, deserialize_with = "nullable")]
    url: String,
}

impl Client {
    pub fn standings(
        &self,
        pull_requests: &[PullRequest],
    ) -> Receiver<Result<Vec<(String, Standing)>>> {
        let (sender, answers) = channel();
        for group in pull_requests.chunks(GROUP) {
            let client = self.clone();
            let group = group.to_vec();
            let sender = sender.clone();
            thread::spawn(move || {
                let stood = group
                    .iter()
                    .map(|pull_request| {
                        Ok((pull_request.id.clone(), client.standing_of(pull_request)?))
                    })
                    .collect();
                let _ = sender.send(stood);
            });
        }

        answers
    }

    fn standing_of(&self, pull_request: &PullRequest) -> Result<Standing> {
        let query = [("pagelen", FILES.to_string())];
        let changed: Paged<Changed> =
            self.kept(&format!("{}/diffstat", pull_request.id), &query, KEEP)?;
        let checks = self.checks(&pull_request.id)?;

        Ok(Standing {
            checks: Check::rollup(&checks),
            added: changed.values.iter().map(|file| file.lines_added).sum(),
            removed: changed.values.iter().map(|file| file.lines_removed).sum(),
            changed_files: changed.size.unwrap_or(changed.values.len()),
            ..pull_request.standing.clone().unwrap_or_default()
        })
    }

    pub(super) fn checks(&self, place: &str) -> Result<Vec<Check>> {
        let query = [("pagelen", "50".to_owned())];
        let built: Paged<Built> = self.kept(&format!("{place}/statuses"), &query, KEEP)?;

        Ok(built
            .values
            .into_iter()
            .map(|built| Check {
                state: match built.state.as_str() {
                    "SUCCESSFUL" => CheckState::Passed,
                    "FAILED" => CheckState::Failed,
                    "INPROGRESS" => CheckState::Running,
                    "STOPPED" => CheckState::Cancelled,
                    _ => CheckState::Pending,
                },
                name: printable(if built.name.is_empty() { built.key } else { built.name }),
                url: Some(built.url).filter(|url| !url.is_empty()),
                ..Check::default()
            })
            .collect())
    }
}
