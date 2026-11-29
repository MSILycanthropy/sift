//! Forgejo, reached over its REST API, and turned into the model.

mod client;
mod counts;
mod details;
mod forge;
mod pull_requests;
mod standings;
mod writing;

pub use client::Client;

use hue::Rgb;
use jiff::Timestamp;
use serde::{Deserialize, Deserializer};

use crate::fetch::Failure;
use crate::model::CheckState;

#[derive(Debug, thiserror::Error)]
pub enum Error {
    #[error("Forgejo refused the token: check FORGEJO_TOKEN")]
    Unauthorized,
    #[error("Forgejo answered {status}: {message}")]
    Status { status: u16, message: String },
    #[error("Forgejo found nothing there, or nothing this token may see: {0}")]
    NotFound(String),
    #[error("not an address Glean can ask: {0}")]
    Address(String),
    #[error("Forgejo has no way to do that from outside its own pages")]
    Unsupported,
    #[error("Forgejo sent a colour Glean cannot read: {0}")]
    Colour(String),
    #[error("Forgejo sent a timestamp Glean cannot read: {0}")]
    Timestamp(String),
    #[error("could not fetch the pull request's commits: {0}")]
    Fetch(Failure),
    #[error("Forgejo's answer did not have the expected shape: {0}")]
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

#[derive(Deserialize)]
struct User {
    login: String,
}

fn who(user: Option<User>) -> String {
    user.map_or_else(|| GHOST.to_owned(), |user| printable(user.login))
}

fn nullable<'de, D: Deserializer<'de>, T: Default + Deserialize<'de>>(
    deserializer: D,
) -> std::result::Result<T, D::Error> {
    Ok(Option::<T>::deserialize(deserializer)?.unwrap_or_default())
}

fn moment(text: &str) -> Result<Timestamp> {
    text.parse().map_err(|_| Error::Timestamp(text.to_owned()))
}

fn colour(hex: &str) -> Result<Rgb> {
    let digits = hex.trim_start_matches('#');
    let channel =
        |at: usize| digits.get(at..at + 2).and_then(|pair| u8::from_str_radix(pair, 16).ok());
    match (digits.len(), channel(0), channel(2), channel(4)) {
        (6, Some(red), Some(green), Some(blue)) => Ok(Rgb::new(red, green, blue)),
        _ => Err(Error::Colour(hex.to_owned())),
    }
}

fn reported(state: &str) -> Option<CheckState> {
    match state {
        "success" | "warning" => Some(CheckState::Passed),
        "failure" | "error" => Some(CheckState::Failed),
        "pending" => Some(CheckState::Pending),
        _ => None,
    }
}

fn printable(text: String) -> String {
    if text.chars().any(char::is_control) {
        return text.chars().filter(|character| !character.is_control()).collect();
    }

    text
}

fn prose(text: String) -> String {
    let harmless = |character: char| !character.is_control() || matches!(character, '\n' | '\t');
    if text.chars().all(harmless) {
        return text;
    }

    text.chars().filter(|character| harmless(*character)).collect()
}
