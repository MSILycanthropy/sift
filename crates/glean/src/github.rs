//! GitHub, reached over its GraphQL API, and turned into the model.

mod client;
mod commits;
mod counts;
mod details;
mod discussing;
mod forge;
mod judgement;
mod landing;
mod logs;
mod marking;
mod pull_requests;
mod standings;
mod viewed;

pub use client::Client;

use hue::Rgb;
use jiff::Timestamp;

use crate::forge::{Cursor, Page};
use crate::model::{Filter, Repository};

#[derive(Debug, thiserror::Error)]
pub enum Error {
    #[error("no GitHub token: run `gh auth login`, or set GH_TOKEN or GITHUB_TOKEN")]
    NoToken,
    #[error("GitHub refused the token: run `gh auth login` again")]
    Unauthorized,
    #[error("GitHub answered {status}: {message}")]
    Status { status: u16, message: String },
    #[error("GitHub: {0}")]
    NotFound(String),
    #[error("GitHub: {0}")]
    Query(String),
    #[error("GitHub no longer keeps this log")]
    Expired,
    #[error("GitHub sent a colour Glean cannot read: {0}")]
    Colour(String),
    #[error("GitHub sent a timestamp Glean cannot read: {0}")]
    Timestamp(String),
    #[error("could not fetch the pull request's commits: {0}")]
    Fetch(Box<dyn std::error::Error + Send + Sync>),
    #[error("GitHub's answer did not have the expected shape: {0}")]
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

fn search(repository: &Repository, filter: Filter) -> String {
    let qualifiers = match filter {
        Filter::Open => "is:open",
        Filter::Mine => "is:open author:@me",
        Filter::ReviewRequested => "is:open review-requested:@me",
        Filter::Drafts => "is:open draft:true",
        Filter::Closed => "is:closed",
    };

    format!("repo:{repository} is:pr {qualifiers}")
}

fn moment(text: &str) -> Result<Timestamp> {
    text.parse().map_err(|_| Error::Timestamp(text.to_owned()))
}

fn colour(hex: &str) -> Result<Rgb> {
    let channel =
        |at: usize| hex.get(at..at + 2).and_then(|pair| u8::from_str_radix(pair, 16).ok());
    match (hex.len(), channel(0), channel(2), channel(4)) {
        (6, Some(red), Some(green), Some(blue)) => Ok(Rgb::new(red, green, blue)),
        _ => Err(Error::Colour(hex.to_owned())),
    }
}

fn printable(text: String) -> String {
    if text.chars().any(char::is_control) {
        return text.chars().filter(|character| !character.is_control()).collect();
    }

    text
}
