//! That Glean asks Forgejo for the right pull requests, and reads its answers into the model.

use std::io::{BufRead, BufReader, Read, Write};
use std::net::TcpListener;
use std::path::Path;
use std::sync::Arc;
use std::thread::{self, JoinHandle};

use glean::forge::{Cursor, Feature, Forge, Page};
use glean::forgejo::{Client, Error};
use glean::model::{
    CheckState, Counts, Details, Filter, MergeMethod, Mergeability, PullRequest, Readiness,
    Repository, ReviewDecision, State, Verdict,
};
use sift::diff::Side;

const PULLS: &str = include_str!("fixtures/forgejo/pulls.json");
const PULL: &str = include_str!("fixtures/forgejo/pull.json");
const HOSTED: &str = include_str!("fixtures/forgejo/repository.json");
const REVIEWS: &str = include_str!("fixtures/forgejo/reviews.json");
const TIMELINE: &str = include_str!("fixtures/forgejo/timeline.json");
const COMMITS: &str = include_str!("fixtures/forgejo/commits.json");
const STATUS: &str = include_str!("fixtures/forgejo/status.json");
const FIRST: &str = include_str!("fixtures/forgejo/comments-40.json");
const SECOND: &str = include_str!("fixtures/forgejo/comments-41.json");
const OPENING: &str = include_str!("fixtures/forgejo/comment-400.json");
const RULES: &str = include_str!("fixtures/forgejo/protections.json");
const PENDING: &str = include_str!("fixtures/forgejo/comments-44.json");

/// What a fake Forgejo answers one request with: a status, a body, and the
/// total it says a listing holds.
struct Answer {
    status: u16,
    body: String,
    total: Option<usize>,
}

impl Answer {
    fn of(body: &str) -> Self {
        Self { status: 200, body: body.to_owned(), total: None }
    }

    fn holding(self, total: usize) -> Self {
        Self { total: Some(total), ..self }
    }
}

/// What a fake Forgejo saw of one request: the method, the path and query
/// asked for, the headers sent with it, and its body if it had one.
struct Asked {
    method: String,
    target: String,
    headers: Vec<String>,
    body: serde_json::Value,
}

fn serving(
    token: Option<&str>,
    requests: usize,
    answer: impl Fn(&str) -> Answer + Send + 'static,
) -> (Client, JoinHandle<Vec<Asked>>) {
    let listener = TcpListener::bind("127.0.0.1:0").expect("a local port is free");
    let address = listener.local_addr().expect("a bound listener has an address");
    let client = Client::at(format!("http://{address}"), token.map(str::to_owned));

    let server = thread::spawn(move || {
        (0..requests)
            .map(|_| {
                let (stream, _) = listener.accept().expect("the client connects");
                let mut reader = BufReader::new(stream);
                let mut lines = Vec::new();
                loop {
                    let mut line = String::new();
                    reader.read_line(&mut line).expect("the request reads");
                    let line = line.trim_end().to_owned();
                    if line.is_empty() {
                        break;
                    }
                    lines.push(line);
                }
                let first = lines.remove(0);
                let mut words = first.split(' ');
                let method = words.next().expect("the request names its method").to_owned();
                let target = words.next().expect("the request names what it asks for").to_owned();
                let length = lines.iter().find_map(|header| {
                    let (name, value) = header.split_once(':')?;
                    name.eq_ignore_ascii_case("content-length").then(|| value.trim().parse().ok())?
                });
                let mut received = vec![0; length.unwrap_or(0)];
                reader.read_exact(&mut received).expect("the body reads");
                let sent = serde_json::from_slice(&received).unwrap_or(serde_json::Value::Null);

                let Answer { status, body, total } = answer(&target);
                let total = total.map_or_else(String::new, |total| format!("x-total-count: {total}\r\n"));
                let response = format!(
                    "HTTP/1.1 {status} Answer\r\ncontent-type: application/json\r\n{total}content-length: {}\r\nconnection: close\r\n\r\n{body}",
                    body.len()
                );
                reader.get_mut().write_all(response.as_bytes()).expect("the answer writes");

                Asked { method, target, headers: lines, body: sent }
            })
            .collect()
    });

    (client, server)
}

fn kit() -> Repository {
    Repository { owner: "tools".to_owned(), name: "kit".to_owned() }
}

