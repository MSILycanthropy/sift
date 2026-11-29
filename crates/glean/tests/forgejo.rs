//! That Glean asks Forgejo for the right pull requests, and reads its answers into the model.

use std::io::{BufRead, BufReader, Write};
use std::net::TcpListener;
use std::sync::Arc;
use std::thread::{self, JoinHandle};

use glean::forge::{Cursor, Feature, Forge, Page};
use glean::forgejo::{Client, Error};
use glean::model::{
    CheckState, Counts, Filter, Mergeability, PullRequest, Repository, ReviewDecision, State,
};

const PULLS: &str = include_str!("fixtures/forgejo/pulls.json");
const PULL: &str = include_str!("fixtures/forgejo/pull.json");
const HOSTED: &str = include_str!("fixtures/forgejo/repository.json");
const REVIEWS: &str = include_str!("fixtures/forgejo/reviews.json");
const TIMELINE: &str = include_str!("fixtures/forgejo/timeline.json");
const COMMITS: &str = include_str!("fixtures/forgejo/commits.json");
const STATUS: &str = include_str!("fixtures/forgejo/status.json");
const FIRST: &str = include_str!("fixtures/forgejo/comments-40.json");
const SECOND: &str = include_str!("fixtures/forgejo/comments-41.json");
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

/// What a fake Forgejo saw of one request: the path and query asked for, and
/// the headers sent with it.
struct Asked {
    target: String,
    headers: Vec<String>,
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
                let target = lines
                    .remove(0)
                    .split(' ')
                    .nth(1)
                    .expect("the request names what it asks for")
                    .to_owned();

                let Answer { status, body, total } = answer(&target);
                let total = total.map_or_else(String::new, |total| format!("x-total-count: {total}\r\n"));
                let response = format!(
                    "HTTP/1.1 {status} Answer\r\ncontent-type: application/json\r\n{total}content-length: {}\r\nconnection: close\r\n\r\n{body}",
                    body.len()
                );
                reader.get_mut().write_all(response.as_bytes()).expect("the answer writes");

                Asked { target, headers: lines }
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

    assert_eq!((draft.id.as_str(), draft.number, draft.state), ("7", 7, State::Draft));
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

    assert_eq!(id, "5");
    assert_eq!(standing.checks, Some(CheckState::Failed));
    assert_eq!(standing.review_decision, Some(ReviewDecision::Approved));
    assert_eq!((standing.added, standing.removed, standing.changed_files), (120, 14, 4));
}

#[test]
fn an_opened_pull_request_reads_its_timeline_threads_reviewers_and_checks() {
    let (client, _server) = serving(Some("secret"), 10, opened);
    let client = client.identified().expect("the token names someone");
    let details = client.details(&kit(), 5).expect("the details read");

    insta::assert_debug_snapshot!(details);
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
fn forgejo_offers_what_glean_can_read_and_refuses_every_write_for_now() {
    let signed_out: Arc<dyn Forge> = Arc::new(Client::at("http://unused.invalid", None));
    let features = signed_out.features();
    assert_eq!(features.filters(), [Filter::Open, Filter::Closed]);
    assert!(Feature::ALL.iter().all(|feature| !features.has(*feature)));

    let refused = signed_out.comment(&listed().remove(0), "hello").expect_err("writes are refused");
    assert_eq!(refused.to_string(), "Glean only reads from Forgejo so far");

    let (client, _server) = serving(Some("secret"), 1, opened);
    let signed_in: Arc<dyn Forge> = Arc::new(client.identified().expect("the token names someone"));
    assert_eq!(signed_in.features().filters(), [Filter::Open, Filter::Mine, Filter::Closed]);
}
