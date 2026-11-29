//! The connection to one Forgejo host's REST API, and the token it carries if there is one.

use std::fmt;
use std::time::Duration;

use reqwest::Method;
use reqwest::blocking::RequestBuilder;
use serde::de::DeserializeOwned;
use serde::{Deserialize, Serialize};

use crate::forgejo::{Error, Result, User, printable};
use crate::model::Repository;

const USER_AGENT: &str = "glean";
const TIMEOUT: Duration = Duration::from_secs(30);
const PROBE: Duration = Duration::from_secs(5);
const TOKEN_VARIABLE: &str = "FORGEJO_TOKEN";
const TOTAL: &str = "x-total-count";

/// A connection to one Forgejo host, signed in if it was given a token. Every
/// call blocks until Forgejo answers, so callers run it off the thread that draws.
#[derive(Clone)]
pub struct Client {
    agent: reqwest::blocking::Client,
    pub(super) address: String,
    pub(super) token: Option<String>,
    pub(super) viewer: Option<String>,
}

impl fmt::Debug for Client {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.debug_struct("Client").field("address", &self.address).finish_non_exhaustive()
    }
}

#[derive(Deserialize)]
struct Problem {
    message: String,
}

#[derive(Deserialize)]
struct Version {
    version: String,
}

impl Client {
    pub fn at(address: impl Into<String>, token: Option<String>) -> Self {
        Self { agent: agent(TIMEOUT), address: address.into(), token, viewer: None }
    }

    pub fn signed_in(address: &str) -> Result<Self> {
        let token = std::env::var(TOKEN_VARIABLE)
            .ok()
            .map(|token| token.trim().to_owned())
            .filter(|token| !token.is_empty());

        Self::at(address, token).identified()
    }

    pub fn identified(self) -> Result<Self> {
        if self.token.is_none() {
            return Ok(self);
        }
        let user: User = self.get("/user", &[])?;

        Ok(Self { viewer: Some(printable(user.login)), ..self })
    }

    pub fn answers(address: &str) -> bool {
        let asked = agent(PROBE).get(format!("{address}/api/forgejo/v1/version")).send();
        let Ok(response) = asked else {
            return false;
        };

        response.status().is_success()
            && response.json::<Version>().is_ok_and(|version| !version.version.is_empty())
    }

    pub(super) fn get<Data: DeserializeOwned>(
        &self,
        path: &str,
        query: &[(&str, String)],
    ) -> Result<Data> {
        Ok(self.counted(path, query)?.0)
    }

    pub(super) fn counted<Data: DeserializeOwned>(
        &self,
        path: &str,
        query: &[(&str, String)],
    ) -> Result<(Data, Option<usize>)> {
        let address = format!("{}/api/v1{path}", self.address);
        let parsed = match query {
            [] => reqwest::Url::parse(&address),
            query => reqwest::Url::parse_with_params(&address, query),
        };
        let address = parsed.map_err(|_| Error::Address(address))?;
        let response = self.signed(self.agent.get(address)).send()?;
        let status = response.status().as_u16();
        let total = response
            .headers()
            .get(TOTAL)
            .and_then(|total| total.to_str().ok())
            .and_then(|total| total.parse().ok());
        let body = response.text()?;

        match status {
            200 => Ok((serde_json::from_str(&body)?, total)),
            401 => Err(Error::Unauthorized),
            404 => Err(Error::NotFound(message(&body))),
            status => Err(Error::Status { status, message: message(&body) }),
        }
    }

    pub(super) fn send<Body: Serialize>(
        &self,
        method: Method,
        path: &str,
        body: Option<&Body>,
    ) -> Result<()> {
        let request = self.agent.request(method, format!("{}/api/v1{path}", self.address));
        let request = match body {
            Some(body) => request.json(body),
            None => request,
        };
        let response = self.signed(request).send()?;
        let status = response.status().as_u16();
        let body = response.text()?;

        match status {
            200..300 => Ok(()),
            401 => Err(Error::Unauthorized),
            404 => Err(Error::NotFound(message(&body))),
            status => Err(Error::Status { status, message: message(&body) }),
        }
    }

    fn signed(&self, request: RequestBuilder) -> RequestBuilder {
        match &self.token {
            Some(token) => request.header("authorization", format!("token {token}")),
            None => request,
        }
    }

    pub(super) fn every<Item: DeserializeOwned>(&self, path: &str) -> Result<Vec<Item>> {
        let mut found = Vec::new();
        for page in 1..=PAGES {
            let query = [("page", page.to_string()), ("limit", PAGE.to_string())];
            let (items, total): (Vec<Item>, Option<usize>) = self.counted(path, &query)?;
            let short = items.len() < PAGE;
            found.extend(items);
            if short || total.is_some_and(|total| found.len() >= total) {
                break;
            }
        }

        Ok(found)
    }
}

const PAGE: usize = 50;
const PAGES: usize = 4;

pub(super) fn within(repository: &Repository, rest: &str) -> String {
    format!("/repos/{}/{}{rest}", repository.owner, repository.name)
}

fn agent(timeout: Duration) -> reqwest::blocking::Client {
    reqwest::blocking::Client::builder()
        .timeout(timeout)
        .user_agent(USER_AGENT)
        .build()
        .expect("the HTTP client starts with the TLS it was built with")
}

fn message(body: &str) -> String {
    serde_json::from_str::<Problem>(body)
        .map_or_else(|_| body.trim().to_owned(), |problem| problem.message)
}