fn listed() -> Vec<PullRequest> {
    let (client, _server) = serving(None, 1, |_| Answer::of(PULLS).holding(2));
    client
        .pull_requests(&kit(), Filter::Open, Page::ROWS, None)
        .expect("the listing reads")
        .pull_requests
}

fn opened(target: &str) -> Answer {
    let path = target.split('?').next().unwrap_or(target);
    Answer::of(match path {
        "/api/v1/user" => r#"{ "login": "ethan" }"#,
        "/api/v1/repos/tools/kit" => HOSTED,
        "/api/v1/repos/tools/kit/pulls/5" => PULL,
        "/api/v1/repos/tools/kit/pulls/5/reviews" => REVIEWS,
        "/api/v1/repos/tools/kit/issues/5/timeline" => TIMELINE,
        "/api/v1/repos/tools/kit/pulls/5/commits" => COMMITS,
        "/api/v1/repos/tools/kit/pulls/5/reviews/40/comments" => FIRST,
        "/api/v1/repos/tools/kit/branch_protections" => RULES,
        "/api/v1/repos/tools/kit/pulls/5/reviews/40/comments/400" => OPENING,
        "/api/v1/repos/tools/kit/pulls/5/reviews/41/comments" => SECOND,
        "/api/v1/repos/tools/kit/pulls/5/reviews/44/comments" => PENDING,
        path if path.ends_with("/status") => STATUS,
        _ => "[]",
    })
}

#[test]
fn a_listing_reads_into_pull_requests_with_what_forgejo_already_knows_of_their_standing() {
    let listed = listed();
    let draft = &listed[0];
    let ready = &listed[1];

    assert_eq!(draft.id, "/repos/tools/kit/pulls/7");
    assert_eq!((draft.number, draft.state), (7, State::Draft));
    assert_eq!((draft.author.as_str(), draft.head.name.as_str()), ("ada", "publish"));
    assert_eq!(draft.head.commit, "2222222222222222222222222222222222222222");
    assert_eq!(draft.created, "2026-07-09T08:59:54Z".parse().expect("the time reads"));
    let standing = draft.standing.as_ref().expect("the listing carries a standing");
    assert_eq!((standing.added, standing.removed, standing.changed_files), (33, 0, 1));
    assert_eq!(standing.mergeability, Mergeability::Unknown);

    assert_eq!((ready.state, ready.comments), (State::Open, 2));
    let labels: Vec<&str> = ready.labels.iter().map(|label| label.name.as_str()).collect();
    assert_eq!(labels, ["bug", "ui"]);
    assert_eq!(ready.labels[1].color, hue::Rgb::new(0x00, 0x52, 0xcc));
    let standing = ready.standing.as_ref().expect("the listing carries a standing");
    assert_eq!(standing.mergeability, Mergeability::Clean);
    assert_eq!(standing.requested_reviewers, ["linus"]);
}

#[test]
fn open_pull_requests_are_asked_for_most_recently_updated_first() {
    let (client, server) = serving(None, 1, |_| Answer::of("[]").holding(0));
    client.pull_requests(&kit(), Filter::Open, Page::ROWS, None).expect("the listing reads");
    let asked = server.join().expect("the server answers").remove(0);

    assert_eq!(
        asked.target,
        "/api/v1/repos/tools/kit/pulls?state=open&sort=recentupdate&page=1&limit=20"
    );
    assert!(!asked.headers.iter().any(|header| header.starts_with("authorization")));
}

#[test]
fn the_closed_filter_asks_for_closed_pull_requests() {
    let (client, server) = serving(None, 1, |_| Answer::of("[]").holding(0));
    client.pull_requests(&kit(), Filter::Closed, Page::ROWS, None).expect("the listing reads");
    let asked = server.join().expect("the server answers").remove(0);

    assert!(asked.target.contains("state=closed"), "{}", asked.target);
}

