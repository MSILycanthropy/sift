//! That a pull request's commits are fetched into the clone without touching its refs, and read as changes.

use std::path::{Path, PathBuf};
use std::process::Command;

use glean::checkout::{Checkout, Error};
use glean::github::Client;
use glean::model::{Branch, PullRequest, Repository, State};
use jiff::Timestamp;
use sift::git::{Snapshot, Status};

fn git(root: &Path, arguments: &[&str]) -> String {
    let output = Command::new("git")
        .current_dir(root)
        .args(["-c", "user.email=glean@example.com", "-c", "user.name=Glean"])
        .args(arguments)
        .output()
        .expect("git is on PATH");
    assert!(output.status.success(), "git {arguments:?} failed");

    String::from_utf8_lossy(&output.stdout).trim().to_owned()
}

fn commit(root: &Path, path: &str, text: &str, message: &str) -> String {
    std::fs::write(root.join(path), text).expect("the fixture directory is writable");
    git(root, &["add", "--all"]);
    git(root, &["commit", "--quiet", "--message", message]);

    git(root, &["rev-parse", "HEAD"])
}

fn sift() -> Repository {
    Repository { owner: "MSILycanthropy".to_owned(), name: "sift".to_owned() }
}

/// A forge holding one repository, a clone of it made before its pull
/// request was pushed, and that pull request.
struct Fixture {
    forge: PathBuf,
    clone: PathBuf,
    pull_request: PullRequest,
}

fn fixture(name: &str) -> Fixture {
    let directory = Path::new(env!("CARGO_MANIFEST_DIR")).join("target/fixtures").join(name);
    std::fs::remove_dir_all(&directory).ok();
    let forge = directory.join("forge");
    let hosted = forge.join("MSILycanthropy/sift");
    let clone = directory.join("clone");
    std::fs::create_dir_all(&hosted).expect("the fixture directory is creatable");

    git(&hosted, &["init", "--quiet", "--initial-branch", "main"]);
    git(&hosted, &["config", "uploadpack.allowAnySHA1InWant", "true"]);
    commit(&hosted, "kept.txt", "kept\n", "base");
    let base = commit(&hosted, "total.rs", "let total = 1;\n", "main moves on");
    git(&directory, &["clone", "--quiet", hosted.to_str().expect("a UTF-8 path"), "clone"]);
    git(&clone, &["remote", "set-url", "origin", "https://github.com/MSILycanthropy/sift.git"]);

    git(&hosted, &["switch", "--quiet", "--create", "feature"]);
    commit(&hosted, "total.rs", "let total = 42;\n", "change the total");
    let head = commit(&hosted, "new.rs", "fn new() {}\n", "add a file");
    git(&hosted, &["switch", "--quiet", "main"]);

    let pull_request = PullRequest {
        id: "PR_1".to_owned(),
        number: 1,
        url: "https://github.com/MSILycanthropy/sift/pull/1".to_owned(),
        title: "Change the total".to_owned(),
        author: "alice".to_owned(),
        state: State::Open,
        base: Branch { name: "main".to_owned(), commit: base },
        head: Branch { name: "feature".to_owned(), commit: head },
        created: Timestamp::UNIX_EPOCH,
        updated: Timestamp::UNIX_EPOCH,
        labels: Vec::new(),
        comments: 0,
        standing: None,
    };

    Fixture { forge, clone, pull_request }
}

fn client(fixture: &Fixture) -> Client {
    Client::at("http://unused.invalid/graphql", "secret".to_owned())
        .fetching_from(fixture.forge.to_str().expect("a UTF-8 path"))
}

fn has(clone: &Path, commit: &str) -> bool {
    Command::new("git")
        .current_dir(clone)
        .args(["cat-file", "-e", commit])
        .output()
        .expect("git is on PATH")
        .status
        .success()
}

#[test]
fn fetching_brings_the_pull_requests_commits_and_leaves_every_ref_as_it_was() {
    let fixture = fixture("fetching");
    let head = &fixture.pull_request.head.commit;
    let before = git(&fixture.clone, &["for-each-ref"]);
    assert!(!has(&fixture.clone, head));

    client(&fixture)
        .fetch(&fixture.clone, &sift(), &fixture.pull_request)
        .expect("the fetch works");

    assert!(has(&fixture.clone, head));
    assert_eq!(git(&fixture.clone, &["for-each-ref"]), before);
    assert!(!fixture.clone.join(".git/FETCH_HEAD").exists());
    assert_eq!(git(&fixture.clone, &["status", "--short"]), "");
}

