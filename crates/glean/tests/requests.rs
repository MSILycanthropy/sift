//! That no filter is asked for twice at once, and that each is asked for the right page next.

use std::io::{BufRead, BufReader, Read, Write};
use std::net::TcpListener;
use std::thread;

use glean::forge::{Cursor, Page};
use glean::github::Client;
use glean::model::{Filter, Repository};
use glean::requests::{Request, Requests};

const LISTED: &str = include_str!("fixtures/pull_requests.json");

fn cursor() -> Cursor {
    let listener = TcpListener::bind("127.0.0.1:0").expect("a local port is free");
    let address = listener.local_addr().expect("a bound listener has an address");
    let server = thread::spawn(move || {
        let (stream, _) = listener.accept().expect("the client connects");
        let mut reader = BufReader::new(stream);
        let mut length = 0;
        loop {
            let mut line = String::new();
            reader.read_line(&mut line).expect("the request reads");
            if line.trim_end().is_empty() {
                break;
            }
            if let Some((name, value)) = line.split_once(':')
                && name.eq_ignore_ascii_case("content-length")
            {
                length = value.trim().parse().expect("the length is a number");
            }
        }
        reader.read_exact(&mut vec![0; length]).expect("the body reads");
        let response = format!(
            "HTTP/1.1 200 Answer\r\ncontent-type: application/json\r\ncontent-length: {}\r\nconnection: close\r\n\r\n{LISTED}",
            LISTED.len()
        );
        reader.get_mut().write_all(response.as_bytes()).expect("the answer writes");
    });
    let client = Client::at(format!("http://{address}/graphql"), "secret".to_owned());
    let repository = Repository { owner: "MSILycanthropy".to_owned(), name: "sift".to_owned() };
    let page = client
        .pull_requests(&repository, Filter::Open, Page::ROWS, None)
        .expect("the listing reads");
    server.join().expect("the server answers");

    page.next.expect("the fixture has a page after it")
}

fn first(filter: Filter, rows: usize) -> Request {
    Request { filter, rows, after: None }
}

#[test]
fn a_filter_is_first_asked_for_a_page_of_rows() {
    assert_eq!(Requests::default().refresh(Filter::Open, 0), Some(first(Filter::Open, Page::ROWS)));
}

#[test]
fn a_filter_on_its_way_is_not_asked_for_again_until_it_lands() {
    let mut requests = Requests::default();
    requests.refresh(Filter::Open, 0);

    assert_eq!(requests.refresh(Filter::Open, 0), None);
    assert_eq!(requests.refresh(Filter::Mine, 0), Some(first(Filter::Mine, Page::ROWS)));

    assert_eq!(requests.landed(Filter::Open), None);
    assert_eq!(requests.refresh(Filter::Open, 0), Some(first(Filter::Open, Page::ROWS)));
}

#[test]
fn a_refresh_asks_for_as_many_rows_as_are_listed_up_to_the_most_a_page_holds() {
    let mut requests = Requests::default();
    assert_eq!(requests.refresh(Filter::Open, 60), Some(first(Filter::Open, 60)));
    requests.landed(Filter::Open);

    assert_eq!(requests.refresh(Filter::Open, 400), Some(first(Filter::Open, Page::MOST)));
}

#[test]
fn a_reload_asked_for_while_a_page_is_on_its_way_goes_out_when_it_lands() {
    let mut requests = Requests::default();
    requests.refresh(Filter::Open, 0);

    assert_eq!(requests.reload(Filter::Open, 40), None);
    assert_eq!(requests.landed(Filter::Open), Some(first(Filter::Open, 40)));
    assert_eq!(requests.landed(Filter::Open), None);
}

#[test]
fn a_refresh_skipped_while_a_page_is_on_its_way_is_not_remembered() {
    let mut requests = Requests::default();
    requests.refresh(Filter::Open, 0);
    requests.refresh(Filter::Open, 0);

    assert_eq!(requests.landed(Filter::Open), None);
}

#[test]
fn more_is_asked_for_from_where_the_last_page_ended() {
    let mut requests = Requests::default();
    let cursor = cursor();
    requests.refresh(Filter::Open, 0);
    requests.listed(Filter::Open, Some(cursor.clone()));
    assert_eq!(requests.more(Filter::Open), None);

    requests.landed(Filter::Open);
    let more = Request { filter: Filter::Open, rows: Page::ROWS, after: Some(cursor) };
    assert_eq!(requests.more(Filter::Open), Some(more));
    assert_eq!(requests.more(Filter::Open), None);
}

#[test]
fn a_filter_whose_last_page_was_its_last_has_no_more_to_ask_for() {
    let mut requests = Requests::default();
    assert_eq!(requests.more(Filter::Open), None);

    requests.refresh(Filter::Open, 0);
    requests.listed(Filter::Open, Some(cursor()));
    requests.landed(Filter::Open);
    requests.more(Filter::Open);
    requests.listed(Filter::Open, None);
    requests.landed(Filter::Open);

    assert_eq!(requests.more(Filter::Open), None);
}
