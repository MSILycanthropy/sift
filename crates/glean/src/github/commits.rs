//! A pull request's commits, fetched into a clone with the token Glean signed in with.

use std::path::Path;
use std::sync::atomic::AtomicBool;

use gix::credentials::helper::Action;
use gix::credentials::protocol::Outcome;
use gix::progress::Discard;
use gix::remote::Direction;
use gix::remote::fetch::Tags;
use gix::sec::identity::Account;

use crate::github::{Client, Error, Result};
use crate::model::{PullRequest, Repository};

const USERNAME: &str = "x-access-token";

impl Client {
    #[expect(
        clippy::result_large_err,
        reason = "gix decides the error its credentials callback returns"
    )]
    pub fn fetch(
        &self,
        clone: &Path,
        repository: &Repository,
        pull_request: &PullRequest,
    ) -> Result<()> {
        let local = gix::open(clone).map_err(failed)?;
        let wanted = [pull_request.base.commit.as_str(), pull_request.head.commit.as_str()];
        let missing: Vec<&str> =
            wanted.into_iter().filter(|commit| !holds(&local, commit)).collect();
        if missing.is_empty() {
            return Ok(());
        }

        let url = format!("{}/{repository}", self.host);
        let remote = local
            .remote_at(url.as_str())
            .map_err(failed)?
            .with_fetch_tags(Tags::None)
            .with_refspecs(missing, Direction::Fetch)
            .map_err(failed)?;
        let token = self.token.clone();
        let connection =
            remote.connect(Direction::Fetch).map_err(failed)?.with_credentials(move |action| {
                match action {
                    Action::Get(context) => Ok(Some(Outcome {
                        identity: Account {
                            username: USERNAME.to_owned(),
                            password: token.clone(),
                            oauth_refresh_token: None,
                        },
                        next: context.into(),
                    })),
                    Action::Store(_) | Action::Erase(_) => Ok(None),
                }
            });
        connection
            .prepare_fetch(Discard, gix::remote::ref_map::Options::default())
            .map_err(failed)?
            .receive(Discard, &AtomicBool::new(false))
            .map_err(failed)?;

        Ok(())
    }
}

fn holds(local: &gix::Repository, commit: &str) -> bool {
    gix::ObjectId::from_hex(commit.as_bytes()).is_ok_and(|id| local.has_object(id))
}

fn failed(error: impl std::error::Error + Send + Sync + 'static) -> Error {
    Error::Fetch(Box::new(error))
}
