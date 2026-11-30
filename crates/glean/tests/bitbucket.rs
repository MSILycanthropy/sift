//! That Glean asks Bitbucket Cloud for the right pull requests, and reads its answers into the model.

use std::io::{BufRead, BufReader, Write};
use std::net::TcpListener;
use std::sync::Arc;
use std::thread::{self, JoinHandle};

use glean::bitbucket::{Client, Error, Sign};
use glean::forge::{Cursor, Feature, Forge, Page};
use glean::model::{
    CheckState, Counts, Filter, Mergeability, PullRequest, Repository, ReviewDecision, State,
};

const PULLS: &str = include_str!("fixtures/bitbucket/pulls.json");
const PULL: &str = include_str!("fixtures/bitbucket/pull.json");
const ACTIVITY: &str = include_str!("fixtures/bitbucket/activity.json");
const EARLIER: &str = include_str!("fixtures/bitbucket/activity-second.json");
const COMMENTS: &str = include_str!("fixtures/bitbucket/comments.json");
const COMMITS: &str = include_str!("fixtures/bitbucket/commits.json");
const STATUSES: &str = include_str!("fixtures/bitbucket/statuses.json");
const DIFFSTAT: &str = include_str!("fixtures/bitbucket/diffstat.json");
const CHECKS: &str = include_str!("fixtures/bitbucket/checks.json");
const USER: &str = include_str!("fixtures/bitbucket/user.json");

/// What a fake Bitbucket saw of one request: the path and query asked for,
/// and the headers sent with it.
struct Asked {
    target: String,
    headers: Vec<String>,
}

fn serving(
    sign: Option<Sign>,
    requests: usize,
    answer: impl Fn(&str) -> (u16, String) + Send + 'static,
) -> (Client, JoinHandle<Vec<Asked>>) {
    let listener = TcpListener::bind("127.0.0.1:0").expect("a local port is free");
    let address = listener.local_addr().expect("a bound listener has an address");
    let api = format!("http://{address}");
    let client = Client::at(api.clone(), sign);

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
                let target =
                    first.split(' ').nth(1).expect("the request names what it asks for").to_owned();

                let (status, body) = answer(&target);
                let body = body.replace("{api}", &api);
                let response = format!(
                    "HTTP/1.1 {status} Answer\r\ncontent-type: application/json\r\ncontent-length: {}\r\nconnection: close\r\n\r\n{body}",
                    body.len()
                );
                reader.get_mut().write_all(response.as_bytes()).expect("the answer writes");

                Asked { target, headers: lines }
            })
            .collect()
    });

    (client, server)
}

fn token() -> Sign {
    Sign::Token("secret".to_owned())
}

fn kit() -> Repository {
    Repository { owner: "tools".to_owned(), name: "kit".to_owned() }
}

fn hosted(target: &str) -> (u16, String) {
    let (path, query) = target.split_once('?').unwrap_or((target, ""));
    let body = match path {
        "/user" => USER,
        "/repositories/tools/kit/pullrequests" => PULLS,
        "/repositories/tools/kit/pullrequests/5" => PULL,
        "/repositories/tools/kit/pullrequests/5/activity" if query.contains("ctx=second") => {
            EARLIER
        }
        "/repositories/tools/kit/pullrequests/5/activity" => ACTIVITY,
        "/repositories/tools/kit/pullrequests/5/comments" => COMMENTS,
        "/repositories/tools/kit/pullrequests/5/commits" => COMMITS,
        "/repositories/tools/kit/pullrequests/5/statuses" => STATUSES,
        "/repositories/tools/kit/pullrequests/5/diffstat" => DIFFSTAT,
        "/repositories/tools/kit/pullrequests/5/mergeability/checks" => CHECKS,
        _ => {
            return (
                404,
                r#"{ "type": "error", "error": { "message": "Nothing here" } }"#.to_owned(),
            );
        }
    };

    (200, body.to_owned())
}

fn listed() -> Vec<PullRequest> {
    let (client, _server) = serving(None, 1, hosted);
    client
        .pull_requests(&kit(), Filter::Open, Page::ROWS, None)
        .expect("the listing reads")
        .pull_requests
}

fn decoded(target: &str) -> String {
    target
        .replace("%22", "\"")
        .replace("%3D", "=")
        .replace("%7B", "{")
        .replace("%7D", "}")
        .replace('+', " ")
        .replace("%2B", "+")
        .replace("%2C", ",")
        .replace("%28", "(")
        .replace("%29", ")")
}

