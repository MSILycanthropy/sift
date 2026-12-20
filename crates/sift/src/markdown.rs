//! Markdown rendered to text, a block to a line, so that prose diffs as prose.

use std::ops::Range;

use pulldown_cmark::{
    Alignment, BlockQuoteKind, CodeBlockKind, Event, HeadingLevel, LinkType, MetadataBlockKind,
    Options, Parser, Tag, TagEnd,
};
use unicode_width::UnicodeWidthStr;

use crate::diff::{ChangeKind, Decoration, FileDiff, Highlight, Highlighting, Source, Span};
use crate::syntax::{self, Paint, Syntax};

#[derive(Debug, thiserror::Error)]
pub enum Error {
    #[error(transparent)]
    Syntax(#[from] syntax::Error),
}

pub type Result<T> = std::result::Result<T, Error>;

/// One side of a diff rendered from Markdown: its text, a block to a line, how
/// that text is painted, and the source lines each rendered line came from.
#[derive(Clone, Debug, Default, PartialEq, Eq, Hash)]
pub struct Rendered {
    source: Source,
    highlighting: Highlighting,
    origins: Vec<Range<usize>>,
}

impl Rendered {
    pub fn source(&self) -> &Source {
        &self.source
    }

    pub fn highlighting(&self) -> &Highlighting {
        &self.highlighting
    }

    pub fn origin(&self, line: usize) -> Range<usize> {
        self.origins[line].clone()
    }
}

/// Both sides of a Markdown diff, rendered so that a table on both sides is
/// drawn to the same column widths and its unchanged rows still match.
#[derive(Clone, Debug, Default, PartialEq, Eq, Hash)]
pub struct Rendering {
    pub old: Rendered,
    pub new: Rendered,
}

impl Rendering {
    pub fn new(diff: &FileDiff, syntax: &Syntax) -> Result<Self> {
        let old = Document::parse(diff.old.text(), syntax)?;
        let new = Document::parse(diff.new.text(), syntax)?;
        let (old_widths, new_widths) = widths(diff, &old, &new);

        Ok(Self { old: old.render(&old_widths, syntax), new: new.render(&new_widths, syntax) })
    }
}

/// Where each source line starts, to turn the byte ranges the parser reports
/// into the lines they cover.
#[derive(Clone, Debug, Default, PartialEq, Eq, Hash)]
struct Lines {
    starts: Vec<usize>,
}

impl Lines {
    fn new(text: &str) -> Self {
        let starts = std::iter::once(0)
            .chain(text.match_indices('\n').map(|(position, _)| position + 1))
            .collect();
        Self { starts }
    }

    fn of(&self, bytes: &Range<usize>) -> Range<usize> {
        let line = |byte: usize| self.starts.partition_point(|&start| start <= byte).max(1) - 1;
        let last = bytes.end.saturating_sub(1).max(bytes.start);
        line(bytes.start)..line(last) + 1
    }
}

/// A rendered line as it is built: its text, how it is painted, and the
/// source bytes it came from.
#[derive(Clone, Debug, Default, PartialEq, Eq, Hash)]
struct Line {
    text: String,
    highlights: Vec<Highlight>,
    origin: Option<Range<usize>>,
}

impl Line {
    fn push(&mut self, text: &str, paint: Paint) {
        if text.is_empty() {
            return;
        }
        let start = self.text.len();
        self.text.push_str(text);
        let end = self.text.len();
        match self.highlights.last_mut() {
            Some(last)
                if last.span.end == start
                    && last.color == paint.color
                    && last.decoration == paint.decoration =>
            {
                last.span.end = end;
            }
            _ => self.highlights.push(Highlight {
                span: Span { start, end },
                color: paint.color,
                decoration: paint.decoration,
            }),
        }
    }

    fn push_highlighted(&mut self, text: &str, highlights: &[Highlight]) {
        let offset = self.text.len();
        self.text.push_str(text);
        self.highlights.extend(highlights.iter().map(|highlight| Highlight {
            span: Span { start: highlight.span.start + offset, end: highlight.span.end + offset },
            ..*highlight
        }));
    }

