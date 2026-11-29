//! A pull request's commits, fetched into a clone with the token Glean signed in with.

use std::path::Path;

use crate::fetch::{self, Login};
use crate::github::{Client, Error, Result};
use crate::model::{PullRequest, Repository};

const USERNAME: &str = "x-access-token";

impl Client {
    pub fn fetch(
        &self,
        clone: &Path,
        repository: &Repository,
        pull_request: &PullRequest,
    ) -> Result<()> {
        let url = format!("{}/{repository}", self.host);
        let wanted = [pull_request.base.commit.as_str(), pull_request.head.commit.as_str()];
        let login = Login { username: USERNAME.to_owned(), password: self.token.clone() };

        fetch::commits(clone, &url, &wanted, Some(login)).map_err(Error::Fetch)
    }
}