#[test]
fn commits_the_clone_already_holds_are_not_asked_for() {
    let fixture = fixture("held");
    client(&fixture)
        .fetch(&fixture.clone, &sift(), &fixture.pull_request)
        .expect("the fetch works");
    std::fs::remove_dir_all(&fixture.forge).expect("the forge can be taken away");

    client(&fixture)
        .fetch(&fixture.clone, &sift(), &fixture.pull_request)
        .expect("nothing is fetched, so nothing fails");
}

#[test]
fn a_forge_that_cannot_be_reached_is_an_error() {
    let fixture = fixture("unreachable");
    std::fs::remove_dir_all(&fixture.forge).expect("the forge can be taken away");

    assert!(client(&fixture).fetch(&fixture.clone, &sift(), &fixture.pull_request).is_err());
}

#[test]
fn a_pull_requests_changes_are_its_head_against_where_it_left_its_base() {
    let fixture = fixture("changes");
    client(&fixture)
        .fetch(&fixture.clone, &sift(), &fixture.pull_request)
        .expect("the fetch works");
    let checkout = Checkout::of(&fixture.clone, &sift()).expect("the clone is of sift");
    let read = checkout.changes(&fixture.pull_request).expect("the changes read");

    let changed: Vec<(Status, PathBuf)> =
        read.changes.iter().map(|change| (change.status, change.path.clone())).collect();
    assert_eq!(
        changed,
        [(Status::Added, PathBuf::from("new.rs")), (Status::Modified, PathBuf::from("total.rs"))]
    );
    assert_eq!(read.comparison.old, fixture.pull_request.base.commit);
    assert_eq!(read.comparison.new, Snapshot::Revision(fixture.pull_request.head.commit.clone()));
    assert!(read.files.contains(&PathBuf::from("kept.txt")));
}

#[test]
fn a_base_that_moved_on_after_the_branch_left_it_does_not_show_as_a_change() {
    let fixture = fixture("moved");
    let hosted = fixture.forge.join("MSILycanthropy/sift");
    let moved = commit(&hosted, "later.txt", "later\n", "main moves again");
    let pull_request = PullRequest {
        base: Branch { name: "main".to_owned(), commit: moved },
        ..fixture.pull_request.clone()
    };
    client(&fixture).fetch(&fixture.clone, &sift(), &pull_request).expect("the fetch works");
    let checkout = Checkout::of(&fixture.clone, &sift()).expect("the clone is of sift");
    let read = checkout.changes(&pull_request).expect("the changes read");

    assert!(read.changes.iter().all(|change| change.path != Path::new("later.txt")));
    assert_eq!(read.changes.len(), 2);
}

#[test]
fn a_directory_that_is_not_a_clone_of_the_repository_is_refused() {
    let fixture = fixture("unrelated");
    let other = Repository { owner: "ratatui".to_owned(), name: "ratatui".to_owned() };

    let refused = Checkout::of(&fixture.clone, &other).expect_err("the clone is of sift");
    assert!(matches!(refused, Error::NotAClone { .. }));
    assert!(Checkout::of(&std::env::temp_dir(), &sift()).is_err());
}

#[test]
fn a_commits_changes_are_that_commit_against_the_one_before_it() {
    let fixture = fixture("commit");
    client(&fixture)
        .fetch(&fixture.clone, &sift(), &fixture.pull_request)
        .expect("the fetch works");
    let checkout = Checkout::of(&fixture.clone, &sift()).expect("the clone is of sift");
    let head = &fixture.pull_request.head.commit;
    let read = checkout.commit(head).expect("the commit reads");

    let changed: Vec<(Status, PathBuf)> =
        read.changes.iter().map(|change| (change.status, change.path.clone())).collect();
    assert_eq!(changed, [(Status::Added, PathBuf::from("new.rs"))]);
    assert_eq!(read.comparison.old, format!("{head}^"));
    assert_eq!(read.comparison.new, Snapshot::Revision(head.clone()));
}