    fn reach(&mut self, bytes: &Range<usize>) {
        self.origin = Some(match self.origin.take() {
            Some(origin) => origin.start.min(bytes.start)..origin.end.max(bytes.end),
            None => bytes.clone(),
        });
    }

    fn width(&self) -> usize {
        self.text.width()
    }
}

#[derive(Clone, Debug, PartialEq)]
enum Block {
    Line(Line),
    Table(Table),
}

/// A table as it is read, before it knows how wide its columns are drawn.
#[derive(Clone, Debug, Default, PartialEq)]
struct Table {
    prefix: Line,
    alignments: Vec<Alignment>,
    rows: Vec<TableRow>,
    origin: Range<usize>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Hash)]
struct TableRow {
    cells: Vec<Line>,
    header: bool,
    origin: Range<usize>,
}

impl Table {
    fn widths(&self) -> Vec<usize> {
        let columns = self.rows.iter().map(|row| row.cells.len()).max().unwrap_or(0);
        (0..columns)
            .map(|column| {
                self.rows
                    .iter()
                    .filter_map(|row| row.cells.get(column))
                    .map(Line::width)
                    .max()
                    .unwrap_or(0)
            })
            .collect()
    }

    fn lines(&self, widths: &[usize], syntax: &Syntax) -> Vec<Line> {
        let rule = syntax.paint("punctuation.delimiter");
        let foreground = syntax.foreground();
        let mut lines = Vec::new();

        for row in &self.rows {
            let mut line = Line { origin: Some(row.origin.clone()), ..self.prefix.clone() };
            for (column, width) in widths.iter().enumerate() {
                if column > 0 {
                    line.push(" │ ", rule);
                }
                let cell = row.cells.get(column);
                let slack = width.saturating_sub(cell.map_or(0, Line::width));
                let before = match self.alignments.get(column) {
                    Some(Alignment::Right) => slack,
                    Some(Alignment::Center) => slack / 2,
                    Some(Alignment::Left | Alignment::None) | None => 0,
                };
                line.push(&" ".repeat(before), foreground);
                if let Some(cell) = cell {
                    line.push_highlighted(&cell.text, &cell.highlights);
                }
                if column + 1 < widths.len() {
                    line.push(&" ".repeat(slack - before), foreground);
                }
            }
            lines.push(line);

            if row.header {
                let delimiter = row.origin.end + 1;
                let mut separator =
                    Line { origin: Some(delimiter..delimiter), ..self.prefix.clone() };
                let dashes: Vec<String> = widths.iter().map(|width| "─".repeat(*width)).collect();
                separator.push(&dashes.join("─┼─"), rule);
                lines.push(separator);
            }
        }

        lines
    }
}

/// One side parsed into blocks, before its tables know their column widths.
#[derive(Clone, Debug, Default, PartialEq)]
struct Document {
    blocks: Vec<Block>,
    lines: Lines,
}

impl Document {
    fn parse(text: &str, syntax: &Syntax) -> Result<Self> {
        let options = Options::ENABLE_TABLES
            | Options::ENABLE_STRIKETHROUGH
            | Options::ENABLE_TASKLISTS
            | Options::ENABLE_GFM
            | Options::ENABLE_YAML_STYLE_METADATA_BLOCKS
            | Options::ENABLE_PLUSES_DELIMITED_METADATA_BLOCKS;
        let mut builder = Builder::new(syntax);
        for (event, bytes) in Parser::new_ext(text, options).into_offset_iter() {
            builder.event(event, &bytes)?;
        }
        builder.close();

        Ok(Self { blocks: builder.blocks, lines: Lines::new(text) })
    }

    fn tables(&self) -> impl Iterator<Item = &Table> {
        self.blocks.iter().filter_map(|block| match block {
            Block::Table(table) => Some(table),
            Block::Line(_) => None,
        })
    }