#[test]
fn signed_in_the_token_goes_with_every_request_and_mine_asks_by_who_it_names() {
    let (client, server) = serving(Some("secret"), 2, |target| match target {
        "/api/v1/user" => Answer::of(r#"{ "login": "ethan" }"#),
        _ => Answer::of("[]").holding(0),
    });
    let client = client.identified().expect("the token names someone");
    let page =
        client.pull_requests(&kit(), Filter::Mine, Page::ROWS, None).expect("the listing reads");
    let asked = server.join().expect("the server answers");

    assert_eq!(page.viewer, "ethan");
    assert!(asked[1].target.ends_with("&poster=ethan"), "{}", asked[1].target);
    assert!(
        asked.iter().all(|asked| asked.headers.contains(&"authorization: token secret".to_owned()))
    );
}

#[test]
fn a_listing_with_more_than_it_returned_says_which_page_comes_next() {
    let (client, server) = serving(None, 2, |target| {
        let page = if target.contains("page=2") { "[]" } else { PULLS };
        Answer::of(page).holding(45)
    });
    let first = client.pull_requests(&kit(), Filter::Open, 2, None).expect("the listing reads");
    assert_eq!(first.next, Some(Cursor::new("2")));

    let second = client
        .pull_requests(&kit(), Filter::Open, Page::ROWS, first.next.as_ref())
        .expect("the second page reads");
    assert_eq!(second.next, None);
    let asked = server.join().expect("the server answers");
    assert!(asked[1].target.contains("page=2&limit=20"), "{}", asked[1].target);
}

#[test]
fn a_listing_that_holds_no_more_has_no_next_page() {
    let (client, _server) = serving(None, 1, |_| Answer::of(PULLS).holding(2));
    let page =
        client.pull_requests(&kit(), Filter::Open, Page::ROWS, None).expect("the listing reads");

    assert_eq!(page.next, None);
    assert_eq!(page.viewer, "");
}

#[test]
fn counts_are_the_totals_forgejo_sends_with_each_listing() {
    let (client, _server) = serving(Some("secret"), 4, |target| {
        if target == "/api/v1/user" {
            return Answer::of(r#"{ "login": "ethan" }"#);
        }
        let total = match (target.contains("state=closed"), target.contains("poster=ethan")) {
            (true, _) => 40,
            (_, true) => 2,
            _ => 9,
        };
        Answer::of("[]").holding(total)
    });
    let client = client.identified().expect("the token names someone");

    assert_eq!(
        client.counts(&kit()).expect("the counts read"),
        Counts { open: 9, mine: 2, closed: 40, ..Counts::default() }
    );
}

#[test]
fn a_standing_adds_the_checks_and_the_reviews_to_what_the_listing_knew() {
    let ready = listed().remove(1);
    let (client, _server) = serving(None, 2, opened);
    let stood: Vec<_> =
        client.standings(&kit(), std::slice::from_ref(&ready)).into_iter().collect();
    let (id, standing) =
        stood.into_iter().next().expect("one group answers").expect("the standing reads").remove(0);

    assert_eq!(id, "/repos/tools/kit/pulls/5");
    assert_eq!(standing.checks, Some(CheckState::Failed));
    assert_eq!(standing.review_decision, Some(ReviewDecision::Approved));
    assert_eq!((standing.added, standing.removed, standing.changed_files), (120, 14, 4));
}

#[test]
fn an_opened_pull_request_reads_its_timeline_threads_reviewers_and_checks() {
    let (client, _server) = serving(Some("secret"), 11, opened);
    let client = client.identified().expect("the token names someone");
    let details = client.details(&kit(), 5).expect("the details read");

    insta::assert_debug_snapshot!(details);
}

fn detailed(answer: impl Fn(&str) -> Option<String> + Send + 'static) -> Details {
    let (client, _server) = serving(Some("secret"), 11, move |target| {
        let path = target.split('?').next().unwrap_or(target);
        answer(path).map_or_else(|| opened(target), |body| Answer::of(&body))
    });
    let client = client.identified().expect("the token names someone");

    client.details(&kit(), 5).expect("the details read")
}

#[test]
fn a_rule_on_the_base_branch_that_is_not_met_blocks_the_merge_and_an_admin_may_bypass_it() {
    let details = detailed(|_| None);

    assert_eq!(details.readiness, Readiness::Blocked);
    assert!(details.can_bypass);
    assert!(details.auto_merge_allowed);
    assert_eq!(details.auto_merge, None);
}

#[test]
fn a_rule_that_binds_admins_too_cannot_be_bypassed() {
    let details = detailed(|path| {
        path.ends_with("/branch_protections")
            .then(|| RULES.replace(r#""apply_to_admins": false"#, r#""apply_to_admins": true"#))
    });

    assert_eq!(details.readiness, Readiness::Blocked);
    assert!(!details.can_bypass);
}

#[test]
fn a_pull_request_that_meets_its_rule_or_has_none_is_clean() {
    let passing = STATUS.replace("failure", "success");
    let met = detailed(move |path| path.ends_with("/status").then(|| passing.clone()));
    assert_eq!(met.readiness, Readiness::Clean);

    let free = detailed(|path| path.ends_with("/branch_protections").then(|| "[]".to_owned()));
    assert_eq!((free.readiness, free.can_bypass), (Readiness::Clean, false));
}

#[test]
fn a_merge_scheduled_and_not_cancelled_since_shows_as_auto_merge_with_the_usual_method() {
    let scheduled = |cancelled: bool| {
        let mut entries: Vec<serde_json::Value> =
            serde_json::from_str(TIMELINE).expect("the fixture is JSON");
        let mut entry = entries[0].clone();
        entry["type"] = "pull_scheduled_merge".into();
        entries.push(entry.clone());
        if cancelled {
            entry["type"] = "pull_cancel_scheduled_merge".into();
            entries.push(entry);
        }
        let entries = serde_json::Value::from(entries).to_string();
        detailed(move |path| path.ends_with("/timeline").then(|| entries.clone()))
    };

    assert_eq!(scheduled(false).auto_merge, Some(MergeMethod::Squash));
    assert_eq!(scheduled(true).auto_merge, None);
}

#[test]
fn a_refused_token_says_to_check_it() {
    let (client, _server) = serving(Some("stale"), 1, |_| Answer {
        status: 401,
        body: r#"{ "message": "invalid username, password or token" }"#.to_owned(),
        total: None,
    });

    assert!(matches!(client.identified(), Err(Error::Unauthorized)));
}

#[test]
fn a_repository_forgejo_does_not_show_reads_as_not_found_with_its_words() {
    let (client, _server) = serving(None, 1, |_| Answer {
        status: 404,
        body: r#"{ "message": "The target couldn't be found." }"#.to_owned(),
        total: None,
    });
    let refused = client.pull_requests(&kit(), Filter::Open, Page::ROWS, None);

    assert!(
        matches!(refused, Err(Error::NotFound(ref message)) if message == "The target couldn't be found.")
    );
}

#[test]
fn a_host_that_tells_its_forgejo_version_is_forgejo_and_one_that_does_not_is_not() {
    let (client, server) =
        serving(None, 1, |_| Answer::of(r#"{ "version": "17.0.0+gitea-1.22.0" }"#));
    let address = format!("{client:?}");
    let address = address.split('"').nth(1).expect("the client shows its address").to_owned();
    assert!(Client::answers(&address));
    let asked = server.join().expect("the server answers").remove(0);
    assert_eq!(asked.target, "/api/forgejo/v1/version");

    let (client, _server) =
        serving(None, 1, |_| Answer { status: 404, body: "Not found".to_owned(), total: None });
    let address = format!("{client:?}");
    let address = address.split('"').nth(1).expect("the client shows its address").to_owned();
    assert!(!Client::answers(&address));
}

#[test]
fn forgejo_offers_drafts_reopening_and_asking_for_changes_but_not_what_it_has_no_way_to_do() {
    let signed_out: Arc<dyn Forge> = Arc::new(Client::at("http://unused.invalid", None));
    let features = signed_out.features();
    assert_eq!(features.filters(), [Filter::Open, Filter::Closed]);
    for feature in [Feature::Drafts, Feature::Reopen, Feature::RequestChanges] {
        assert!(features.has(feature), "{feature:?}");
    }
    for feature in [Feature::ResolveThreads, Feature::ViewedFiles] {
        assert!(!features.has(feature), "{feature:?}");
    }

    let refused = signed_out.resolve("anything", true).expect_err("there is no way to resolve");
    assert_eq!(refused.to_string(), "Forgejo has no way to do that from outside its own pages");

    let (client, _server) = serving(Some("secret"), 1, opened);
    let signed_in: Arc<dyn Forge> = Arc::new(client.identified().expect("the token names someone"));
    assert_eq!(signed_in.features().filters(), [Filter::Open, Filter::Mine, Filter::Closed]);
}

fn wrote(requests: usize, write: impl FnOnce(&Client, &PullRequest)) -> Vec<Asked> {
    let ready = listed().remove(1);
    let (client, server) = serving(Some("secret"), requests + 1, opened);
    let client = client.identified().expect("the token names someone");
    write(&client, &ready);

    server.join().expect("the server answers").split_off(1)
}

fn sent(asked: &Asked) -> (&str, &str, String) {
    (asked.method.as_str(), asked.target.as_str(), asked.body.to_string())
}

#[test]
fn a_comment_is_posted_to_the_pull_requests_issue() {
    let asked = wrote(1, |client, ready| client.comment(ready, "Looks good").expect("it posts"));

    assert_eq!(
        sent(&asked[0]),
        (
            "POST",
            "/api/v1/repos/tools/kit/issues/5/comments",
            r#"{"body":"Looks good"}"#.to_owned()
        )
    );
}

#[test]
fn a_reply_joins_the_review_that_opened_the_thread_on_the_same_line() {
    let thread = "/repos/tools/kit/pulls/5/reviews/40/comments/400";
    let asked = wrote(2, |client, _| client.reply(thread, "Agreed").expect("it posts"));

    assert_eq!(
        (asked[0].method.as_str(), asked[0].target.as_str()),
        ("GET", "/api/v1/repos/tools/kit/pulls/5/reviews/40/comments/400")
    );
    assert_eq!(
        sent(&asked[1]),
        (
            "POST",
            "/api/v1/repos/tools/kit/pulls/5/reviews/40/comments",
            r#"{"body":"Agreed","new_position":11,"old_position":0,"path":"src/wrap.rs"}"#
                .to_owned()
        )
    );
}

#[test]
fn a_comment_on_a_line_sent_at_once_is_a_review_of_its_own() {
    let asked = wrote(1, |client, ready| {
        client
            .thread(ready, Path::new("src/lines.rs"), Side::Old, &(6..=8), "Why?", false)
            .expect("it posts");
    });

    assert_eq!(
        sent(&asked[0]),
        (
            "POST",
            "/api/v1/repos/tools/kit/pulls/5/reviews",
            r#"{"body":"","comments":[{"body":"Why?","new_position":0,"old_position":8,"path":"src/lines.rs"}],"event":"COMMENT"}"#.to_owned()
        )
    );
}

#[test]
fn a_comment_held_for_a_review_goes_to_a_draft_review_which_forgejo_starts_or_adds_to() {
    let asked = wrote(1, |client, ready| {
        client
            .thread(ready, Path::new("src/wrap.rs"), Side::New, &(12..=12), "Hm", true)
            .expect("it posts");
    });

    assert_eq!(
        sent(&asked[0]),
        (
            "POST",
            "/api/v1/repos/tools/kit/pulls/5/reviews",
            r#"{"body":"Draft review","comments":[{"body":"Hm","new_position":12,"old_position":0,"path":"src/wrap.rs"}],"event":"PENDING"}"#.to_owned()
        )
    );
}

#[test]
fn a_review_is_submitted_new_or_as_the_draft_it_finishes() {
    let draft = "/repos/tools/kit/pulls/5/reviews/44";
    let asked = wrote(2, |client, ready| {
        client.review(ready, None, Verdict::Approve, "Ship it").expect("it posts");
        client.review(ready, Some(draft), Verdict::RequestChanges, "").expect("it posts");
    });

    assert_eq!(
        sent(&asked[0]),
        (
            "POST",
            "/api/v1/repos/tools/kit/pulls/5/reviews",
            r#"{"body":"Ship it","comments":[],"event":"APPROVED"}"#.to_owned()
        )
    );
    assert_eq!(
        sent(&asked[1]),
        (
            "POST",
            "/api/v1/repos/tools/kit/pulls/5/reviews/44",
            r#"{"body":"","comments":[],"event":"REQUEST_CHANGES"}"#.to_owned()
        )
    );
}

#[test]
fn a_comment_is_edited_where_issue_comments_live_wherever_it_was_said() {
    let asked = wrote(2, |client, _| {
        client.edit("/repos/tools/kit/issues/comments/5", "Better.").expect("it edits");
        client
            .edit("/repos/tools/kit/pulls/5/reviews/40/comments/400", "Better.")
            .expect("it edits");
    });

    assert_eq!(
        (asked[0].method.as_str(), asked[0].target.as_str()),
        ("PATCH", "/api/v1/repos/tools/kit/issues/comments/5")
    );
    assert_eq!(asked[0].body["body"], "Better.");
    assert_eq!(
        (asked[1].method.as_str(), asked[1].target.as_str()),
        ("PATCH", "/api/v1/repos/tools/kit/issues/comments/400")
    );
}

#[test]
fn a_draft_review_and_a_comment_are_deleted_where_they_live() {
    let asked = wrote(2, |client, _| {
        client.discard("/repos/tools/kit/pulls/5/reviews/44").expect("it deletes");
        client.delete("/repos/tools/kit/issues/comments/5").expect("it deletes");
    });

    assert_eq!(
        (asked[0].method.as_str(), asked[0].target.as_str()),
        ("DELETE", "/api/v1/repos/tools/kit/pulls/5/reviews/44")
    );
    assert_eq!(
        (asked[1].method.as_str(), asked[1].target.as_str()),
        ("DELETE", "/api/v1/repos/tools/kit/issues/comments/5")
    );
}

#[test]
fn merging_names_the_method_and_closing_and_reopening_set_the_state() {
    let asked = wrote(3, |client, ready| {
        client.merge(ready, MergeMethod::Squash, false).expect("it merges");
        client.close(ready, true).expect("it closes");
        client.close(ready, false).expect("it reopens");
    });

    assert_eq!(
        sent(&asked[0]),
        ("POST", "/api/v1/repos/tools/kit/pulls/5/merge", r#"{"Do":"squash"}"#.to_owned())
    );
    assert_eq!(
        sent(&asked[1]),
        ("PATCH", "/api/v1/repos/tools/kit/pulls/5", r#"{"state":"closed"}"#.to_owned())
    );
    assert_eq!(asked[2].body.to_string(), r#"{"state":"open"}"#);
}

#[test]
fn a_bypass_forces_the_merge_and_auto_merge_waits_for_checks_or_is_cancelled() {
    let asked = wrote(3, |client, ready| {
        client.merge(ready, MergeMethod::Merge, true).expect("it merges");
        client.automerge(ready, Some(MergeMethod::Rebase)).expect("it schedules");
        client.automerge(ready, None).expect("it cancels");
    });

    assert_eq!(asked[0].body.to_string(), r#"{"Do":"merge","force_merge":true}"#);
    assert_eq!(
        sent(&asked[1]),
        (
            "POST",
            "/api/v1/repos/tools/kit/pulls/5/merge",
            r#"{"Do":"rebase","merge_when_checks_succeed":true}"#.to_owned()
        )
    );
    assert_eq!(
        (asked[2].method.as_str(), asked[2].target.as_str()),
        ("DELETE", "/api/v1/repos/tools/kit/pulls/5/merge")
    );
}

#[test]
fn a_draft_is_made_and_unmade_by_the_prefix_on_its_title() {
    let asked = wrote(3, |client, ready| {
        client.draft(ready, true).expect("it retitles");
        client.draft(ready, true).expect("it retitles");
        let drafted =
            PullRequest { title: "[wip] WIP: Wrap long lines".to_owned(), ..ready.clone() };
        client.draft(&drafted, false).expect("it retitles");
    });

    assert_eq!(
        sent(&asked[0]),
        (
            "PATCH",
            "/api/v1/repos/tools/kit/pulls/5",
            r#"{"title":"WIP: Wrap long lines"}"#.to_owned()
        )
    );
    assert_eq!(asked[1].body.to_string(), r#"{"title":"WIP: Wrap long lines"}"#);
    assert_eq!(asked[2].body.to_string(), r#"{"title":"Wrap long lines"}"#);
}

#[test]
fn a_write_forgejo_refuses_says_why_in_its_words() {
    let ready = listed().remove(1);
    let (client, _server) = serving(Some("secret"), 1, |_| Answer {
        status: 405,
        body: r#"{ "message": "Please try again later" }"#.to_owned(),
        total: None,
    });
    let refused =
        client.merge(&ready, MergeMethod::Merge, false).expect_err("the merge is refused");

    assert_eq!(refused.to_string(), "Forgejo answered 405: Please try again later");
}