#[test]
fn a_listing_reads_into_pull_requests_with_what_bitbucket_already_knows_of_their_standing() {
    let listed = listed();
    let (draft, ready, gone) = (&listed[0], &listed[1], &listed[2]);

    assert_eq!(draft.id, "/repositories/tools/kit/pullrequests/7");
    assert_eq!((draft.number, draft.state, draft.author.as_str()), (7, State::Draft, "Ada L"));
    assert_eq!(draft.created, "2026-07-09T08:59:54Z".parse().expect("the time reads"));
    assert_eq!((draft.head.name.as_str(), draft.head.commit.as_str()), ("publish", "222222222222"));
    assert_eq!(draft.url, "https://bitbucket.org/tools/kit/pull-requests/7");

    assert_eq!((ready.state, ready.comments), (State::Open, 4));
    let standing = ready.standing.as_ref().expect("the listing carries a standing");
    assert_eq!(standing.review_decision, Some(ReviewDecision::ChangesRequested));
    assert_eq!(standing.requested_reviewers, ["Linus T"]);
    assert_eq!(standing.mergeability, Mergeability::Unknown);

    assert_eq!(
        (gone.state, gone.author.as_str(), gone.head.commit.as_str()),
        (State::Closed, "ghost", "")
    );
}

#[test]
fn open_pull_requests_are_asked_for_most_recently_updated_first_with_their_participants() {
    let (client, server) = serving(None, 1, hosted);
    client.pull_requests(&kit(), Filter::Open, Page::ROWS, None).expect("the listing reads");
    let asked = server.join().expect("the server answers").remove(0);

    assert_eq!(
        decoded(&asked.target),
        r#"/repositories/tools/kit/pullrequests?q=state="OPEN"&sort=-created_on&pagelen=20&page=1&fields=+values.participants,+values.reviewers"#
    );
    assert!(!asked.headers.iter().any(|header| header.starts_with("authorization")));
}

#[test]
fn each_filter_asks_in_bitbuckets_query_language_by_who_the_token_belongs_to() {
    let (client, server) = serving(Some(token()), 5, hosted);
    let client = client.identified().expect("the token names someone");
    for filter in [Filter::Mine, Filter::ReviewRequested, Filter::Drafts, Filter::Closed] {
        let page =
            client.pull_requests(&kit(), filter, Page::ROWS, None).expect("the listing reads");
        assert_eq!(page.viewer, "Ethan K");
    }
    let asked = server.join().expect("the server answers");
    let queries: Vec<String> = asked[1..]
        .iter()
        .map(|asked| {
            let target = decoded(&asked.target);
            let query = target.split_once("?q=").expect("the listing has a query").1;
            query.split_once("&sort").expect("the listing is sorted").0.to_owned()
        })
        .collect();

    assert_eq!(
        queries,
        [
            r#"state="OPEN" AND author.uuid="{eeee}""#,
            r#"state="OPEN" AND reviewers.uuid="{eeee}""#,
            r#"state="OPEN" AND draft=true"#,
            r#"(state="MERGED" OR state="DECLINED" OR state="SUPERSEDED")"#,
        ]
    );
    assert!(
        asked
            .iter()
            .all(|asked| asked.headers.contains(&"authorization: Bearer secret".to_owned()))
    );
}

#[test]
fn an_api_token_signs_in_beside_the_email_of_its_account() {
    let sign = Sign::Account { email: "me@example.org".to_owned(), token: "secret".to_owned() };
    let (client, server) = serving(Some(sign), 1, hosted);
    client.identified().expect("the token names someone");
    let asked = server.join().expect("the server answers").remove(0);

    assert!(
        asked.headers.contains(&"authorization: Basic bWVAZXhhbXBsZS5vcmc6c2VjcmV0".to_owned())
    );
}