    fn render(&self, widths: &[Vec<usize>], syntax: &Syntax) -> Rendered {
        let mut text = String::new();
        let mut highlights = Vec::new();
        let mut origins = Vec::new();
        let mut emit = |line: &Line| {
            if !origins.is_empty() {
                text.push('\n');
            }
            text.push_str(&line.text);
            highlights.push(line.highlights.clone());
            origins.push(self.lines.of(&line.origin.clone().unwrap_or_default()));
        };

        let mut widths = widths.iter();
        for block in &self.blocks {
            match block {
                Block::Line(line) => emit(line),
                Block::Table(table) => {
                    let widths = widths.next().expect("every table has its widths");
                    for line in table.lines(widths, syntax) {
                        emit(&line);
                    }
                }
            }
        }
        if text.is_empty() {
            highlights.clear();
            origins.clear();
        }

        Rendered { source: Source::new(text), highlighting: Highlighting::new(highlights), origins }
    }
}

/// What a container block puts before each line inside it: a quote's bar, or
/// a list item's marker on its first line and the marker's width of space
/// after that.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
enum Container {
    Quote,
    List(Option<u64>),
    Item { marker: Option<Marker>, width: usize },
}

/// A list item's marker, and the highlight name it is painted as.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
struct Marker {
    text: String,
    name: &'static str,
}

/// A block drawn line for line from its source, as code is, and the language
/// it is highlighted in.
#[derive(Clone, Debug, Default, PartialEq, Eq, Hash)]
struct Code {
    language: String,
    lines: Vec<String>,
    origins: Vec<Range<usize>>,
    open: bool,
}

impl Code {
    fn new(language: impl Into<String>) -> Self {
        Self { language: language.into(), ..Self::default() }
    }

    fn take(&mut self, text: &str, bytes: &Range<usize>) {
        let contiguous = bytes.len() == text.len();
        let mut offset = 0;
        for piece in text.split_inclusive('\n') {
            let at = if contiguous { bytes.start + offset } else { bytes.start };
            offset += piece.len();
            if !self.open {
                self.lines.push(String::new());
                self.origins.push(at..at);
                self.open = true;
            }
            self.lines
                .last_mut()
                .expect("a line was opened above")
                .push_str(piece.trim_end_matches('\n').trim_end_matches('\r'));
            let origin = self.origins.last_mut().expect("a line was opened above");
            origin.end = origin.end.max(at + piece.len());
            if piece.ends_with('\n') {
                self.open = false;
            }
        }
    }
}

/// A parse in progress: the blocks finished so far, the line being written,
/// and everything the parser is inside of.
#[derive(Clone, Debug, PartialEq)]
struct Builder<'a> {
    syntax: &'a Syntax,
    blocks: Vec<Block>,
    line: Option<Line>,
    names: Vec<&'static str>,
    containers: Vec<Container>,
    code: Option<Code>,
    table: Option<Table>,
    row: Option<TableRow>,
}

impl<'a> Builder<'a> {
    fn new(syntax: &'a Syntax) -> Self {
        Self {
            syntax,
            blocks: Vec::new(),
            line: None,
            names: Vec::new(),
            containers: Vec::new(),
            code: None,
            table: None,
            row: None,
        }
    }

    fn event(&mut self, event: Event, bytes: &Range<usize>) -> Result<()> {
        match event {
            Event::Start(tag) => self.start(tag, bytes),
            Event::End(tag) => self.end(tag, bytes)?,
            Event::Text(text) | Event::Html(text) => self.text(&text, bytes),
            Event::InlineHtml(text) => self.styled(&text, bytes, "tag"),
            Event::Code(text) => self.styled(&text, bytes, "markup.raw"),
            Event::InlineMath(text) | Event::DisplayMath(text) => {
                self.styled(&text, bytes, "markup.math");
            }
            Event::FootnoteReference(label) => {
                self.styled(&format!("[^{label}]"), bytes, "markup.link.label");
            }
            Event::SoftBreak => self.text(" ", bytes),
            Event::HardBreak => self.close(),
            Event::Rule => {
                self.begin(bytes);
                self.open(bytes);
                let paint = self.syntax.paint("punctuation.special");
                self.line.as_mut().expect("a line was opened above").push(&"─".repeat(24), paint);
                self.close();
            }
            Event::TaskListMarker(checked) => self.check(checked),
        }
        Ok(())
    }

