//! Commits a clone is missing, fetched from a forge over HTTPS.

use std::path::Path;
use std::sync::atomic::AtomicBool;

use gix::credentials::helper::Action;
use gix::credentials::protocol::Outcome;
use gix::progress::Discard;
use gix::remote::Direction;
use gix::remote::fetch::Tags;
use gix::sec::identity::Account;

pub type Failure = Box<dyn std::error::Error + Send + Sync>;

/// Who a fetch signs in as, on a forge that takes a token as a password.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct Login {
    pub username: String,
    pub password: String,
}

#[expect(
    clippy::result_large_err,
    reason = "gix decides the error its credentials callback returns"
)]
pub fn commits(
    clone: &Path,
    url: &str,
    wanted: &[&str],
    login: Option<Login>,
) -> Result<(), Failure> {
    let local = gix::open(clone).map_err(failed)?;
    let missing: Vec<&str> =
        wanted.iter().copied().filter(|commit| !holds(&local, commit)).collect();
    if missing.is_empty() {
        return Ok(());
    }

    let remote = local
        .remote_at(url)
        .map_err(failed)?
        .with_fetch_tags(Tags::None)
        .with_refspecs(missing, Direction::Fetch)
        .map_err(failed)?;
    let connection =
        remote.connect(Direction::Fetch).map_err(failed)?.with_credentials(move |action| {
            match (action, &login) {
                (Action::Get(context), Some(login)) => Ok(Some(Outcome {
                    identity: Account {
                        username: login.username.clone(),
                        password: login.password.clone(),
                        oauth_refresh_token: None,
                    },
                    next: context.into(),
                })),
                _ => Ok(None),
            }
        });
    connection
        .prepare_fetch(Discard, gix::remote::ref_map::Options::default())
        .map_err(failed)?
        .receive(Discard, &AtomicBool::new(false))
        .map_err(failed)?;

    Ok(())
}

fn holds(local: &gix::Repository, commit: &str) -> bool {
    gix::ObjectId::from_hex(commit.as_bytes()).is_ok_and(|id| local.has_object(id))
}

fn failed(error: impl std::error::Error + Send + Sync + 'static) -> Failure {
    Box::new(error)
}
