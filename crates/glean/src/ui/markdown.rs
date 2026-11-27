//! Markdown as GitHub writes it, drawn as the lines of a terminal.

use std::path::PathBuf;

use comrak::nodes::{AlertType, ListType, NodeValue};
use comrak::{Arena, Node, Options, parse_document};
use hue::Rgb;
use ratatui::style::{Color, Modifier, Style};
use ratatui::text::{Line, Span};
use sift::diff::Source;
use sift::syntax::Syntax;

use crate::ui::Colors;

const BULLET: &str = "• ";
const TODO: &str = "\u{f51d} ";
const DONE: &str = "\u{f4a7} ";
const QUOTE: &str = "▎ ";
const SUMMARY: &str = "▸ ";
const TAB: &str = "    ";
const NARROWEST_COLUMN: usize = 3;

/// A piece of running text and how it is drawn. A piece that is `"\n"` ends
/// the line it is on.
type Piece = (String, Style);

/// What Markdown is drawn with: the colours of the page it is on, and the
/// syntax theme its code is highlighted in.
#[derive(Clone, Copy, Debug)]
pub struct Markdown<'look> {
    pub colors: Colors,
    pub syntax: &'look Syntax,
}

impl Markdown<'_> {
    pub fn lines(&self, text: &str, width: usize) -> Vec<Line<'static>> {
        if width == 0 || text.trim().is_empty() {
            return Vec::new();
        }
        let mut options = Options::default();
        options.extension.strikethrough = true;
        options.extension.table = true;
        options.extension.autolink = true;
        options.extension.tasklist = true;
        options.extension.footnotes = true;
        options.extension.alerts = true;
        options.extension.shortcodes = true;
        options.extension.math_dollars = true;
        options.extension.math_code = true;
        let arena = Arena::new();
        let document = parse_document(&arena, text, &options);

        self.blocks(document, width, true)
    }

    fn ink(color: Rgb) -> Style {
        Style::new().fg(Color::from(color))
    }

    fn muted(&self) -> Style {
        Self::ink(self.colors.tints.muted)
    }

    fn code_style(&self) -> Style {
        Self::ink(self.colors.tints.attention).bg(Color::from(self.colors.tints.filler))
    }

    fn blocks(&self, node: Node<'_>, width: usize, spaced: bool) -> Vec<Line<'static>> {
        let mut lines: Vec<Line<'static>> = Vec::new();
        for child in node.children() {
            let drawn = self.block(child, width);
            if drawn.is_empty() {
                continue;
            }
            if spaced && !lines.is_empty() {
                lines.push(Line::default());
            }
            lines.extend(drawn);
        }

        lines
    }

    fn block(&self, node: Node<'_>, width: usize) -> Vec<Line<'static>> {
        let value = node.data().value.clone();
        match value {
            NodeValue::Paragraph => flowed(&self.inlines(node, Style::new()), width),
            NodeValue::Heading(heading) => {
                let bold = Style::new().add_modifier(Modifier::BOLD);
                let style = if heading.level <= 2 {
                    bold.fg(Color::from(self.colors.accent))
                } else {
                    bold
                };
                flowed(&self.inlines(node, style), width)
            }
            NodeValue::BlockQuote | NodeValue::MultilineBlockQuote(_) => {
                let quoted = self.blocks(node, width.saturating_sub(2), true);
                led(quoted, QUOTE, QUOTE, self.muted())
            }
            NodeValue::Alert(alert) => {
                let (name, color) = match alert.alert_type {
                    AlertType::Note => ("Note", self.colors.accent),
                    AlertType::Tip => ("Tip", self.colors.tints.added_text),
                    AlertType::Important => ("Important", self.colors.merged),
                    AlertType::Warning => ("Warning", self.colors.tints.attention),
                    AlertType::Caution => ("Caution", self.colors.tints.removed_text),
                    _ => ("Note", self.colors.tints.muted),
                };
                let title = alert.title.unwrap_or_else(|| name.to_owned());
                let heading = Self::ink(color).add_modifier(Modifier::BOLD);
                let mut lines = vec![Line::from(Span::styled(title, heading))];
                lines.extend(self.blocks(node, width.saturating_sub(2), true));
                led(lines, QUOTE, QUOTE, Self::ink(color))
            }
            NodeValue::List(list) => {
                let mut lines = Vec::new();
                for (index, item) in node.children().enumerate() {
                    let marker = match (&item.data().value, list.list_type) {
                        (NodeValue::TaskItem(task), _) if task.symbol.is_some() => DONE.to_owned(),
                        (NodeValue::TaskItem(_), _) => TODO.to_owned(),
                        (_, ListType::Ordered) => format!("{}. ", list.start + index),
                        (_, ListType::Bullet) => BULLET.to_owned(),
                    };
                    let indent = " ".repeat(Span::raw(marker.as_str()).width());
                    let body = self.blocks(item, width.saturating_sub(indent.len()), false);
                    let done = matches!(&item.data().value, NodeValue::TaskItem(task) if task.symbol.is_some());
                    let style =
                        if done { Self::ink(self.colors.tints.added_text) } else { self.muted() };
                    lines.extend(led(body, &marker, &indent, style));
                }
                lines
            }
            NodeValue::CodeBlock(code) => self.code(&code.info, &code.literal, width),
            NodeValue::MathBlock(math) => self.code("", &math.literal, width),
            NodeValue::HtmlBlock(html) => self.html(&html.literal, width),
            NodeValue::ThematicBreak(_) => {
                vec![Line::from(Span::styled(
                    "─".repeat(width),
                    Self::ink(self.colors.tints.gutter),
                ))]
            }
            NodeValue::Table(_) => self.table(node, width),
            NodeValue::FootnoteDefinition(footnote) => {
                let marker = format!("[^{}] ", footnote.name);
                let indent = " ".repeat(marker.len());
                let body = self.blocks(node, width.saturating_sub(marker.len()), true);
                led(body, &marker, &indent, self.muted())
            }
            _ => self.blocks(node, width, true),
        }
    }

    fn inlines(&self, node: Node<'_>, style: Style) -> Vec<Piece> {
        let mut pieces = Vec::new();
        for child in node.children() {
            let value = child.data().value.clone();
            match value {
                NodeValue::Text(text) => self.words(&text, style, &mut pieces),
                NodeValue::SoftBreak => pieces.push((" ".to_owned(), style)),
                NodeValue::LineBreak => pieces.push(("\n".to_owned(), style)),
                NodeValue::Code(code) => pieces.push((code.literal, self.code_style())),
                NodeValue::Math(math) => pieces.push((math.literal, self.code_style())),
                NodeValue::Emph(_) => {
                    pieces.extend(self.inlines(child, style.add_modifier(Modifier::ITALIC)));
                }
                NodeValue::Strong(_) => {
                    pieces.extend(self.inlines(child, style.add_modifier(Modifier::BOLD)));
                }
                NodeValue::Strikethrough(_) => {
                    pieces.extend(self.inlines(child, style.add_modifier(Modifier::CROSSED_OUT)));
                }
                NodeValue::Underline => {
                    pieces.extend(self.inlines(child, style.add_modifier(Modifier::UNDERLINED)));
                }
                NodeValue::Link(_) => {
                    let link = style
                        .fg(Color::from(self.colors.accent))
                        .add_modifier(Modifier::UNDERLINED);
                    pieces.extend(self.inlines(child, link));
                }
                NodeValue::Image(_) => {
                    let alt: String =
                        self.inlines(child, style).into_iter().map(|(text, _)| text).collect();
                    let alt = if alt.trim().is_empty() { "image".to_owned() } else { alt };
                    pieces.push((format!("[image: {alt}]"), self.muted()));
                }
                NodeValue::HtmlInline(html) if html.to_lowercase().starts_with("<br") => {
                    pieces.push(("\n".to_owned(), style));
                }
                NodeValue::HtmlInline(html) => {
                    if tagged(&html, "img") {
                        let words = attribute(&html, "alt")
                            .map_or_else(|| "[image]".to_owned(), |alt| format!("[image: {alt}]"));
                        pieces.push((words, self.muted()));
                    }
                }
                NodeValue::FootnoteReference(footnote) => {
                    pieces.push((format!("[^{}]", footnote.name), self.muted()));
                }
                NodeValue::ShortCode(shortcode) => pieces.push((shortcode.emoji, style)),
                _ => pieces.extend(self.inlines(child, style)),
            }
        }

        pieces
    }

    fn words(&self, text: &str, style: Style, pieces: &mut Vec<Piece>) {
        let named = style.fg(Color::from(self.colors.accent));
        for word in text.split_inclusive(' ') {
            let bare = word.trim_end_matches([' ', '.', ',', ':', ';', '!', '?', ')']);
            let name = |rest: &str| {
                !rest.is_empty()
                    && rest.chars().all(|character| {
                        character.is_ascii_alphanumeric() || matches!(character, '-' | '_' | '/')
                    })
            };
            let mentioned = bare.strip_prefix('@').is_some_and(name);
            let referenced = bare
                .strip_prefix('#')
                .is_some_and(|rest| !rest.is_empty() && rest.chars().all(|c| c.is_ascii_digit()));
            if mentioned || referenced {
                pieces.push((bare.to_owned(), named));
                pieces.push((word[bare.len()..].to_owned(), style));
            } else {
                pieces.push((word.to_owned(), style));
            }
        }
    }

    fn code(&self, info: &str, literal: &str, width: usize) -> Vec<Line<'static>> {
        let ground = Color::from(self.colors.tints.filler);
        let plain = Style::new().bg(ground);
        let language = info.split_whitespace().next().unwrap_or_default().to_lowercase();
        let source = Source::new(literal.trim_end_matches('\n').replace('\t', TAB));
        let path = PathBuf::from(format!("fence.{language}"));
        let highlighting = self.syntax.highlight(&source, &path).ok();
        let room = width.saturating_sub(2);

        source
            .lines()
            .enumerate()
            .map(|(index, text)| {
                let mut spans = vec![Span::styled(" ", plain)];
                let mut written = 0;
                let mut at = 0;
                let mut write = |piece: &str, style: Style, spans: &mut Vec<Span<'static>>| {
                    for character in piece.chars() {
                        let wide = Span::raw(character.to_string()).width();
                        if written + wide > room {
                            return;
                        }
                        written += wide;
                        spans.push(Span::styled(character.to_string(), style));
                    }
                };
                let highlights = highlighting.as_ref().map_or(&[][..], |found| found.line(index));
                for highlight in highlights {
                    let (start, end) = (highlight.span.start, highlight.span.end.min(text.len()));
                    if start < at || start >= end || !text.is_char_boundary(start) {
                        continue;
                    }
                    if !text.is_char_boundary(end) {
                        continue;
                    }
                    write(&text[at..start], plain, &mut spans);
                    write(&text[start..end], plain.fg(Color::from(highlight.color)), &mut spans);
                    at = end;
                }
                write(&text[at..], plain, &mut spans);
                spans.push(Span::styled(" ".repeat(width.saturating_sub(written + 1)), plain));

                Line::from(merged(spans))
            })
            .collect()
    }

    fn html(&self, literal: &str, width: usize) -> Vec<Line<'static>> {
        let mut text = String::new();
        let mut rest = literal;
        while let Some(start) = rest.find('<') {
            text.push_str(&rest[..start]);
            let after = &rest[start..];
            if let Some(comment) = after.strip_prefix("<!--") {
                rest = comment.find("-->").map_or("", |end| &comment[end + 3..]);
                continue;
            }
            let Some(end) = after.find('>') else {
                rest = "";
                break;
            };
            let tag = &after[..=end];
            if tagged(tag, "summary") {
                text.push_str(SUMMARY);
            } else if tagged(tag, "img") {
                let alt = attribute(tag, "alt").unwrap_or_else(|| "image".to_owned());
                text.push_str("[image: ");
                text.push_str(&alt);
                text.push(']');
            } else if tagged(tag, "br") || tagged(tag, "/p") || tagged(tag, "/summary") {
                text.push('\n');
            }
            rest = &after[end + 1..];
        }
        text.push_str(rest);

        let kept: Vec<&str> = text.lines().map(str::trim).filter(|line| !line.is_empty()).collect();
        let pieces: Vec<Piece> = kept
            .into_iter()
            .flat_map(|line| [(line.to_owned(), self.muted()), ("\n".to_owned(), self.muted())])
            .collect();

        flowed(&pieces, width)
    }

    fn table(&self, node: Node<'_>, width: usize) -> Vec<Line<'static>> {
        let rows: Vec<Vec<String>> = node
            .children()
            .map(|row| {
                row.children()
                    .map(|cell| {
                        let text: String = self
                            .inlines(cell, Style::new())
                            .into_iter()
                            .map(|(text, _)| text)
                            .collect();
                        text.replace('\n', " ")
                    })
                    .collect()
            })
            .collect();
        let columns = rows.iter().map(Vec::len).max().unwrap_or(0);
        if columns == 0 {
            return Vec::new();
        }
        let widest = (width.saturating_sub(3 * (columns - 1)) / columns).max(NARROWEST_COLUMN);
        let widths: Vec<usize> = (0..columns)
            .map(|column| {
                rows.iter()
                    .filter_map(|row| row.get(column))
                    .map(|cell| Span::raw(cell.as_str()).width())
                    .max()
                    .unwrap_or(0)
                    .clamp(1, widest)
            })
            .collect();
        let rule = Self::ink(self.colors.tints.gutter);

        let mut lines = Vec::new();
        for (index, row) in rows.iter().enumerate() {
            let style =
                if index == 0 { Style::new().add_modifier(Modifier::BOLD) } else { Style::new() };
            let mut spans = Vec::new();
            for (column, wide) in widths.iter().enumerate() {
                if column > 0 {
                    spans.push(Span::styled(" │ ", rule));
                }
                let cell = row.get(column).map_or("", String::as_str);
                let cell = clipped(cell, *wide);
                let pad = wide.saturating_sub(Span::raw(cell.as_str()).width());
                spans.push(Span::styled(format!("{cell}{}", " ".repeat(pad)), style));
            }
            lines.push(Line::from(spans));
            if index == 0 {
                let ruled: Vec<String> = widths.iter().map(|wide| "─".repeat(*wide)).collect();
                lines.push(Line::from(Span::styled(ruled.join("─┼─"), rule)));
            }
        }

        lines
    }
}

