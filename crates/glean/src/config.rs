//! What a person sets for Glean, and for the Sift diff inside it, from `config.toml` or a flag.

use std::collections::BTreeMap;
use std::time::Duration;

use keys::Rebindings;
use serde::{Deserialize, Serialize};

use crate::forge::Kind;
use crate::model::Filter;

const REFRESH: usize = 60;

/// Glean's `config.toml`: its own settings at the top, Sift's under
/// `[diff]` as Sift's own file holds them, the keys of both under `[keys]`, and
/// which forge a host runs under `[forges]`.
#[derive(Clone, Debug, Default, PartialEq, Eq, Hash, Deserialize, Serialize, clap::Args)]
#[serde(default, deny_unknown_fields, rename_all = "kebab-case")]
#[group(id = "glean")]
pub struct Config {
    #[arg(long, value_enum, help = "Which pull requests to list")]
    pub filter: Option<Listing>,
    #[arg(
        long,
        value_name = "SECONDS",
        help = "How often the list refreshes, in seconds, or 0 for never"
    )]
    pub refresh: Option<usize>,
    #[arg(long, value_enum, help = "How the list shows a pull request's labels")]
    pub labels: Option<Labels>,
    #[arg(skip)]
    pub diff: sift::config::Config,
    #[arg(skip)]
    #[serde(skip_serializing_if = "Rebindings::is_empty")]
    pub keys: Rebindings,
    #[arg(skip)]
    #[serde(skip_serializing_if = "BTreeMap::is_empty")]
    pub forges: BTreeMap<String, Kind>,
}

impl Config {
    #[must_use]
    pub fn resolved(&self) -> Self {
        Self {
            filter: Some(self.filter.unwrap_or_default()),
            refresh: Some(self.refresh.unwrap_or(REFRESH)),
            labels: Some(self.labels.unwrap_or_default()),
            diff: self.diff.resolved(),
            keys: self.keys.clone(),
            forges: self.forges.clone(),
        }
    }

    pub fn refreshes(&self) -> Option<Duration> {
        match self.refresh.unwrap_or(REFRESH) {
            0 => None,
            seconds => u64::try_from(seconds).ok().map(Duration::from_secs),
        }
    }
}

/// Which pull requests the list shows.
#[derive(
    Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Deserialize, Serialize, clap::ValueEnum,
)]
#[serde(rename_all = "kebab-case")]
pub enum Listing {
    #[default]
    Open,
    Mine,
    ReviewRequested,
    Drafts,
    Closed,
}

/// How the list shows labels: a dot of each one's colour with the names
/// under the cursor alone, the names on every row, or not at all.
#[derive(
    Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Deserialize, Serialize, clap::ValueEnum,
)]
#[serde(rename_all = "kebab-case")]
pub enum Labels {
    #[default]
    Dots,
    Names,
    Hidden,
}

impl From<Listing> for Filter {
    fn from(listing: Listing) -> Self {
        match listing {
            Listing::Open => Self::Open,
            Listing::Mine => Self::Mine,
            Listing::ReviewRequested => Self::ReviewRequested,
            Listing::Drafts => Self::Drafts,
            Listing::Closed => Self::Closed,
        }
    }
}

pub fn sections() -> Vec<settings::Section> {
    vec![
        settings::Section {
            title: "Glean",
            path: Vec::new(),
            fields: ::config::fields::<Config>(),
        },
        sift::config::section(),
    ]
}