#[test]
fn a_token_that_belongs_to_no_person_still_signs_in_without_the_filters_that_need_one() {
    let (client, _server) = serving(Some(token()), 1, |_| {
        (403, r#"{ "type": "error", "error": { "message": "No user for this token" } }"#.to_owned())
    });
    let forge: Arc<dyn Forge> = Arc::new(client.identified().expect("the token still works"));

    assert_eq!(forge.features().filters(), [Filter::Open, Filter::Drafts, Filter::Closed]);
}

#[test]
fn a_listing_that_names_a_next_page_says_which_page_comes_next() {
    let more = PULLS.replace(r#""page": 1,"#, r#""page": 1, "next": "{api}/next","#);
    let (client, server) = serving(None, 2, move |target| {
        if target.contains("page=2") { hosted(target) } else { (200, more.clone()) }
    });
    let first = client.pull_requests(&kit(), Filter::Open, 3, None).expect("the listing reads");
    assert_eq!(first.next, Some(Cursor::new("2")));

    let second = client
        .pull_requests(&kit(), Filter::Open, Page::ROWS, first.next.as_ref())
        .expect("the second page reads");
    assert_eq!(second.next, None);
    let asked = server.join().expect("the server answers");
    assert!(asked[1].target.contains("page=2"), "{}", asked[1].target);
}

#[test]
fn counts_are_the_sizes_of_each_listing_and_are_kept_rather_than_asked_for_again() {
    let (client, server) = serving(Some(token()), 6, |target| {
        if target == "/user" {
            return hosted(target);
        }
        let query = decoded(target);
        let size = match () {
            () if query.contains("author.uuid") => 2,
            () if query.contains("reviewers.uuid") => 1,
            () if query.contains("draft=true") => 3,
            () if query.contains("MERGED") => 40,
            () => 9,
        };
        (200, format!(r#"{{ "size": {size} }}"#))
    });
    let client = client.identified().expect("the token names someone");
    let expected = Counts { open: 9, mine: 2, review_requested: 1, drafts: 3, closed: 40 };

    assert_eq!(client.counts(&kit()).expect("the counts read"), expected);
    assert_eq!(client.counts(&kit()).expect("the kept counts read"), expected);
    assert_eq!(server.join().expect("the server answers").len(), 6);
}

#[test]
fn a_standing_adds_the_checks_and_the_size_of_the_change_to_what_the_listing_knew() {
    let ready = listed().remove(1);
    let (client, _server) = serving(None, 2, hosted);
    let stood: Vec<_> = client.standings(std::slice::from_ref(&ready)).into_iter().collect();
    let (id, standing) =
        stood.into_iter().next().expect("one group answers").expect("the standing reads").remove(0);

    assert_eq!(id, "/repositories/tools/kit/pullrequests/5");
    assert_eq!(standing.checks, Some(CheckState::Failed));
    assert_eq!((standing.added, standing.removed, standing.changed_files), (120, 14, 4));
    assert_eq!(standing.review_decision, Some(ReviewDecision::ChangesRequested));
}

#[test]
fn an_opened_pull_request_reads_its_timeline_threads_reviewers_and_checks() {
    let (client, _server) = serving(Some(token()), 8, hosted);
    let client = client.identified().expect("the token names someone");
    let details = client.details(&kit(), 5).expect("the details read");

    insta::assert_debug_snapshot!(details);
}

#[test]
fn a_refused_token_says_to_check_it() {
    let (client, _server) = serving(Some(token()), 1, |_| (401, String::new()));

    assert!(matches!(client.identified(), Err(Error::Unauthorized)));
}

#[test]
fn a_missing_repository_and_a_spent_allowance_each_say_so() {
    let (client, _server) = serving(None, 1, hosted);
    let other = Repository { owner: "tools".to_owned(), name: "gone".to_owned() };
    let missing = client.pull_requests(&other, Filter::Open, Page::ROWS, None);
    assert!(matches!(missing, Err(Error::NotFound(ref message)) if message == "Nothing here"));

    let (client, _server) = serving(None, 1, |_| (429, "Rate limit for this resource".to_owned()));
    let limited = client.pull_requests(&kit(), Filter::Open, Page::ROWS, None);
    assert!(matches!(limited, Err(Error::Limited)));
}

#[test]
fn bitbucket_offers_what_glean_can_read_and_refuses_every_write_for_now() {
    let signed_out: Arc<dyn Forge> = Arc::new(Client::at("http://unused.invalid", None));
    let features = signed_out.features();
    assert_eq!(features.filters(), [Filter::Open, Filter::Drafts, Filter::Closed]);
    assert!(Feature::ALL.iter().all(|feature| !features.has(*feature)));

    let refused = signed_out.comment(&listed().remove(0), "hello").expect_err("writes are refused");
    assert_eq!(refused.to_string(), "Glean only reads from Bitbucket so far");

    let (client, _server) = serving(Some(token()), 1, hosted);
    let signed_in: Arc<dyn Forge> = Arc::new(client.identified().expect("the token names someone"));
    assert_eq!(signed_in.features().filters(), Filter::ALL);
}
