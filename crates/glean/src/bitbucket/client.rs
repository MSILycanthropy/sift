//! The connection to Bitbucket Cloud's REST API, the token it carries if there is one, and the answers it keeps for a while.

use std::collections::HashMap;
use std::fmt;
use std::sync::{Arc, Mutex, PoisonError};
use std::time::{Duration, Instant};

use reqwest::blocking::RequestBuilder;
use serde::Deserialize;
use serde::de::DeserializeOwned;

use crate::bitbucket::{Account, Error, Paged, Result};
use crate::forge::printable;
use crate::model::Repository;

const API: &str = "https://api.bitbucket.org/2.0";
const HOST: &str = "https://bitbucket.org";
const USER_AGENT: &str = "glean";
const TIMEOUT: Duration = Duration::from_secs(30);
const TOKEN_VARIABLE: &str = "BITBUCKET_TOKEN";
const EMAIL_VARIABLE: &str = "BITBUCKET_EMAIL";
const PAGE: usize = 50;
const PAGES: usize = 4;

/// How a request signs in: an access token on its own, or an API token
/// beside the email of the Atlassian account it belongs to.
#[derive(Clone, PartialEq, Eq, Hash)]
pub enum Sign {
    Token(String),
    Account { email: String, token: String },
}

/// Who the token belongs to, when it belongs to a person.
#[derive(Clone, Debug, Default, PartialEq, Eq, Hash)]
pub(super) struct Viewer {
    pub name: String,
    pub uuid: String,
}

/// A connection to Bitbucket Cloud, signed in if it was given a token. Every
/// call blocks until Bitbucket answers, so callers run it off the thread that
/// draws. Bitbucket allows few requests an hour, so answers that are slow to
/// change are kept and given again for a while.
#[derive(Clone)]
pub struct Client {
    agent: reqwest::blocking::Client,
    api: String,
    pub(super) host: String,
    pub(super) sign: Option<Sign>,
    pub(super) viewer: Option<Viewer>,
    kept: Arc<Mutex<HashMap<String, (Instant, String)>>>,
}

impl fmt::Debug for Client {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.debug_struct("Client").field("api", &self.api).finish_non_exhaustive()
    }
}

#[derive(Deserialize)]
struct Problem {
    error: Said,
}

#[derive(Deserialize)]
struct Said {
    message: String,
}

impl Client {
    #[expect(
        clippy::missing_panics_doc,
        reason = "the client is built with its TLS, and nothing else in its making can fail"
    )]
    pub fn at(api: impl Into<String>, sign: Option<Sign>) -> Self {
        let agent = reqwest::blocking::Client::builder()
            .timeout(TIMEOUT)
            .user_agent(USER_AGENT)
            .build()
            .expect("the HTTP client starts with the TLS it was built with");

        Self {
            agent,
            api: api.into(),
            host: HOST.to_owned(),
            sign,
            viewer: None,
            kept: Arc::default(),
        }
    }

    pub fn signed_in() -> Result<Self> {
        let set = |variable: &str| {
            std::env::var(variable)
                .ok()
                .map(|value| value.trim().to_owned())
                .filter(|value| !value.is_empty())
        };
        let sign = set(TOKEN_VARIABLE).map(|token| match set(EMAIL_VARIABLE) {
            Some(email) => Sign::Account { email, token },
            None => Sign::Token(token),
        });

        Self::at(API, sign).identified()
    }

    pub fn identified(self) -> Result<Self> {
        if self.sign.is_none() {
            return Ok(self);
        }
        let viewer = match self.get::<Account>("/user", &[]) {
            Ok(account) => {
                Some(Viewer { name: printable(account.display_name), uuid: account.uuid })
            }
            Err(Error::Unauthorized) => return Err(Error::Unauthorized),
            Err(_) => None,
        };

        Ok(Self { viewer, ..self })
    }

    pub(super) fn get<Data: DeserializeOwned>(
        &self,
        path: &str,
        query: &[(&str, String)],
    ) -> Result<Data> {
        Ok(serde_json::from_str(&self.read(self.address(path, query)?)?)?)
    }

    pub(super) fn kept<Data: DeserializeOwned>(
        &self,
        path: &str,
        query: &[(&str, String)],
        keep: Duration,
    ) -> Result<Data> {
        let lock = || self.kept.lock().unwrap_or_else(PoisonError::into_inner);
        let address = self.address(path, query)?;
        let known = lock()
            .get(address.as_str())
            .filter(|(since, _)| since.elapsed() < keep)
            .map(|(_, body)| body.clone());
        if let Some(body) = known {
            return Ok(serde_json::from_str(&body)?);
        }
        let body = self.read(address.clone())?;
        let data = serde_json::from_str(&body)?;
        lock().insert(address.into(), (Instant::now(), body));

        Ok(data)
    }

    pub(super) fn every<Item: DeserializeOwned>(&self, path: &str) -> Result<Vec<Item>> {
        let mut found = Vec::new();
        let mut next = self.address(path, &[("pagelen", PAGE.to_string())])?;
        for _ in 0..PAGES {
            let paged: Paged<Item> = serde_json::from_str(&self.read(next)?)?;
            found.extend(paged.values);
            let following = paged.next.filter(|following| following.starts_with(&self.api));
            let Some(following) =
                following.and_then(|following| reqwest::Url::parse(&following).ok())
            else {
                break;
            };
            next = following;
        }

        Ok(found)
    }

    fn address(&self, path: &str, query: &[(&str, String)]) -> Result<reqwest::Url> {
        let address = format!("{}{path}", self.api);
        let parsed = match query {
            [] => reqwest::Url::parse(&address),
            query => reqwest::Url::parse_with_params(&address, query),
        };

        parsed.map_err(|_| Error::Address(address))
    }

    fn read(&self, address: reqwest::Url) -> Result<String> {
        let response = self.signed(self.agent.get(address)).send()?;
        let status = response.status().as_u16();
        let body = response.text()?;

        match status {
            200 => Ok(body),
            401 => Err(Error::Unauthorized),
            404 => Err(Error::NotFound(message(&body))),
            429 => Err(Error::Limited),
            status => Err(Error::Status { status, message: message(&body) }),
        }
    }

    fn signed(&self, request: RequestBuilder) -> RequestBuilder {
        match &self.sign {
            Some(Sign::Token(token)) => request.bearer_auth(token),
            Some(Sign::Account { email, token }) => request.basic_auth(email, Some(token)),
            None => request,
        }
    }
}

pub(super) fn within(repository: &Repository, rest: &str) -> String {
    format!("/repositories/{}/{}{rest}", repository.owner, repository.name)
}

fn message(body: &str) -> String {
    serde_json::from_str::<Problem>(body)
        .map_or_else(|_| body.trim().to_owned(), |problem| problem.error.message)
}
