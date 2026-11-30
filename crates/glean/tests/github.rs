//! That Glean asks GitHub for the right pull requests, and reads its answers into the model.

use std::io::{BufRead, BufReader, Read, Write};
use std::net::TcpListener;
use std::path::{Path, PathBuf};
use std::thread::{self, JoinHandle};

use glean::forge::Page;
use glean::github::{Client, Error, Result};
use glean::model::{
    Activity, Check, CheckState, Counts, Filter, MergeMethod, PullRequest, Repository, Severity,
    Standing, Verdict,
};
use jiff::Timestamp;
use sift::diff::Side;

const LISTED: &str = include_str!("fixtures/pull_requests.json");
const STANDINGS: &str = include_str!("fixtures/standings.json");
const COUNTS: &str = include_str!("fixtures/counts.json");
const DETAILS: &str = include_str!("fixtures/details.json");

/// What a fake GitHub saw of one request it answered.
struct Asked {
    headers: Vec<String>,
    body: serde_json::Value,
}

fn serving(
    requests: usize,
    answer: impl Fn(&serde_json::Value) -> (u16, String) + Send + 'static,
) -> (Client, JoinHandle<Vec<Asked>>) {
    let listener = TcpListener::bind("127.0.0.1:0").expect("a local port is free");
    let address = listener.local_addr().expect("a bound listener has an address");
    let client = Client::at(format!("http://{address}/graphql"), "secret".to_owned());

    let server = thread::spawn(move || {
        (0..requests)
            .map(|_| {
                let (stream, _) = listener.accept().expect("the client connects");
                let mut reader = BufReader::new(stream);
                let mut headers = Vec::new();
                loop {
                    let mut line = String::new();
                    reader.read_line(&mut line).expect("the request reads");
                    let line = line.trim_end().to_owned();
                    if line.is_empty() {
                        break;
                    }
                    headers.push(line);
                }
                let length = headers
                    .iter()
                    .find_map(|header| {
                        let (name, value) = header.split_once(':')?;
                        name.eq_ignore_ascii_case("content-length")
                            .then(|| value.trim().parse().ok())?
                    })
                    .unwrap_or(0);
                let mut received = vec![0; length];
                reader.read_exact(&mut received).expect("the body reads");
                let body: serde_json::Value = match length {
                    0 => serde_json::Value::Null,
                    _ => serde_json::from_slice(&received).expect("the request is JSON"),
                };

                let (status, answer) = answer(&body);
                let response = format!(
                    "HTTP/1.1 {status} Answer\r\ncontent-type: application/json\r\ncontent-length: {}\r\nconnection: close\r\n\r\n{answer}",
                    answer.len()
                );
                reader.get_mut().write_all(response.as_bytes()).expect("the answer writes");

                Asked { headers, body }
            })
            .collect()
    });

    (client, server)
}

fn answering(status: u16, answer: impl Into<String>) -> (Client, JoinHandle<Vec<Asked>>) {
    let answer = answer.into();
    serving(1, move |_| (status, answer.clone()))
}

fn sift() -> Repository {
    Repository { owner: "MSILycanthropy".to_owned(), name: "sift".to_owned() }
}

fn asked(filter: Filter) -> Asked {
    let (client, server) = answering(200, LISTED);
    client.pull_requests(&sift(), filter, Page::ROWS, None).expect("the listing reads");
    server.join().expect("the server answers").remove(0)
}

fn listed(filter: Filter) -> Vec<PullRequest> {
    let (client, _server) = answering(200, LISTED);
    client
        .pull_requests(&sift(), filter, Page::ROWS, None)
        .expect("the listing reads")
        .pull_requests
}

fn failure(status: u16, answer: impl Into<String>) -> Error {
    let (client, _server) = answering(status, answer);
    client.pull_requests(&sift(), Filter::Open, Page::ROWS, None).expect_err("the listing fails")
}

fn standings(ids: &[&str], answer: impl Into<String>) -> Vec<Result<Vec<(String, Standing)>>> {
    let (client, _server) = answering(200, answer);
    client.standings(&owned(ids)).into_iter().collect()
}

fn owned(ids: &[&str]) -> Vec<String> {
    ids.iter().map(|id| (*id).to_owned()).collect()
}

fn asked_ids(body: &serde_json::Value) -> Vec<String> {
    serde_json::from_value(body["variables"]["ids"].clone()).expect("the ids are strings")
}

fn standing_of(id: &str) -> String {
    format!(
        r#"{{ "id": "{id}", "reviewDecision": null, "mergeable": "MERGEABLE", "additions": 0, "deletions": 0, "changedFiles": 1, "reviewRequests": {{ "nodes": [] }}, "commits": {{ "nodes": [] }} }}"#
    )
}

#[test]
fn a_listing_asks_for_the_repository_with_the_token() {
    let asked = asked(Filter::Open);
    let query = asked.body["query"].as_str().unwrap_or_default();

    assert!(
        asked
            .headers
            .iter()
            .any(|header| header.eq_ignore_ascii_case("authorization: bearer secret"))
    );
    assert_eq!(asked.body["variables"]["owner"], "MSILycanthropy");
    assert_eq!(asked.body["variables"]["name"], "sift");
    assert_eq!(asked.body["variables"]["first"], 20);
    assert_eq!(asked.body["variables"]["after"], serde_json::Value::Null);
    assert!(query.contains("repository(") && query.contains("search("));
}

