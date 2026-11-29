//! Bitbucket Cloud, reached over its REST API, and turned into the model.

mod client;
mod counts;
mod details;
mod forge;
mod pull_requests;
mod standings;

pub use client::{Client, Sign};

use jiff::Timestamp;
use serde::{Deserialize, Deserializer};

use crate::fetch::Failure;
use crate::forge::printable;

#[derive(Debug, thiserror::Error)]
pub enum Error {
    #[error(
        "Bitbucket refused the token: check BITBUCKET_TOKEN, and BITBUCKET_EMAIL if it is an API token"
    )]
    Unauthorized,
    #[error("Bitbucket answered {status}: {message}")]
    Status { status: u16, message: String },
    #[error(
        "Bitbucket found nothing there, or nothing it shows without a token that may see it: {0}"
    )]
    NotFound(String),
    #[error("Bitbucket is limiting requests: wait, or set BITBUCKET_TOKEN")]
    Limited,
    #[error("not an address Glean can ask: {0}")]
    Address(String),
    #[error("Glean only reads from Bitbucket so far")]
    ReadOnly,
    #[error("Bitbucket sent a timestamp Glean cannot read: {0}")]
    Timestamp(String),
    #[error("could not fetch the pull request's commits: {0}")]
    Fetch(Failure),
    #[error("Bitbucket's answer did not have the expected shape: {0}")]
    Decode(#[from] serde_json::Error),
    #[error(transparent)]
    Http(Box<reqwest::Error>),
}

impl From<reqwest::Error> for Error {
    fn from(error: reqwest::Error) -> Self {
        Self::Http(Box::new(error))
    }
}

pub type Result<T> = std::result::Result<T, Error>;

const GHOST: &str = "ghost";

/// Someone on Bitbucket, which names people by what they show rather than a login.
#[derive(Clone, Debug, Default, Deserialize)]
struct Account {
    #[serde(default, deserialize_with = "nullable")]
    display_name: String,
    #[serde(default, deserialize_with = "nullable")]
    uuid: String,
}

/// One page of a listing, how many it holds in all when Bitbucket says, and
/// whether another page follows.
#[derive(Deserialize)]
struct Paged<Item> {
    #[serde(default = "Vec::new")]
    values: Vec<Item>,
    #[serde(default)]
    size: Option<usize>,
    #[serde(default)]
    next: Option<String>,
}

fn who(account: Option<Account>) -> String {
    match account {
        Some(account) if !account.display_name.is_empty() => printable(account.display_name),
        _ => GHOST.to_owned(),
    }
}

fn nullable<'de, D: Deserializer<'de>, T: Default + Deserialize<'de>>(
    deserializer: D,
) -> std::result::Result<T, D::Error> {
    Ok(Option::<T>::deserialize(deserializer)?.unwrap_or_default())
}

fn moment(text: &str) -> Result<Timestamp> {
    text.parse().map_err(|_| Error::Timestamp(text.to_owned()))
}
