//! What GitHub Actions keeps of a run beyond its checks: each job's log, the run's artifacts, and running it again.

use serde::Deserialize;

use crate::github::{Client, Error, Result, printable};
use crate::model::{Artifact, Repository};

const GRAPHQL: &str = "/graphql";
const MOST: &str = "100";

#[derive(Deserialize)]
struct Kept {
    artifacts: Vec<File>,
}

#[derive(Deserialize)]
struct File {
    name: String,
    size_in_bytes: u64,
    #[serde(default)]
    digest: Option<String>,
    #[serde(default)]
    expired: bool,
}

impl Client {
    fn rest(&self, repository: &Repository, path: &str) -> String {
        let api = self.endpoint.strip_suffix(GRAPHQL).unwrap_or(&self.endpoint);

        format!("{api}/repos/{repository}/actions/{path}")
    }

    fn answered(response: reqwest::blocking::Response) -> Result<String> {
        let status = response.status().as_u16();
        let body = response.text()?;

        match status {
            200..=299 => Ok(body),
            401 => Err(Error::Unauthorized),
            404 | 410 => Err(Error::Expired),
            status => Err(Error::Status { status, message: super::client::message(&body) }),
        }
    }

    pub fn log(&self, repository: &Repository, job: &str) -> Result<String> {
        let address = self.rest(repository, &format!("jobs/{job}/logs"));

        Self::answered(self.agent.get(address).bearer_auth(&self.token).send()?)
    }

    pub fn artifacts(&self, repository: &Repository, run: &str) -> Result<Vec<Artifact>> {
        let address = self.rest(repository, &format!("runs/{run}/artifacts?per_page={MOST}"));
        let body = Self::answered(self.agent.get(address).bearer_auth(&self.token).send()?)?;
        let kept: Kept = serde_json::from_str(&body)?;

        Ok(kept
            .artifacts
            .into_iter()
            .map(|file| Artifact {
                name: printable(file.name),
                size: file.size_in_bytes,
                digest: file.digest.map(printable),
                expired: file.expired,
            })
            .collect())
    }

    pub fn rerun(&self, repository: &Repository, run: &str, failed: bool) -> Result<()> {
        let again = if failed { "rerun-failed-jobs" } else { "rerun" };
        let address = self.rest(repository, &format!("runs/{run}/{again}"));
        let asked = self.agent.post(address).bearer_auth(&self.token).header("content-length", 0);
        Self::answered(asked.send()?)?;

        Ok(())
    }
}
