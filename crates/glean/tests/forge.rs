//! That a forge says what it can do, and that GitHub answers as one.

use std::sync::Arc;

use glean::forge::{Feature, Features, Forge};
use glean::github::Client;
use glean::model::Filter;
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