    fn start(&mut self, tag: Tag, bytes: &Range<usize>) {
        match tag {
            Tag::Paragraph => self.begin(bytes),
            Tag::Heading { level, .. } => {
                self.begin(bytes);
                self.names.push(heading(level));
            }
            Tag::BlockQuote(kind) => {
                self.begin(bytes);
                self.containers.push(Container::Quote);
                self.names.push("markup.quote");
                if let Some(kind) = kind {
                    self.styled(alert(kind), &(bytes.start..bytes.start), "markup.strong");
                    self.close();
                }
            }
            Tag::CodeBlock(kind) => {
                self.begin(bytes);
                let language = match kind {
                    CodeBlockKind::Fenced(info) => info
                        .split(|character: char| {
                            character.is_whitespace() || character == ',' || character == '{'
                        })
                        .next()
                        .unwrap_or_default()
                        .to_owned(),
                    CodeBlockKind::Indented => String::new(),
                };
                self.code = Some(Code::new(language));
            }
            Tag::HtmlBlock => {
                self.begin(bytes);
                self.code = Some(Code::new("html"));
            }
            Tag::MetadataBlock(kind) => {
                self.begin(bytes);
                self.code = Some(Code::new(match kind {
                    MetadataBlockKind::YamlStyle => "yaml",
                    MetadataBlockKind::PlusesStyle => "toml",
                }));
            }
            Tag::List(start) => {
                self.begin(bytes);
                self.containers.push(Container::List(start));
            }
            Tag::Item => self.item(),
            Tag::Table(alignments) => {
                self.begin(bytes);
                let prefix = self.prefix();
                self.table =
                    Some(Table { prefix, alignments, rows: Vec::new(), origin: bytes.clone() });
            }
            Tag::TableHead => {
                self.row =
                    Some(TableRow { cells: Vec::new(), header: true, origin: bytes.clone() });
                self.names.push("markup.strong");
            }
            Tag::TableRow => {
                self.row =
                    Some(TableRow { cells: Vec::new(), header: false, origin: bytes.clone() });
            }
            Tag::TableCell => self.line = Some(Line::default()),
            Tag::Emphasis => self.names.push("markup.italic"),
            Tag::Strong => self.names.push("markup.strong"),
            Tag::Strikethrough => self.names.push("markup.strikethrough"),
            Tag::Link { link_type, .. } => self.names.push(match link_type {
                LinkType::Autolink | LinkType::Email => "markup.link.url",
                _ => "markup.link.label",
            }),
            Tag::Image { .. } => {
                self.names.push("markup.link.label");
                self.text("[", bytes);
            }
            Tag::FootnoteDefinition(_)
            | Tag::DefinitionList
            | Tag::DefinitionListTitle
            | Tag::DefinitionListDefinition
            | Tag::Superscript
            | Tag::Subscript => {}
        }
    }

