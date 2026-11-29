//! That a comment is typed, coloured as Markdown, and handed over only when it is sent.

use std::path::PathBuf;

use glean::model::Verdict;
use glean::ui::{Colors, Composer, Subject, Written};
use keys::Key;
use ratatui::buffer::Buffer;
use ratatui::layout::Rect;
use ratatui::style::{Color, Modifier};
use ratatui::widgets::Widget;
use sift::diff::Side;
use sift::syntax::Syntax;

fn key(written: &str) -> Key {
    written.parse().unwrap_or_else(|error| panic!("{written} should read: {error}"))
}

fn replying() -> Composer {
    let subject = Subject::Thread { id: "T_1".to_owned(), author: "bob".to_owned() };

    Composer::new(subject, Colors::default(), Syntax::default())
}

fn drawn(composer: &mut Composer, width: u16, height: u16) -> Buffer {
    let area = Rect::new(0, 0, width, height);
    let mut buffer = Buffer::empty(area);
    composer.render(area, &mut buffer);

    buffer
}

fn screen(composer: &mut Composer, width: u16, height: u16) -> String {
    let buffer = drawn(composer, width, height);

    (0..height)
        .map(|y| {
            let row: String = (0..width).map(|x| buffer[(x, y)].symbol()).collect();
            row.trim_end().to_owned()
        })
        .collect::<Vec<_>>()
        .join("\n")
}

#[test]
fn the_box_sits_at_the_bottom_and_says_what_it_answers_and_how_to_send() {
    let mut composer = replying();
    composer.paste("Done, see the **new** total.\n\nThanks!");

    insta::assert_snapshot!(screen(&mut composer, 60, 12));
}

#[test]
fn a_comment_on_the_pull_request_says_so() {
    let mut composer = Composer::new(Subject::PullRequest, Colors::default(), Syntax::default());

    assert!(screen(&mut composer, 60, 12).contains("Comment on this pull request"));
}

#[test]
fn the_box_grows_with_what_is_typed_up_to_half_the_screen() {
    let mut composer = replying();
    composer.paste("one\ntwo\nthree\nfour\nfive\nsix\nseven\neight\nnine\nten\neleven\ntwelve");
    let rows = screen(&mut composer, 60, 20);

    assert_eq!(rows.lines().position(|row| row.contains("Reply to bob")), Some(10));
    assert!(rows.contains("twelve"));
}

#[test]
fn control_s_sends_what_was_typed_without_the_space_around_it() {
    let mut composer = replying();
    composer.paste("\n  Done.\n\n");

    assert_eq!(composer.key(key("C-s")), Written::Sent("Done.".to_owned()));
    assert!(composer.is_sending());
}

#[test]
fn enter_breaks_the_line_with_or_without_shift_and_never_sends() {
    let mut composer = replying();
    composer.paste("a");
    let plain = composer.key(key("Enter"));
    composer.paste("b");
    let shifted = composer.key(key("S-Enter"));
    composer.paste("c");

    assert_eq!((plain, shifted), (Written::Nothing, Written::Nothing));
    assert_eq!(composer.text(), "a\nb\nc");
}

#[test]
fn nothing_but_space_is_not_sent() {
    let mut composer = replying();
    composer.paste("  \n ");

    assert_eq!(composer.key(key("C-s")), Written::Nothing);
    assert!(!composer.is_sending());
}

#[test]
fn escape_cancels_and_keeps_what_was_typed() {
    let mut composer = replying();
    composer.paste("half a thought");

    assert_eq!(composer.key(key("Esc")), Written::Cancelled);
    assert_eq!(composer.text(), "half a thought");
}

#[test]
fn a_sent_comment_takes_no_keys_until_it_is_refused() {
    let mut composer = replying();
    composer.paste("Done.");
    composer.key(key("C-s"));
    let held = (composer.key(key("x")), composer.key(key("Esc")), composer.key(key("C-s")));
    composer.paste("more");
    let sending = screen(&mut composer, 60, 12);
    composer.refuse();
    composer.key(key("!"));

    assert_eq!(held, (Written::Nothing, Written::Nothing, Written::Nothing));
    assert!(sending.contains("sending…"));
    assert_eq!(composer.text(), "Done.!");
}

#[test]
fn markdown_is_coloured_as_it_is_typed() {
    let mut composer = replying();
    composer.paste("a **b**\n\n```rust\nlet total = 42;\n```");
    let buffer = drawn(&mut composer, 60, 20);
    let row = |text: &str| {
        (0..20)
            .find(|y| (0..60).map(|x| buffer[(x, *y)].symbol()).collect::<String>().contains(text))
            .expect("the text is drawn")
    };
    let bold = buffer[(6, row("a **b**"))].modifier.contains(Modifier::BOLD);
    let plain = buffer[(2, row("a **b**"))].modifier.contains(Modifier::BOLD);
    let code = row("let total");
    let colours: Vec<Color> = (2..17).map(|x| buffer[(x, code)].fg).collect();

    assert!(bold && !plain);
    assert_ne!(colours[0], colours[4]);
    assert_ne!(colours[4], colours[12]);
}

fn writing(subject: Subject) -> Composer {
    Composer::new(subject, Colors::default(), Syntax::default())
}

#[test]
fn an_approval_can_be_sent_without_a_word_and_the_other_verdicts_cannot() {
    let mut approving = writing(Subject::Review(Verdict::Approve));
    let mut commenting = writing(Subject::Review(Verdict::Comment));
    let mut requesting = writing(Subject::Review(Verdict::RequestChanges));

    assert_eq!(approving.key(key("C-s")), Written::Sent(String::new()));
    assert_eq!(commenting.key(key("C-s")), Written::Nothing);
    assert_eq!(requesting.key(key("C-s")), Written::Nothing);
}

#[test]
fn the_box_names_the_lines_or_the_verdict_it_is_for() {
    let path = PathBuf::from("src/a.rs");
    let mut one = writing(Subject::Lines { path: path.clone(), side: Side::New, lines: 7..=7 });
    let mut several = writing(Subject::Lines { path, side: Side::New, lines: 7..=9 });
    let mut requesting = writing(Subject::Review(Verdict::RequestChanges));

    assert!(screen(&mut one, 70, 12).contains("Comment on src/a.rs:7 "));
    assert!(screen(&mut several, 70, 12).contains("Comment on src/a.rs:7-9 "));
    assert!(screen(&mut requesting, 70, 12).contains("Request changes"));
}
