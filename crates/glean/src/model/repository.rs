//! Which repository on a forge a git repository's pull requests live in.

use std::fmt;
use std::path::Path;
use std::process::Command;
use std::str::FromStr;

use crate::model::{Error, Result};

const REMOTES: [&str; 2] = ["upstream", "origin"];

/// A repository on a forge, named the way forges name it: `owner/name`.
#[derive(Clone, Debug, Default, PartialEq, Eq, Hash)]
pub struct Repository {
    pub owner: String,
    pub name: String,
}

/// Where a repository's pull requests live: the host of its forge, and the
/// repository there.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct Remote {
    pub host: String,
    pub repository: Repository,
}

impl Remote {
    pub const GITHUB: &str = "github.com";

    pub fn on_github(repository: Repository) -> Self {
        Self { host: Self::GITHUB.to_owned(), repository }
    }

    pub fn parse(url: &str) -> Option<Self> {
        let url = url.trim();
        let (address, path, web) = if let Some((scheme, rest)) = url.split_once("://") {
            let (address, path) = rest.split_once('/')?;
            (address, path, matches!(scheme, "https" | "http"))
        } else {
            let (address, path) = url.split_once(':')?;
            (address, path, false)
        };
        let host = address.rsplit_once('@').map_or(address, |(_, host)| host);
        let host = if web { host } else { host.split_once(':').map_or(host, |(host, _)| host) };
        let named = |character: char| {
            character.is_ascii_alphanumeric() || matches!(character, '-' | '.' | ':')
        };
        if host.is_empty() || !host.chars().all(named) {
            return None;
        }
        let path = path.trim_end_matches('/');
        let path = path.strip_suffix(".git").unwrap_or(path);

        Some(Self { host: host.to_ascii_lowercase(), repository: path.parse().ok()? })
    }

    pub fn of(directory: &Path) -> Result<Self> {
        let inside = git(directory, &["rev-parse", "--git-dir"])?;
        if inside.is_none() {
            return Err(Error::NotARepository(directory.to_path_buf()));
        }

        for remote in REMOTES {
            let url = git(directory, &["remote", "get-url", remote])?;
            if let Some(found) = url.as_deref().and_then(Self::parse) {
                return Ok(found);
            }
        }

        Err(Error::NoRemote)
    }
}

impl FromStr for Repository {
    type Err = Error;

    fn from_str(text: &str) -> Result<Self> {
        let valid = |part: &str| {
            !part.is_empty()
                && part.chars().all(|character| {
                    character.is_ascii_alphanumeric() || matches!(character, '-' | '_' | '.')
                })
        };
        match text.split_once('/') {
            Some((owner, name)) if valid(owner) && valid(name) => {
                Ok(Self { owner: owner.to_owned(), name: name.to_owned() })
            }
            _ => Err(Error::NotARepositoryName(text.to_owned())),
        }
    }
}

impl fmt::Display for Repository {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(formatter, "{}/{}", self.owner, self.name)
    }
}

fn git(directory: &Path, arguments: &[&str]) -> Result<Option<String>> {
    let output = Command::new("git").arg("-C").arg(directory).args(arguments).output()?;
    if !output.status.success() {
        return Ok(None);
    }

    Ok(Some(String::from_utf8_lossy(&output.stdout).trim().to_owned()))
}