    fn end(&mut self, tag: TagEnd, bytes: &Range<usize>) -> Result<()> {
        match tag {
            TagEnd::Paragraph => self.close(),
            TagEnd::Heading(_) => {
                self.close();
                self.names.pop();
            }
            TagEnd::BlockQuote(_) => {
                self.close();
                self.containers.pop();
                self.names.pop();
            }
            TagEnd::CodeBlock | TagEnd::HtmlBlock | TagEnd::MetadataBlock(_) => self.code()?,
            TagEnd::List(_) => {
                self.close();
                self.containers.pop();
            }
            TagEnd::Item => {
                if matches!(self.containers.last(), Some(Container::Item { marker: Some(_), .. })) {
                    self.open(bytes);
                }
                self.close();
                self.containers.pop();
            }
            TagEnd::Table => {
                let table = self.table.take().expect("a table's end follows its start");
                self.blocks.push(Block::Table(table));
            }
            TagEnd::TableHead => {
                self.names.pop();
                self.finish_row();
            }
            TagEnd::TableRow => self.finish_row(),
            TagEnd::TableCell => {
                let cell = self.line.take().unwrap_or_default();
                self.row.as_mut().expect("a cell is inside a row").cells.push(cell);
            }
            TagEnd::Emphasis | TagEnd::Strong | TagEnd::Strikethrough | TagEnd::Link => {
                self.names.pop();
            }
            TagEnd::Image => {
                self.text("]", bytes);
                self.names.pop();
            }
            TagEnd::FootnoteDefinition
            | TagEnd::DefinitionList
            | TagEnd::DefinitionListTitle
            | TagEnd::DefinitionListDefinition
            | TagEnd::Superscript
            | TagEnd::Subscript => {}
        }
        Ok(())
    }

    fn begin(&mut self, bytes: &Range<usize>) {
        self.close();
        if self.containers.is_empty() && !self.blocks.is_empty() {
            let before = bytes.start.saturating_sub(1);
            self.blocks.push(Block::Line(Line { origin: Some(before..before), ..Line::default() }));
        }
    }

    fn item(&mut self) {
        let depth =
            self.containers.iter().filter(|container| **container == Container::List(None)).count();
        let marker = match self.containers.iter_mut().rev().find_map(|container| match container {
            Container::List(start) => Some(start),
            Container::Quote | Container::Item { .. } => None,
        }) {
            Some(Some(number)) => {
                let marker = format!("{number}. ");
                *number += 1;
                marker
            }
            Some(None) | None => ["• ", "◦ ", "▪ "][depth.saturating_sub(1) % 3].to_owned(),
        };
        let width = marker.width();
        self.containers.push(Container::Item {
            marker: Some(Marker { text: marker, name: "markup.list" }),
            width,
        });
    }

    fn check(&mut self, checked: bool) {
        if let Some(Container::Item { marker: Some(marker), width }) = self.containers.last_mut() {
            *marker = if checked {
                Marker { text: "☑ ".to_owned(), name: "markup.list.checked" }
            } else {
                Marker { text: "☐ ".to_owned(), name: "markup.list.unchecked" }
            };
            *width = marker.text.width();
        }
    }

    fn prefix(&mut self) -> Line {
        let syntax = self.syntax;
        let mut line = Line::default();
        for container in &mut self.containers {
            match container {
                Container::Quote => line.push("▎ ", syntax.paint("markup.quote")),
                Container::List(_) => {}
                Container::Item { marker, width } => match marker.take() {
                    Some(marker) => line.push(&marker.text, syntax.paint(marker.name)),
                    None => line.push(&" ".repeat(*width), syntax.foreground()),
                },
            }
        }
        line
    }

    fn open(&mut self, bytes: &Range<usize>) {
        if self.line.is_none() {
            self.line = Some(self.prefix());
        }
        self.line.as_mut().expect("a line was opened above").reach(bytes);
    }

    fn close(&mut self) {
        if self.row.is_some() {
            return;
        }
        if let Some(line) = self.line.take() {
            self.blocks.push(Block::Line(line));
        }
    }

    fn paint(&self) -> Paint {
        let foreground = self.syntax.foreground();
        self.names.iter().map(|name| self.syntax.paint(name)).fold(foreground, |outer, inner| {
            Paint {
                color: if inner.color == foreground.color { outer.color } else { inner.color },
                decoration: Decoration {
                    bold: outer.decoration.bold || inner.decoration.bold,
                    italic: outer.decoration.italic || inner.decoration.italic,
                    underline: outer.decoration.underline || inner.decoration.underline,
                    strikethrough: outer.decoration.strikethrough || inner.decoration.strikethrough,
                },
            }
        })
    }

