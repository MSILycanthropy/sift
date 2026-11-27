//! A page of a repository's pull requests that match a filter, as a list shows them.

use serde::{Deserialize, Serialize};

use crate::github::{Client, Result, colour, moment, printable, search};
use crate::model::{Branch, Filter, Label, PullRequest, Repository, State};

const QUERY: &str = include_str!("pull_requests.graphql");

const GHOST: &str = "ghost";

/// Where the next page of a listing starts. Only GitHub can make one.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct Cursor(String);

/// One page of a listing, who asked for it, and where the next one starts if
/// there is more.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct Page {
    pub pull_requests: Vec<PullRequest>,
    pub viewer: String,
    pub next: Option<Cursor>,
}

impl Page {
    pub const ROWS: usize = 20;
    pub const MOST: usize = 100;
}

#[derive(Serialize)]
struct Variables<'cursor> {
    owner: String,
    name: String,
    search: String,
    first: usize,
    after: Option<&'cursor str>,
}

#[derive(Deserialize)]
struct Data {
    viewer: Login,
    search: Search,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Search {
    page_info: PageInfo,
    nodes: Vec<Node>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct PageInfo {
    has_next_page: bool,
    end_cursor: Option<String>,
}

#[derive(Deserialize)]
struct Nodes<Item> {
    nodes: Vec<Item>,
}

#[derive(Deserialize)]
#[serde(tag = "__typename")]
enum Node {
    PullRequest(Box<Found>),
    #[serde(other)]
    Other,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Found {
    id: String,
    number: u64,
    url: String,
    title: String,
    author: Option<Login>,
    state: String,
    is_draft: bool,
    base_ref_name: String,
    base_ref_oid: String,
    head_ref_name: String,
    head_ref_oid: String,
    created_at: String,
    updated_at: String,
    comments: Count,
    labels: Nodes<Tag>,
}

#[derive(Deserialize)]
struct Login {
    login: String,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Count {
    total_count: usize,
}

#[derive(Deserialize)]
struct Tag {
    name: String,
    color: String,
}

impl Client {
    pub fn pull_requests(
        &self,
        repository: &Repository,
        filter: Filter,
        rows: usize,
        after: Option<&Cursor>,
    ) -> Result<Page> {
        let variables = Variables {
            owner: repository.owner.clone(),
            name: repository.name.clone(),
            search: format!("{} sort:updated-desc", search(repository, filter)),
            first: rows.clamp(1, Page::MOST),
            after: after.map(|cursor| cursor.0.as_str()),
        };

        read(self.query(QUERY, variables)?)
    }
}

fn read(data: Data) -> Result<Page> {
    let pull_requests = data
        .search
        .nodes
        .into_iter()
        .filter_map(|node| match node {
            Node::PullRequest(found) => Some(found.into_model()),
            Node::Other => None,
        })
        .collect::<Result<_>>()?;
    let page_info = data.search.page_info;
    let next = page_info.end_cursor.filter(|_| page_info.has_next_page).map(Cursor);

    Ok(Page { pull_requests, viewer: printable(data.viewer.login), next })
}

impl Found {
    fn into_model(self) -> Result<PullRequest> {
        let state = match (self.state.as_str(), self.is_draft) {
            ("MERGED", _) => State::Merged,
            ("CLOSED", _) => State::Closed,
            (_, true) => State::Draft,
            _ => State::Open,
        };

        let labels = self
            .labels
            .nodes
            .into_iter()
            .map(|label| Ok(Label { name: printable(label.name), color: colour(&label.color)? }))
            .collect::<Result<_>>()?;

        Ok(PullRequest {
            id: self.id,
            number: self.number,
            url: printable(self.url),
            title: printable(self.title),
            author: self.author.map_or_else(|| GHOST.to_owned(), |author| author.login),
            state,
            base: Branch { name: self.base_ref_name, commit: self.base_ref_oid },
            head: Branch { name: self.head_ref_name, commit: self.head_ref_oid },
            created: moment(&self.created_at)?,
            updated: moment(&self.updated_at)?,
            labels,
            comments: self.comments.total_count,
            standing: None,
        })
    }
}