fn tagged(tag: &str, name: &str) -> bool {
    let inner = tag.trim_start_matches('<').to_lowercase();

    inner.strip_prefix(name).is_some_and(|rest| {
        rest.starts_with(|character: char| {
            character.is_whitespace() || matches!(character, '>' | '/')
        })
    })
}

fn attribute(tag: &str, name: &str) -> Option<String> {
    let lower = tag.to_lowercase();
    let start = lower.find(&format!("{name}=\""))? + name.len() + 2;
    let end = tag[start..].find('"')? + start;

    Some(tag[start..end].to_owned()).filter(|value| !value.trim().is_empty())
}

fn led(lines: Vec<Line<'static>>, first: &str, rest: &str, style: Style) -> Vec<Line<'static>> {
    lines
        .into_iter()
        .enumerate()
        .map(|(index, line)| {
            let lead = if index == 0 { first } else { rest };
            let mut spans = vec![Span::styled(lead.to_owned(), style)];
            spans.extend(line.spans);

            Line::from(spans)
        })
        .collect()
}

fn merged(spans: Vec<Span<'static>>) -> Vec<Span<'static>> {
    let mut merged: Vec<Span<'static>> = Vec::new();
    for span in spans {
        match merged.last_mut() {
            Some(last) if last.style == span.style => {
                last.content = format!("{}{}", last.content, span.content).into();
            }
            _ => merged.push(span),
        }
    }

    merged
}

fn clipped(text: &str, room: usize) -> String {
    if Span::raw(text).width() <= room {
        return text.to_owned();
    }
    let mut kept = String::new();
    for character in text.chars() {
        if Span::raw(kept.as_str()).width() + Span::raw(character.to_string()).width() + 1 > room {
            break;
        }
        kept.push(character);
    }
    kept.push('…');

    kept
}

fn flowed(pieces: &[Piece], width: usize) -> Vec<Line<'static>> {
    let mut lines: Vec<Vec<Span<'static>>> = vec![Vec::new()];
    let mut used = 0;
    let mut spaced = false;
    let mut last = Style::new();
    let end = |lines: &mut Vec<Vec<Span<'static>>>, used: &mut usize| {
        lines.push(Vec::new());
        *used = 0;
    };

    for (text, style) in pieces {
        for (index, paragraph) in text.split('\n').enumerate() {
            if index > 0 {
                end(&mut lines, &mut used);
                spaced = false;
            }
            for (position, word) in paragraph.split(' ').enumerate() {
                if position > 0 {
                    spaced = true;
                }
                if word.is_empty() {
                    continue;
                }
                let wide = Span::raw(word).width();
                let gap = usize::from(spaced && used > 0);
                if used > 0 && used + gap + wide > width {
                    end(&mut lines, &mut used);
                } else if gap == 1 {
                    let row = lines.last_mut().expect("there is always a line being written");
                    let joined = if last == *style { *style } else { Style::new() };
                    row.push(Span::styled(" ", joined));
                    used += 1;
                }
                spaced = false;
                last = *style;
                let mut word = word.replace('\t', TAB);
                while Span::raw(word.as_str()).width() > width && width > 0 {
                    let mut head = String::new();
                    for character in word.chars() {
                        if Span::raw(head.as_str()).width() + 1 > width {
                            break;
                        }
                        head.push(character);
                    }
                    word.drain(..head.len());
                    let row = lines.last_mut().expect("there is always a line being written");
                    row.push(Span::styled(head, *style));
                    end(&mut lines, &mut used);
                }
                used += Span::raw(word.as_str()).width();
                let row = lines.last_mut().expect("there is always a line being written");
                row.push(Span::styled(word, *style));
            }
        }
    }
    while lines.last().is_some_and(Vec::is_empty) {
        lines.pop();
    }

    lines.into_iter().map(|spans| Line::from(merged(spans))).collect()
}