    fn text(&mut self, text: &str, bytes: &Range<usize>) {
        if let Some(code) = &mut self.code {
            code.take(text, bytes);
            return;
        }
        self.open(bytes);
        let paint = self.paint();
        self.line.as_mut().expect("a line was opened above").push(text, paint);
    }

    fn styled(&mut self, text: &str, bytes: &Range<usize>, name: &'static str) {
        self.names.push(name);
        self.text(text, bytes);
        self.names.pop();
    }

    fn code(&mut self) -> Result<()> {
        let code = self.code.take().expect("a code block's end follows its start");
        let source = Source::new(code.lines.join("\n"));
        let highlighting = self.syntax.highlight_as(&source, &code.language)?;
        let bar = self.syntax.paint("comment");

        for (index, origin) in code.origins.iter().enumerate() {
            self.open(origin);
            let line = self.line.as_mut().expect("a line was opened above");
            line.push("│ ", bar);
            line.push_highlighted(source.line(index), highlighting.line(index));
            self.close();
        }
        Ok(())
    }

    fn finish_row(&mut self) {
        let row = self.row.take().expect("a row's end follows its start");
        self.table.as_mut().expect("a row is inside a table").rows.push(row);
    }
}

fn heading(level: HeadingLevel) -> &'static str {
    match level {
        HeadingLevel::H1 => "markup.heading.1",
        HeadingLevel::H2 => "markup.heading.2",
        HeadingLevel::H3 => "markup.heading.3",
        HeadingLevel::H4 => "markup.heading.4",
        HeadingLevel::H5 => "markup.heading.5",
        HeadingLevel::H6 => "markup.heading.6",
    }
}

fn alert(kind: BlockQuoteKind) -> &'static str {
    match kind {
        BlockQuoteKind::Note => "Note",
        BlockQuoteKind::Tip => "Tip",
        BlockQuoteKind::Important => "Important",
        BlockQuoteKind::Warning => "Warning",
        BlockQuoteKind::Caution => "Caution",
    }
}

fn widths(diff: &FileDiff, old: &Document, new: &Document) -> (Vec<Vec<usize>>, Vec<Vec<usize>>) {
    let mut old_widths: Vec<Vec<usize>> = old.tables().map(Table::widths).collect();
    let mut new_widths: Vec<Vec<usize>> = new.tables().map(Table::widths).collect();
    let old_lines: Vec<Range<usize>> =
        old.tables().map(|table| old.lines.of(&table.origin)).collect();
    let mut paired = vec![false; old_lines.len()];

    for (new_index, table) in new.tables().enumerate() {
        let counterpart = counterpart(diff, &new.lines.of(&table.origin));
        let found = (0..old_lines.len()).find(|&old_index| {
            !paired[old_index]
                && old_lines[old_index].start < counterpart.end
                && counterpart.start < old_lines[old_index].end
                && old_widths[old_index].len() == new_widths[new_index].len()
        });
        let Some(old_index) = found else {
            continue;
        };
        paired[old_index] = true;
        let widest: Vec<usize> = old_widths[old_index]
            .iter()
            .zip(&new_widths[new_index])
            .map(|(old, new)| *old.max(new))
            .collect();
        old_widths[old_index].clone_from(&widest);
        new_widths[new_index] = widest;
    }

    (old_widths, new_widths)
}

fn counterpart(diff: &FileDiff, lines: &Range<usize>) -> Range<usize> {
    diff.changes
        .iter()
        .filter(|change| change.new.start < lines.end && lines.start < change.new.end)
        .map(|change| match change.kind {
            ChangeKind::Equal => {
                let start = lines.start.max(change.new.start) - change.new.start;
                let end = lines.end.min(change.new.end) - change.new.start;
                change.old.start + start..change.old.start + end
            }
            ChangeKind::Delete | ChangeKind::Insert | ChangeKind::Replace => change.old.clone(),
        })
        .reduce(|union, range| union.start.min(range.start)..union.end.max(range.end))
        .unwrap_or_default()
}
