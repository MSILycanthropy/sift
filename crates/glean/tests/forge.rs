//! That a forge says what it can do, that GitHub answers as one, and that a host is known for the forge it runs.

use std::collections::BTreeMap;
use std::path::Path;
use std::sync::Arc;

use config::Settings;
use glean::config::Config;
use glean::forge::{Error, Feature, Features, Forge, Kind, connect};
use glean::github::Client;
use glean::model::{Filter, Remote, Repository};
use glean::page;

#[test]
fn github_does_everything_glean_offers() {
    let forge: Arc<dyn Forge> =
        Arc::new(Client::at("http://unused.invalid/graphql", "secret".to_owned()));
    let features = forge.features();

    assert_eq!(features, Features::all());
    assert!(Feature::ALL.iter().all(|feature| features.has(*feature)));
    assert_eq!(features.filters(), Filter::ALL);
}

#[test]
fn a_feature_taken_away_is_the_only_one_missing() {
    let features = Features::all().without(Feature::ResolveThreads);

    assert!(!features.has(Feature::ResolveThreads));
    assert!(features.has(Feature::Drafts));
}

#[test]
fn a_forge_lists_only_the_filters_it_was_given() {
    let features = Features::all().listing([Filter::Open, Filter::Closed]);

    assert_eq!(features.filters(), [Filter::Open, Filter::Closed]);
}

#[test]
fn a_command_for_a_missing_feature_loses_its_keys() {
    let features = Features::all().without(Feature::ResolveThreads).without(Feature::Drafts);
    let keymap = page::keymap()
        .expect("the page's keys do not clash")
        .retain(|binding| features.binds(binding.name));
    let names: Vec<&str> = keymap.names().collect();

    assert!(!names.contains(&"resolve-thread"));
    assert!(!names.contains(&"resolved-threads"));
    assert!(!names.contains(&"convert-to-draft"));
    assert!(names.contains(&"reply"));
    assert!(names.contains(&"merge"));
}

#[test]
fn github_codeberg_and_bitbucket_are_known_without_being_named() {
    let chosen = BTreeMap::new();

    assert_eq!(Kind::of("github.com", &chosen), Some(Kind::GitHub));
    assert_eq!(Kind::of("codeberg.org", &chosen), Some(Kind::Forgejo));
    assert_eq!(Kind::of("bitbucket.org", &chosen), Some(Kind::Bitbucket));
    assert_eq!(Kind::of("git.example.org", &chosen), None);
}

#[test]
fn the_settings_file_says_what_forge_a_host_runs_over_what_glean_knows() {
    let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/forges.toml");
    let config: Config = Settings::read::<Config>(&path)
        .expect("the fixture reads")
        .parse()
        .expect("every key is known");

    assert_eq!(Kind::of("git.example.org", &config.forges), Some(Kind::Forgejo));
    assert_eq!(Kind::of("codeberg.org", &config.forges), Some(Kind::GitHub));
}

#[test]
fn a_host_nobody_can_place_is_refused_with_the_setting_that_places_it() {
    let remote = Remote {
        host: "forge.invalid".to_owned(),
        repository: Repository { owner: "someone".to_owned(), name: "project".to_owned() },
    };
    let Err(refused) = connect(&remote, &BTreeMap::new()) else {
        panic!("a host that does not answer is no forge Glean knows");
    };

    assert!(matches!(refused, Error::Unknown(ref host) if host == "forge.invalid"));
    insta::assert_snapshot!(refused.to_string());
}
