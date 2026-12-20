//! That a Markdown file is shown rendered, named by its source lines, and swapped with `m`.

use std::fmt::Write;
use std::path::{Path, PathBuf};

use hue::Rgb;
use ratatui::Terminal;
use ratatui::backend::TestBackend;
use ratatui::buffer::Buffer;
use ratatui::style::Color;
use sift::command::Command;
use sift::diff::{FileDiff, Side, Source};
use sift::git::{Content, FileChange, Status};
use sift::theme::{Theme, TokyoNight};
use sift::ui::{Anchor, Annotation, Body, MARKDOWN, Markdown, Presentation, Review, Text, Viewer};

const OLD: &str = "# Notes\n\nSift shows a diff\nof **prose** as prose.\n\n- one\n- two\n";
const NEW: &str =
    "# Notes\n\nSift shows a diff\nof **prose** as rendered prose.\n\n- one\n- two\n- three\n";

fn viewer(presentation: Presentation) -> Viewer {
    let diff = FileDiff::compute(Source::new(OLD), Source::new(NEW));
    Viewer::new(diff, Path::new("notes.md"), presentation, &Theme::default())
        .expect("fixtures render")
}

fn drawn(viewer: &mut Viewer) -> String {
    let mut terminal = Terminal::new(TestBackend::new(80, 10)).expect("test backend starts");
    terminal.draw(|frame| frame.render_widget(&mut *viewer, frame.area())).expect("draw succeeds");
    describe(terminal.backend().buffer())
}

fn after(commands: &[Command]) -> (Viewer, String) {
    let mut viewer = viewer(Presentation::default());
    drawn(&mut viewer);
    for command in commands {
        viewer.run(*command).expect("fixtures render");
    }
    let screen = drawn(&mut viewer);
    (viewer, screen)
}

fn describe(buffer: &Buffer) -> String {
    let area = buffer.area();
    let mut out = String::new();

    for y in 0..area.height {
        let mut text = String::new();
        let mut tints = String::new();
        for x in 0..area.width {
            let cell = &buffer[(x, y)];
            text.push_str(cell.symbol());
            tints.push(tint(cell.bg));
        }
        writeln!(out, "{}\n{}", text.trim_end(), tints.trim_end_matches('.'))
            .expect("writing to a String cannot fail");
    }
    out
}

fn tint(color: Color) -> char {
    let tints = TokyoNight::TINTS;
    let Color::Rgb(red, green, blue) = color else {
        return '?';
    };
    match Rgb::new(red, green, blue) {
        found if found == tints.background => '.',
        found if found == tints.filler => ' ',
        found if found == tints.removed => '-',
        found if found == tints.removed_emphasis => '=',
        found if found == tints.added => '+',
        found if found == tints.added_emphasis => '#',
        found if found == tints.under_cursor(tints.background) => ':',
        found if found == tints.under_cursor(tints.filler) => '_',
        _ => '~',
    }
}

fn markdown_change(path: &str) -> FileChange {
    FileChange {
        status: Status::Modified,
        path: PathBuf::from(path),
        previous: None,
        generated: false,
        content: Content::Text(FileDiff::compute(Source::new(OLD), Source::new(NEW))),
    }
}

#[test]
fn a_markdown_file_opens_rendered_and_numbered_by_its_source_lines() {
    insta::assert_snapshot!(after(&[]).1);
}

#[test]
fn m_shows_the_markdown_as_written_and_m_again_renders_it() {
    let (_, rendered) = after(&[]);
    let (_, written) = after(&[Command::ToggleMarkdown]);
    let (_, again) = after(&[Command::ToggleMarkdown, Command::ToggleMarkdown]);

    insta::assert_snapshot!(written);
    assert_eq!(again, rendered);
}

#[test]
fn a_markdown_file_set_to_raw_opens_as_written() {
    let mut raw = viewer(Presentation { markdown: Markdown::Raw, ..Presentation::default() });

    assert_eq!(drawn(&mut raw), after(&[Command::ToggleMarkdown]).1);
}

#[test]
fn the_cursor_stays_on_the_paragraph_it_was_on_across_m() {
    let (mut viewer, _) = after(&[Command::NextLine, Command::NextLine]);
    let rendered = viewer.line();
    viewer.run(Command::ToggleMarkdown).expect("fixtures render");

    assert_eq!((rendered, viewer.line()), (Some(3), Some(3)));
}

#[test]
fn copying_a_rendered_paragraph_copies_the_markdown_it_was_written_in() {
    let (viewer, _) = after(&[Command::NextLine, Command::NextLine]);

    assert_eq!(
        viewer.text().as_deref(),
        Some("Sift shows a diff\nof **prose** as rendered prose.")
    );
}

#[test]
fn a_rendered_paragraph_is_located_at_every_line_it_was_written_on() {
    let (viewer, _) = after(&[Command::NextLine, Command::NextLine]);

    assert_eq!(viewer.located(), Some(3..=4));
}

#[test]
fn a_selection_across_rendered_blocks_names_the_source_lines_they_span() {
    let (viewer, _) =
        after(&[Command::NextLine, Command::NextLine, Command::SelectDown, Command::SelectDown]);

    assert_eq!(viewer.selection(), Some((Side::New, 3..=6)));
}

#[test]
fn an_annotation_on_a_line_inside_a_paragraph_hangs_under_the_rendered_paragraph() {
    let mut viewer = viewer(Presentation::default());
    viewer
        .annotate(vec![Annotation {
            id: "why".to_owned(),
            anchor: Anchor::line("notes.md", Side::New, 4),
            heading: "alice · 1 comment".to_owned(),
            body: Body::new(Text::new("Why rendered?", 4)),
            faded: false,
            collapsed: false,
        }])
        .expect("fixtures render");

    insta::assert_snapshot!(drawn(&mut viewer));
}

#[test]
fn only_a_markdown_file_offers_m() {
    let review = |path: &str| {
        Review::new(vec![markdown_change(path)], Presentation::default(), Theme::default())
            .expect("fixtures render")
    };

    assert!(review("notes.md").holding().contains(&MARKDOWN));
    assert!(!review("notes.txt").holding().contains(&MARKDOWN));
}

#[test]
fn the_status_says_when_markdown_is_rendered() {
    let mut review =
        Review::new(vec![markdown_change("notes.md")], Presentation::default(), Theme::default())
            .expect("fixtures render");
    let rendered = review.laid();
    review.run(Command::ToggleMarkdown).expect("fixtures render");

    assert_eq!(
        (rendered.as_str(), review.laid().as_str()),
        ("side by side · rendered", "side by side")
    );
}

#[test]
fn markdown_shown_as_written_stays_that_way_in_the_next_file() {
    let mut review = Review::new(
        vec![markdown_change("a.md"), markdown_change("b.md")],
        Presentation::default(),
        Theme::default(),
    )
    .expect("fixtures render");
    review.run(Command::ToggleMarkdown).expect("fixtures render");
    review.run(Command::NextFile).expect("fixtures render");

    assert_eq!(review.laid(), "side by side");
}