#[test]
fn each_filter_searches_for_its_own_pull_requests() {
    let cases = [
        (Filter::Open, "is:open"),
        (Filter::Mine, "is:open author:@me"),
        (Filter::ReviewRequested, "is:open review-requested:@me"),
        (Filter::Drafts, "is:open draft:true"),
        (Filter::Closed, "is:closed"),
    ];
    for (filter, qualifiers) in cases {
        let wanted = format!("repo:MSILycanthropy/sift is:pr {qualifiers} sort:updated-desc");
        assert_eq!(asked(filter).body["variables"]["search"], wanted.as_str(), "{filter:?}");
    }
}

#[test]
fn a_listing_reads_open_draft_and_merged_pull_requests_into_the_model_in_order() {
    insta::assert_debug_snapshot!(listed(Filter::Open));
}

#[test]
fn a_refused_token_asks_to_sign_in_again() {
    let refused = failure(401, r#"{"message":"Bad credentials"}"#);
    assert!(matches!(refused, Error::Unauthorized));
}

#[test]
fn any_other_status_carries_githubs_message() {
    let failed = failure(502, r#"{"message":"Server Error"}"#);
    assert!(matches!(failed, Error::Status { status: 502, message } if message == "Server Error"));
}

#[test]
fn a_repository_github_cannot_find_is_an_error_rather_than_an_empty_list() {
    let failed = failure(
        200,
        r#"{"data":{"repository":null,"search":{"nodes":[]}},"errors":[{"type":"NOT_FOUND","message":"Could not resolve to a Repository"}]}"#,
    );
    assert!(
        matches!(failed, Error::NotFound(message) if message == "Could not resolve to a Repository")
    );
}

#[test]
fn a_graphql_error_without_data_carries_its_message() {
    let failed = failure(200, r#"{"data":null,"errors":[{"message":"Something went wrong"}]}"#);
    assert!(matches!(failed, Error::Query(message) if message == "Something went wrong"));
}

#[test]
fn a_timestamp_that_names_no_real_moment_is_refused() {
    for broken in [
        "2026-13-01T00:00:00Z",
        "2026-02-29T00:00:00Z",
        "2026-04-31T00:00:00Z",
        "1900-02-29T00:00:00Z",
        "2026-11-25T24:00:00Z",
        "the day before yesterday",
    ] {
        let failed = failure(200, LISTED.replacen("2024-02-29T23:59:59Z", broken, 1));
        assert!(matches!(failed, Error::Timestamp(ref text) if text == broken), "{broken}");
    }
}

#[test]
fn a_leap_day_in_a_leap_year_reads() {
    let leap = LISTED.replacen("2024-02-29T23:59:59Z", "2000-02-29T12:34:56Z", 1);
    let (client, _server) = answering(200, leap);
    let listed = client
        .pull_requests(&sift(), Filter::Open, Page::ROWS, None)
        .expect("2000 is a leap year")
        .pull_requests;
    assert_eq!(
        listed[1].created,
        Timestamp::from_second(951_827_696).expect("a moment jiff can hold")
    );
}

#[test]
fn control_characters_in_githubs_text_never_reach_the_terminal() {
    let hostile = LISTED
        .replacen(
            "feat(ui): annotations under a line of the diff",
            r"feat\u001b]0;pwned\u0007(ui)\u001b[2J",
            1,
        )
        .replacen(r#""name": "ui""#, r#""name": "u\u009bi""#, 1);
    let (client, _server) = answering(200, hostile);
    let listed = client
        .pull_requests(&sift(), Filter::Open, Page::ROWS, None)
        .expect("the listing reads")
        .pull_requests;
    let standings = standings(&["PR_sift12"], STANDINGS).remove(0).expect("the standing reads");

    assert_eq!(listed[0].title, "feat]0;pwned(ui)[2J");
    let labels: Vec<&str> = listed[0].labels.iter().map(|label| label.name.as_str()).collect();
    assert_eq!(labels, ["ui", "feature"]);
    assert_eq!(standings[0].1.requested_reviewers, ["hubot", "reviewers"]);
}

#[test]
fn a_result_github_could_not_resolve_fails_with_githubs_reason_not_a_shape_error() {
    let unresolved = LISTED.replacen(
        r#""data": {"#,
        r#""errors": [{ "type": "FORBIDDEN", "message": "Resource not accessible by integration" }],
  "data": {"#,
        1,
    );
    let unresolved = unresolved.replacen(
        r#"{
          "__typename": "Issue"
        }"#,
        "null",
        1,
    );
    let failed = failure(200, unresolved);
    assert!(
        matches!(failed, Error::Query(message) if message == "Resource not accessible by integration")
    );
}

#[test]
fn a_null_result_with_no_reason_fails_on_its_shape() {
    let unexplained = LISTED.replacen(
        r#"{
          "__typename": "Issue"
        }"#,
        "null",
        1,
    );
    assert!(matches!(failure(200, unexplained), Error::Decode(_)));
}

#[test]
fn a_page_with_more_after_it_asks_for_the_next_from_where_it_ended() {
    let (client, server) = answering(200, LISTED);
    let first =
        client.pull_requests(&sift(), Filter::Open, Page::ROWS, None).expect("the listing reads");
    server.join().expect("the server answers");

    let (client, server) = answering(200, LISTED);
    client
        .pull_requests(&sift(), Filter::Open, Page::ROWS, first.next.as_ref())
        .expect("the next page reads");
    let asked = server.join().expect("the server answers").remove(0);

    assert_eq!(asked.body["variables"]["after"], "Y3Vyc29yOjIw");
}

#[test]
fn a_listing_says_who_asked_for_it() {
    let (client, _server) = answering(200, LISTED);
    let page =
        client.pull_requests(&sift(), Filter::Open, Page::ROWS, None).expect("the listing reads");

    assert_eq!(page.viewer, "hubot");
}

#[test]
fn a_listing_asks_for_as_many_rows_as_it_is_told_up_to_the_most_github_gives() {
    let rows = |rows: usize| {
        let (client, server) = answering(200, LISTED);
        client.pull_requests(&sift(), Filter::Open, rows, None).expect("the listing reads");
        server.join().expect("the server answers").remove(0).body["variables"]["first"].clone()
    };

    assert_eq!(rows(60), 60);
    assert_eq!(rows(400), Page::MOST);
}

#[test]
fn the_last_page_has_nothing_after_it() {
    let last = LISTED.replacen(r#""hasNextPage": true"#, r#""hasNextPage": false"#, 1);
    let (client, _server) = answering(200, last);
    let page =
        client.pull_requests(&sift(), Filter::Open, Page::ROWS, None).expect("the listing reads");

    assert_eq!(page.next, None);
}

#[test]
fn a_listing_arrives_without_its_standing() {
    assert!(listed(Filter::Open).iter().all(|pull_request| pull_request.standing.is_none()));
}

#[test]
fn standings_are_asked_for_by_id() {
    let (client, server) = answering(200, STANDINGS);
    let ids = owned(&["PR_sift12", "PR_sift13", "PR_sift4"]);
    let _: Vec<_> = client.standings(&ids).into_iter().collect();
    let asked = server.join().expect("the server answers").remove(0);
    let query = asked.body["query"].as_str().unwrap_or_default();

    assert_eq!(asked_ids(&asked.body), ids);
    assert!(query.contains("nodes(ids: $ids)"));
}

#[test]
fn a_listing_carries_each_pull_requests_id() {
    let ids: Vec<String> =
        listed(Filter::Open).into_iter().map(|pull_request| pull_request.id).collect();
    assert_eq!(ids, ["PR_sift12", "PR_sift13", "PR_sift4"]);
}

#[test]
fn standings_read_into_the_model_by_id() {
    insta::assert_debug_snapshot!(standings(&["PR_sift12", "PR_sift13", "PR_sift4"], STANDINGS));
}

#[test]
fn many_standings_are_asked_for_in_groups_of_five_and_all_arrive() {
    let ids: Vec<String> = (1..=12).map(|number| format!("PR_{number:02}")).collect();
    let (client, server) = serving(3, |body| {
        let found: Vec<String> = asked_ids(body).iter().map(|id| standing_of(id)).collect();
        (200, format!(r#"{{ "data": {{ "nodes": [{}] }} }}"#, found.join(", ")))
    });
    let mut arrived: Vec<String> = client
        .standings(&ids)
        .into_iter()
        .flat_map(|answer| answer.expect("each group reads"))
        .map(|(id, _)| id)
        .collect();
    let mut groups: Vec<Vec<String>> = server
        .join()
        .expect("the server answers")
        .iter()
        .map(|asked| asked_ids(&asked.body))
        .collect();
    arrived.sort_unstable();
    groups.sort();

    assert_eq!(arrived, ids);
    assert_eq!(groups, [ids[0..5].to_vec(), ids[5..10].to_vec(), ids[10..12].to_vec()]);
}

#[test]
fn a_group_that_fails_sends_its_error_in_place_of_its_standings() {
    let (client, _server) = answering(401, r#"{"message":"Bad credentials"}"#);
    let answers: Vec<_> = client.standings(&owned(&["PR_sift12"])).into_iter().collect();
    assert!(matches!(answers.as_slice(), [Err(Error::Unauthorized)]));
}

#[test]
fn every_filters_count_is_asked_for_in_one_request() {
    let (client, server) = answering(200, COUNTS);
    let counts = client.counts(&sift()).expect("the counts read");
    let asked = server.join().expect("the server answers").remove(0);

    assert_eq!(counts, Counts { open: 20, mine: 3, review_requested: 1, drafts: 4, closed: 137 });
    insta::assert_snapshot!(
        serde_json::to_string_pretty(&asked.body["variables"]).expect("the variables are JSON")
    );
}

#[test]
fn a_pull_requests_details_read_into_the_model() {
    let (client, server) = answering(200, DETAILS);
    let details = client.details(&sift(), 42).expect("the details read");
    let asked = server.join().expect("the server answers").remove(0);

    assert_eq!(asked.body["variables"]["number"], 42);
    insta::assert_debug_snapshot!(details);
}

fn entries(commit: &str, next: Option<&str>) -> String {
    let (more, cursor) = match next {
        Some(cursor) => (true, format!(r#""{cursor}""#)),
        None => (false, "null".to_owned()),
    };

    format!(
        r#"{{"pageInfo":{{"hasNextPage":{more},"endCursor":{cursor}}},"nodes":[{{"__typename":"PullRequestCommit","commit":{{"oid":"{commit}","messageHeadline":"a commit","authoredDate":"2026-11-24T10:00:00Z","author":null,"statusCheckRollup":null}}}}]}}"#
    )
}

#[test]
fn a_timeline_longer_than_a_page_is_read_until_there_is_no_more() {
    let (client, server) = serving(3, |body| {
        let answer = match body["variables"]["after"].as_str() {
            None => {
                let mut details: serde_json::Value =
                    serde_json::from_str(DETAILS).expect("the fixture is JSON");
                details["data"]["repository"]["pullRequest"]["timelineItems"] =
                    serde_json::from_str(&entries("first", Some("b25l")))
                        .expect("the entries are JSON");
                details.to_string()
            }
            Some("b25l") => format!(
                r#"{{"data":{{"repository":{{"pullRequest":{{"timelineItems":{}}}}}}}}}"#,
                entries("second", Some("dHdv"))
            ),
            Some(_) => format!(
                r#"{{"data":{{"repository":{{"pullRequest":{{"timelineItems":{}}}}}}}}}"#,
                entries("third", None)
            ),
        };
        (200, answer)
    });
    let details = client.details(&sift(), 42).expect("the details read");
    let asked = server.join().expect("the server answers");

    let commits: Vec<&str> = details
        .timeline
        .iter()
        .filter_map(|activity| match activity {
            Activity::Commit(commit) => Some(commit.id.as_str()),
            _ => None,
        })
        .collect();
    assert_eq!(commits, ["first", "second", "third"]);
    assert_eq!(asked[1].body["variables"]["after"], "b25l");
    assert_eq!(asked[2].body["variables"]["after"], "dHdv");
    assert_eq!(asked[2].body["variables"]["number"], 42);
}

fn paged(nodes: &str, next: Option<&str>) -> String {
    let (more, cursor) = match next {
        Some(cursor) => (true, format!(r#""{cursor}""#)),
        None => (false, "null".to_owned()),
    };

    format!(r#"{{"pageInfo":{{"hasNextPage":{more},"endCursor":{cursor}}},"nodes":[{nodes}]}}"#)
}

fn remark(id: &str) -> String {
    format!(
        r#"{{"id":"{id}","author":{{"login":"octocat"}},"body":"{id}","createdAt":"2026-11-24T10:00:00Z","lastEditedAt":null}}"#
    )
}

fn conversation(id: &str, comments: &str) -> String {
    format!(
        r#"{{"id":"{id}","path":"src/a.rs","line":3,"startLine":null,"originalLine":3,"originalStartLine":null,"diffSide":"RIGHT","subjectType":"LINE","isResolved":false,"isOutdated":false,"comments":{comments}}}"#
    )
}

#[test]
fn threads_and_their_comments_past_a_page_are_read_until_there_are_no_more() {
    let (client, server) = serving(3, |body| {
        let variables = &body["variables"];
        let answer = match (variables["id"].as_str(), variables["after"].as_str()) {
            (None, None) => {
                let mut details: serde_json::Value =
                    serde_json::from_str(DETAILS).expect("the fixture is JSON");
                let long = conversation("T_one", &paged(&remark("opening"), Some("bW9yZQ")));
                details["data"]["repository"]["pullRequest"]["reviewThreads"] =
                    serde_json::from_str(&paged(&long, Some("dGhyZWFkcw")))
                        .expect("the threads are JSON");
                details.to_string()
            }
            (None, Some(_)) => {
                let short = conversation("T_two", &paged(&remark("alone"), None));
                format!(
                    r#"{{"data":{{"repository":{{"pullRequest":{{"reviewThreads":{}}}}}}}}}"#,
                    paged(&short, None)
                )
            }
            (Some(_), _) => format!(
                r#"{{"data":{{"node":{{"comments":{}}}}}}}"#,
                paged(&remark("fifty-first"), None)
            ),
        };
        (200, answer)
    });
    let details = client.details(&sift(), 42).expect("the details read");
    let asked = server.join().expect("the server answers");

    let said: Vec<(&str, Vec<&str>)> = details
        .threads
        .iter()
        .map(|thread| {
            let comments = thread.comments.iter().map(|comment| comment.id.as_str()).collect();
            (thread.id.as_str(), comments)
        })
        .collect();
    assert_eq!(said, [("T_one", vec!["opening", "fifty-first"]), ("T_two", vec!["alone"])]);
    assert_eq!(asked[1].body["variables"]["after"], "dGhyZWFkcw");
    assert_eq!(asked[2].body["variables"]["id"], "T_one");
    assert_eq!(asked[2].body["variables"]["after"], "bW9yZQ");
}

const RAN: &str = r#"{
  "__typename": "CheckRun",
  "name": "Check Minimal Versions",
  "status": "COMPLETED",
  "conclusion": "FAILURE",
  "detailsUrl": "https://github.com/MSILycanthropy/sift/actions/runs/1/job/77",
  "databaseId": 77,
  "startedAt": "2026-11-28T14:32:21Z",
  "completedAt": "2026-11-28T14:33:04Z",
  "title": null,
  "checkSuite": {"app": {"name": "GitHub Actions"}, "workflowRun": {"workflow": {"name": "Continuous Integration"}}},
  "steps": {"nodes": [
    {"number": 1, "name": "Set up job", "status": "COMPLETED", "conclusion": "SUCCESS", "startedAt": "2026-11-28T14:32:21Z", "completedAt": "2026-11-28T14:32:22Z"},
    {"number": 6, "name": "Run cargo", "status": "COMPLETED", "conclusion": "FAILURE", "startedAt": "2026-11-28T14:32:37Z", "completedAt": "2026-11-28T14:33:04Z"},
    {"number": 11, "name": "Post Run cache", "status": "COMPLETED", "conclusion": "SKIPPED", "startedAt": null, "completedAt": null}
  ]},
  "annotations": {"nodes": [
    {"path": ".github", "message": "Process completed with exit code 1.", "location": {"start": {"line": 1007}}}
  ]}
}"#;

const SCANNED: &str = r#"{
  "__typename": "CheckRun",
  "name": "zizmor",
  "status": "COMPLETED",
  "conclusion": "SUCCESS",
  "detailsUrl": "https://github.com/MSILycanthropy/sift/runs/78",
  "databaseId": 78,
  "startedAt": "2026-11-28T14:32:21Z",
  "completedAt": "2026-11-28T14:32:26Z",
  "title": "No new alerts in code changed by this pull request",
  "checkSuite": {"app": {"name": "GitHub Advanced Security"}, "workflowRun": null},
  "steps": {"nodes": []},
  "annotations": {"nodes": []}
}"#;

fn checked(contexts: &[&str]) -> Vec<Check> {
    let mut details: serde_json::Value =
        serde_json::from_str(DETAILS).expect("the fixture is JSON");
    let nodes: Vec<serde_json::Value> = contexts
        .iter()
        .map(|context| serde_json::from_str(context).expect("the check is JSON"))
        .collect();
    details["data"]["repository"]["pullRequest"]["commits"]["nodes"][0]["commit"]["statusCheckRollup"]
        ["contexts"]["nodes"] = nodes.into();
    let (client, _server) = answering(200, details.to_string());

    client.details(&sift(), 42).expect("the details read").checks
}

#[test]
fn a_job_github_actions_ran_reads_its_workflow_its_steps_and_what_its_log_is_asked_for_by() {
    let checks = checked(&[RAN]);
    let check = &checks[0];

    assert_eq!(check.group.as_deref(), Some("Continuous Integration"));
    assert_eq!(check.job.as_deref(), Some("77"));
    assert_eq!(check.state, CheckState::Failed);
    let lasted =
        check.completed.zip(check.started).map(|(end, start)| end.as_second() - start.as_second());
    assert_eq!(lasted, Some(43));
    let steps: Vec<(u32, &str, CheckState)> =
        check.steps.iter().map(|step| (step.number, step.name.as_str(), step.state)).collect();
    assert_eq!(
        steps,
        [
            (1, "Set up job", CheckState::Passed),
            (6, "Run cargo", CheckState::Failed),
            (11, "Post Run cache", CheckState::Skipped),
        ]
    );
    assert_eq!(check.annotations[0].line, 1007);
    assert_eq!(check.annotations[0].message, "Process completed with exit code 1.");
}

#[test]
fn checks_past_a_page_are_read_until_there_are_no_more() {
    let paged = |context: &str, next: Option<&str>| {
        let (more, cursor) = match next {
            Some(cursor) => (true, format!(r#""{cursor}""#)),
            None => (false, "null".to_owned()),
        };
        format!(
            r#"{{"pageInfo":{{"hasNextPage":{more},"endCursor":{cursor}}},"nodes":[{context}]}}"#
        )
    };
    let (client, server) = serving(2, move |body| {
        let answer = match body["variables"]["after"].as_str() {
            None => {
                let mut details: serde_json::Value =
                    serde_json::from_str(DETAILS).expect("the fixture is JSON");
                details["data"]["repository"]["pullRequest"]["commits"]["nodes"][0]["commit"]["statusCheckRollup"]
                    ["contexts"] =
                    serde_json::from_str(&paged(RAN, Some("bW9yZQ"))).expect("the page is JSON");
                details.to_string()
            }
            Some(_) => format!(
                r#"{{"data":{{"repository":{{"pullRequest":{{"commits":{{"nodes":[{{"commit":{{"statusCheckRollup":{{"contexts":{}}}}}}}]}}}}}}}}}}"#,
                paged(SCANNED, None)
            ),
        };
        (200, answer)
    });
    let checks = client.details(&sift(), 42).expect("the details read").checks;
    let asked = server.join().expect("the server answers");

    let names: Vec<&str> = checks.iter().map(|check| check.name.as_str()).collect();
    assert_eq!(names, ["Check Minimal Versions", "zizmor"]);
    assert_eq!(asked[1].body["variables"]["after"], "bW9yZQ");
}

#[test]
fn a_check_another_app_reported_is_grouped_under_the_app_and_has_no_log_to_ask_for() {
    let checks = checked(&[SCANNED]);
    let check = &checks[0];

    assert_eq!(check.group.as_deref(), Some("GitHub Advanced Security"));
    assert_eq!(check.job, None);
    assert_eq!(
        check.summary.as_deref(),
        Some("No new alerts in code changed by this pull request")
    );
    assert_eq!(check.steps, []);
}

#[test]
fn a_jobs_log_is_asked_of_the_rest_api_beside_the_graphql_endpoint() {
    let (client, server) = serving(1, |_| (200, "2026-11-28T14:32:21.1Z hello\n".to_owned()));
    let log = client.log(&sift(), "77").expect("the log reads");
    let asked = server.join().expect("the server answers").remove(0);

    assert_eq!(log, "2026-11-28T14:32:21.1Z hello\n");
    assert!(asked.headers[0].starts_with("GET /repos/MSILycanthropy/sift/actions/jobs/77/logs "));
    assert!(
        asked
            .headers
            .iter()
            .any(|header| header.eq_ignore_ascii_case("authorization: Bearer secret"))
    );
}

#[test]
fn a_log_github_has_thrown_away_says_so() {
    let (client, _server) = serving(1, |_| (410, r#"{"message":"Server Error"}"#.to_owned()));

    assert!(matches!(client.log(&sift(), "77"), Err(Error::Expired)));
}

#[test]
fn a_pull_request_github_does_not_have_is_an_error() {
    let missing = r#"{"data":{"repository":{"mergeCommitAllowed":true,"squashMergeAllowed":true,"rebaseMergeAllowed":true,"pullRequest":null}}}"#;
    let (client, _server) = answering(200, missing);

    assert!(matches!(client.details(&sift(), 7), Err(Error::NotFound(_))));
}

#[test]
fn no_ids_ask_nothing_of_github() {
    let (client, _server) = answering(200, STANDINGS);
    assert_eq!(client.standings(&[]).into_iter().count(), 0);
}

fn files(nodes: &str, next: Option<&str>) -> String {
    let (more, cursor) = match next {
        Some(cursor) => (true, format!(r#""{cursor}""#)),
        None => (false, "null".to_owned()),
    };

    format!(
        r#"{{"data":{{"repository":{{"pullRequest":{{"files":{{"pageInfo":{{"hasNextPage":{more},"endCursor":{cursor}}},"nodes":[{nodes}]}}}}}}}}}}"#
    )
}

fn file(path: &str, state: &str) -> String {
    format!(r#"{{"path":"{path}","viewerViewedState":"{state}"}}"#)
}

#[test]
fn only_files_still_marked_viewed_are_read_as_viewed() {
    let nodes =
        [file("src/a.rs", "VIEWED"), file("src/b.rs", "UNVIEWED"), file("src/c.rs", "DISMISSED")]
            .join(",");
    let (client, _server) = answering(200, files(&nodes, None));

    assert_eq!(client.viewed(&sift(), 42).expect("the files read"), [PathBuf::from("src/a.rs")]);
}

#[test]
fn viewed_files_are_read_a_page_at_a_time_until_there_are_no_more() {
    let (client, server) = serving(2, |body| {
        let answer = match body["variables"]["after"].as_str() {
            None => files(&file("src/a.rs", "VIEWED"), Some("Y3Vyc29y")),
            Some(_) => files(&file("src/z.rs", "VIEWED"), None),
        };
        (200, answer)
    });
    let viewed = client.viewed(&sift(), 42).expect("the files read");
    let asked = server.join().expect("the server answers");

    assert_eq!(viewed, [PathBuf::from("src/a.rs"), PathBuf::from("src/z.rs")]);
    assert_eq!(asked[0].body["variables"]["after"], serde_json::Value::Null);
    assert_eq!(asked[1].body["variables"]["after"], "Y3Vyc29y");
}

fn marking(viewed: bool) -> serde_json::Value {
    let answer = r#"{"data":{"markFileAsViewed":{"clientMutationId":null}}}"#;
    let (client, server) = answering(200, answer);
    let pull_request = listed(Filter::Open).remove(0);
    client.mark(&pull_request, Path::new("src/a.rs"), viewed).expect("the mark lands");
    let asked = server.join().expect("the server answers").remove(0);

    assert_eq!(asked.body["variables"]["pullRequest"], pull_request.id.as_str());
    asked.body["variables"].clone()
}

#[test]
fn marking_a_file_names_the_pull_request_the_path_and_which_way() {
    let marked = marking(true);
    let unmarked = marking(false);

    assert_eq!((&marked["path"], &marked["viewed"]), (&"src/a.rs".into(), &true.into()));
    assert_eq!((&unmarked["path"], &unmarked["viewed"]), (&"src/a.rs".into(), &false.into()));
}

#[test]
fn a_mark_github_refuses_fails_with_githubs_reason() {
    let refused = r#"{"data":{"markFileAsViewed":null},"errors":[{"type":"UNPROCESSABLE","path":["markFileAsViewed"],"message":"Filepath must be part of pull request"}]}"#;
    let (client, _server) = answering(200, refused);
    let pull_request = listed(Filter::Open).remove(0);
    let error = client.mark(&pull_request, Path::new("no/such"), true).expect_err("it is refused");

    assert_eq!(error.to_string(), "GitHub: Filepath must be part of pull request");
}

fn written(write: impl FnOnce(&Client, &PullRequest) -> Result<()>) -> serde_json::Value {
    let (client, server) = answering(200, r#"{"data":{"written":{"clientMutationId":null}}}"#);
    let pull_request = listed(Filter::Open).remove(0);
    write(&client, &pull_request).expect("it is written");

    server.join().expect("the server answers").remove(0).body["variables"].clone()
}

#[test]
fn a_comment_names_the_pull_request_and_carries_what_was_said() {
    let pull_request = listed(Filter::Open).remove(0);
    let asked = written(|client, pull_request| client.comment(pull_request, "Looks **good**."));

    assert_eq!(asked["pullRequest"], pull_request.id.as_str());
    assert_eq!(asked["body"], "Looks **good**.");
}

#[test]
fn a_reply_names_the_thread_it_answers() {
    let asked = written(|client, _| client.reply("PRRT_1", "Done."));

    assert_eq!((&asked["thread"], &asked["body"]), (&"PRRT_1".into(), &"Done.".into()));
}

#[test]
fn resolving_a_thread_names_it_and_which_way() {
    let resolved = written(|client, _| client.resolve("PRRT_1", true));
    let reopened = written(|client, _| client.resolve("PRRT_1", false));

    assert_eq!((&resolved["thread"], &resolved["resolved"]), (&"PRRT_1".into(), &true.into()));
    assert_eq!(reopened["resolved"], false);
}

#[test]
fn a_reply_github_refuses_fails_with_githubs_reason() {
    let refused = r#"{"data":{"addPullRequestReviewThreadReply":null},"errors":[{"type":"NOT_FOUND","path":["addPullRequestReviewThreadReply"],"message":"Could not resolve to a node with the global id of 'PRRT_0'"}]}"#;
    let (client, _server) = answering(200, refused);
    let error = client.reply("PRRT_0", "Done.").expect_err("it is refused");

    assert_eq!(
        error.to_string(),
        "GitHub: Could not resolve to a node with the global id of 'PRRT_0'"
    );
}

#[test]
fn a_comment_on_one_line_is_posted_at_once_with_its_file_side_and_line() {
    let asked = written(|client, pull_request| {
        client.thread(pull_request, Path::new("src/a.rs"), Side::Old, &(7..=7), "Why?", false)
    });
    let thread = &asked["thread"];

    assert_eq!(asked["pullRequest"], listed(Filter::Open).remove(0).id.as_str());
    assert_eq!(
        (&thread["path"], &thread["line"], &thread["side"]),
        (&"src/a.rs".into(), &7.into(), &"LEFT".into())
    );
    assert_eq!(thread["startLine"], serde_json::Value::Null);
    assert_eq!(thread["body"], "Why?");
}

#[test]
fn a_comment_on_several_lines_names_where_they_start_too() {
    let asked = written(|client, pull_request| {
        client.thread(pull_request, Path::new("src/a.rs"), Side::New, &(7..=9), "Why?", false)
    });
    let thread = &asked["thread"];

    assert_eq!((&thread["startLine"], &thread["line"]), (&7.into(), &9.into()));
    assert_eq!((&thread["startSide"], &thread["side"]), (&"RIGHT".into(), &"RIGHT".into()));
}

#[test]
fn a_comment_made_while_a_review_is_pending_joins_it() {
    let asked = written(|client, pull_request| {
        client.thread(pull_request, Path::new("src/a.rs"), Side::New, &(7..=9), "Why?", true)
    });

    assert_eq!(asked["thread"], serde_json::Value::Null);
    assert_eq!((&asked["startLine"], &asked["line"]), (&7.into(), &9.into()));
    assert_eq!(asked["body"], "Why?");
}

#[test]
fn a_verdict_submits_the_pending_review_when_there_is_one_and_opens_one_when_not() {
    let submitted = written(|client, pull_request| {
        client.review(pull_request, Some("PRR_1"), Verdict::RequestChanges, "Not yet.")
    });
    let opened =
        written(|client, pull_request| client.review(pull_request, None, Verdict::Approve, ""));

    assert_eq!(
        (&submitted["review"], &submitted["event"]),
        (&"PRR_1".into(), &"REQUEST_CHANGES".into())
    );
    assert_eq!(submitted["pullRequest"], serde_json::Value::Null);
    assert_eq!((&opened["event"], &opened["body"]), (&"APPROVE".into(), &"".into()));
    assert_eq!(opened["pullRequest"], listed(Filter::Open).remove(0).id.as_str());
}

#[test]
fn discarding_names_the_review_and_deleting_names_the_comment() {
    let discarded = written(|client, _| client.discard("PRR_1"));
    let deleted = written(|client, _| client.delete("PRRC_1", true));

    assert_eq!(discarded["review"], "PRR_1");
    assert_eq!(deleted["comment"], "PRRC_1");
}

fn mutated(write: impl FnOnce(&Client) -> Result<()>) -> (String, serde_json::Value) {
    let (client, server) = answering(200, r#"{"data":{"written":{"clientMutationId":null}}}"#);
    write(&client).expect("it is written");
    let asked = server.join().expect("the server answers").remove(0);
    let query = asked.body["query"].as_str().expect("the request carries a query").to_owned();

    (query, asked.body["variables"].clone())
}

#[test]
fn a_comment_is_edited_and_deleted_by_the_mutation_for_where_it_was_said() {
    let (amended, said) = mutated(|client| client.edit("IC_1", false, "Better."));
    let (revised, _) = mutated(|client| client.edit("PRRC_1", true, "Better."));
    let (removed, gone) = mutated(|client| client.delete("IC_1", false));
    let (deleted, _) = mutated(|client| client.delete("PRRC_1", true));

    assert!(amended.contains("updateIssueComment"));
    assert_eq!((&said["comment"], &said["body"]), (&"IC_1".into(), &"Better.".into()));
    assert!(revised.contains("updatePullRequestReviewComment"));
    assert!(removed.contains("deleteIssueComment"));
    assert_eq!(gone["comment"], "IC_1");
    assert!(deleted.contains("deletePullRequestReviewComment"));
}

#[test]
fn merging_names_the_pull_request_and_the_method() {
    let asked = written(|client, pull_request| client.merge(pull_request, MergeMethod::Squash));

    assert_eq!(asked["pullRequest"], listed(Filter::Open).remove(0).id.as_str());
    assert_eq!(asked["method"], "SQUASH");
}

#[test]
fn auto_merge_is_turned_on_with_a_method_and_off_without_one() {
    let on =
        written(|client, pull_request| client.automerge(pull_request, Some(MergeMethod::Rebase)));
    let off = written(|client, pull_request| client.automerge(pull_request, None));

    assert_eq!((&on["method"], &on["enabled"]), (&"REBASE".into(), &true.into()));
    assert_eq!((&off["method"], &off["enabled"]), (&serde_json::Value::Null, &false.into()));
}

#[test]
fn closing_and_drafting_say_which_way() {
    let closed = written(|client, pull_request| client.close(pull_request, true));
    let reopened = written(|client, pull_request| client.close(pull_request, false));
    let drafted = written(|client, pull_request| client.draft(pull_request, true));
    let ready = written(|client, pull_request| client.draft(pull_request, false));

    assert_eq!((&closed["closed"], &reopened["closed"]), (&true.into(), &false.into()));
    assert_eq!((&drafted["draft"], &ready["draft"]), (&true.into(), &false.into()));
}

#[test]
fn a_job_reads_the_run_it_belongs_to_and_how_much_each_annotation_matters() {
    let ran = RAN
        .replace(
            r#""workflowRun": {"#,
            r#""creator": {"login": "alice"}, "workflowRun": {"databaseId": 9, "runNumber": 6562, "runAttempt": 2, "event": "pull_request", "createdAt": "2026-11-28T14:32:00Z", "updatedAt": "2026-11-28T14:40:56Z", "#,
        )
        .replace(r#""path": ".github","#, r#""path": ".github", "annotationLevel": "WARNING","#);
    let checks = checked(&[&ran]);
    let run = checks[0].run.as_ref().expect("the job belongs to a run");

    assert_eq!((run.id.as_str(), run.number, run.attempt), ("9", 6562, 2));
    assert_eq!((run.event.as_str(), run.actor.as_deref()), ("pull_request", Some("alice")));
    assert_eq!(checks[0].annotations[0].severity, Severity::Warning);
    assert_eq!(checked(&[RAN])[0].run, None);
}

#[test]
fn a_runs_artifacts_are_listed_with_their_sizes() {
    let kept = r#"{"total_count":1,"artifacts":[{"name":"brakeman-results","size_in_bytes":9677,"digest":"sha256:f0e1","expired":false}]}"#;
    let (client, server) = serving(1, move |_| (200, kept.to_owned()));
    let artifacts = client.artifacts(&sift(), "9").expect("the artifacts read");
    let asked = server.join().expect("the server answers").remove(0);

    assert_eq!(artifacts.len(), 1);
    assert_eq!((artifacts[0].name.as_str(), artifacts[0].size), ("brakeman-results", 9677));
    assert_eq!(artifacts[0].digest.as_deref(), Some("sha256:f0e1"));
    assert!(
        asked.headers[0].starts_with("GET /repos/MSILycanthropy/sift/actions/runs/9/artifacts?")
    );
}

#[test]
fn running_a_workflow_again_posts_to_the_run_for_every_job_or_only_the_failed_ones() {
    let (client, server) = serving(2, |_| (201, "{}".to_owned()));
    client.rerun(&sift(), "9", false).expect("the run starts again");
    client.rerun(&sift(), "9", true).expect("the failed jobs start again");
    let asked = server.join().expect("the server answers");

    assert!(
        asked[0].headers[0].starts_with("POST /repos/MSILycanthropy/sift/actions/runs/9/rerun ")
    );
    assert!(
        asked[1].headers[0]
            .starts_with("POST /repos/MSILycanthropy/sift/actions/runs/9/rerun-failed-jobs ")
    );
}

#[test]
fn a_run_github_will_not_start_again_says_why() {
    let refused = r#"{"message":"This workflow is already running"}"#;
    let (client, _server) = serving(1, move |_| (403, refused.to_owned()));
    let error = client.rerun(&sift(), "9", false).expect_err("the run is refused");

    assert_eq!(error.to_string(), "GitHub answered 403: This workflow is already running");
}
