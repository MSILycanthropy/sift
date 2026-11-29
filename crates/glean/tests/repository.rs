//! That Glean finds the forge and the repository behind a git repository's remotes.

use std::path::{Path, PathBuf};
use std::process::Command;

use glean::model::{Error, Remote, Repository};

fn named(owner: &str, name: &str) -> Repository {
    Repository { owner: owner.to_owned(), name: name.to_owned() }
}

fn hosted(host: &str, owner: &str, name: &str) -> Remote {
    Remote { host: host.to_owned(), repository: named(owner, name) }
}

fn scratch(test: &str, remotes: &[(&str, &str)]) -> PathBuf {
    let directory = std::env::temp_dir().join(format!("glean-{}-{test}", std::process::id()));
    if directory.exists() {
        std::fs::remove_dir_all(&directory).expect("an old scratch repository can be removed");
    }
    std::fs::create_dir_all(&directory).expect("a scratch directory can be made");
    git(&directory, &["init", "-q"]);
    for (remote, url) in remotes {
        git(&directory, &["remote", "add", remote, url]);
    }
    directory
}

fn git(directory: &Path, arguments: &[&str]) {
    let status =
        Command::new("git").arg("-C").arg(directory).args(arguments).status().expect("git runs");
    assert!(status.success(), "git {arguments:?} succeeds");
}

#[test]
fn ssh_https_and_scheme_ssh_urls_all_name_the_same_repository() {
    for url in [
        "git@github.com:MSILycanthropy/sift.git",
        "git@github.com:MSILycanthropy/sift",
        "ssh://git@github.com/MSILycanthropy/sift.git",
        "https://github.com/MSILycanthropy/sift.git",
        "https://github.com/MSILycanthropy/sift/",
        "https://github.com/MSILycanthropy/sift\n",
        "https://GitHub.com/MSILycanthropy/sift",
    ] {
        let found = Remote::parse(url);
        assert_eq!(found, Some(Remote::on_github(named("MSILycanthropy", "sift"))), "{url}");
    }
}

#[test]
fn a_url_on_another_forge_names_its_host() {
    for (url, host) in [
        ("git@gitlab.com:someone/project.git", "gitlab.com"),
        ("https://codeberg.org/someone/project", "codeberg.org"),
        ("ssh://git@codeberg.org/someone/project.git", "codeberg.org"),
        ("ssh://git@git.example.org:2222/someone/project.git", "git.example.org"),
        ("https://git.example.org:3000/someone/project.git", "git.example.org:3000"),
        ("https://someone:secret@git.example.org/someone/project", "git.example.org"),
    ] {
        assert_eq!(Remote::parse(url), Some(hosted(host, "someone", "project")), "{url}");
    }
}

#[test]
fn a_url_without_a_host_and_both_an_owner_and_a_name_names_no_repository() {
    for url in [
        "/srv/git/project.git",
        "https://github.com/",
        "https://github.com/someone",
        "https://github.com//project",
        "https://github.com/someone/project/tree/main",
        "https:///someone/project",
    ] {
        assert_eq!(Remote::parse(url), None, "{url}");
    }
}

#[test]
fn a_repository_reads_as_owner_slash_name() {
    assert_eq!(named("MSILycanthropy", "sift").to_string(), "MSILycanthropy/sift");
}

#[test]
fn in_a_fork_the_upstream_remote_wins_over_origin() {
    let directory = scratch(
        "fork",
        &[
            ("origin", "git@github.com:someone/sift.git"),
            ("upstream", "git@github.com:MSILycanthropy/sift.git"),
        ],
    );
    let found = Remote::of(&directory).ok();
    assert_eq!(found, Some(Remote::on_github(named("MSILycanthropy", "sift"))));
}

#[test]
fn without_an_upstream_the_origin_remote_is_used() {
    let directory = scratch("origin", &[("origin", "https://github.com/someone/project.git")]);
    let found = Remote::of(&directory).ok();
    assert_eq!(found, Some(Remote::on_github(named("someone", "project"))));
}

#[test]
fn an_upstream_on_another_forge_still_wins_over_origin() {
    let directory = scratch(
        "mirror",
        &[
            ("upstream", "https://codeberg.org/someone/project"),
            ("origin", "git@github.com:someone/project.git"),
        ],
    );
    let found = Remote::of(&directory).ok();
    assert_eq!(found, Some(hosted("codeberg.org", "someone", "project")));
}

#[test]
fn an_upstream_that_is_no_forge_url_falls_back_to_origin() {
    let directory = scratch(
        "local",
        &[("upstream", "/srv/git/project.git"), ("origin", "git@github.com:someone/project.git")],
    );
    let found = Remote::of(&directory).ok();
    assert_eq!(found, Some(Remote::on_github(named("someone", "project"))));
}

#[test]
fn a_repository_with_no_remote_says_so() {
    let directory = scratch("bare", &[]);
    assert!(matches!(Remote::of(&directory), Err(Error::NoRemote)));
}

#[test]
fn a_directory_outside_any_repository_says_so() {
    let directory = std::env::temp_dir().join(format!("glean-{}-outside", std::process::id()));
    std::fs::create_dir_all(&directory).expect("a scratch directory can be made");
    assert!(matches!(Remote::of(&directory), Err(Error::NotARepository(_))));
}

#[test]
fn an_owner_and_name_name_a_repository() {
    let named_on_the_command_line = "MSILycanthropy/gamers".parse::<Repository>().ok();
    assert_eq!(named_on_the_command_line, Some(named("MSILycanthropy", "gamers")));
}

#[test]
fn a_repository_name_reads_back_as_written() {
    let repository: Repository = "rust-lang/rust.vim".parse().expect("the name is well formed");
    assert_eq!(repository.to_string(), "rust-lang/rust.vim");
}

#[test]
fn a_name_without_exactly_one_owner_and_one_name_is_refused() {
    for text in [
        "",
        "gamers",
        "/gamers",
        "MSILycanthropy/",
        "a/b/c",
        "MSI Lycanthropy/gamers",
        "MSILycanthropy/gamers\r",
        "MSILycanthropy/ga\u{1b}mers",
        "owner:x/gamers",
    ] {
        let refused = text.parse::<Repository>();
        assert!(
            matches!(refused, Err(Error::NotARepositoryName(ref given)) if given == text),
            "{text:?}"
        );
    }
}
