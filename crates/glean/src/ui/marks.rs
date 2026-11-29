//! Markdown still being typed, coloured where it stands rather than drawn as it will read.

use std::path::PathBuf;

use comrak::nodes::{NodeCodeBlock, NodeValue, Sourcepos};
use comrak::{Arena, Node, Options, parse_document};
use editor::{Mark, Place};
use ratatui::style::{Color, Modifier, Style};
use sift::diff::Source;

use crate::ui::Markdown;

const DEEPEST: u8 = 200;

/// The marks found so far in the lines being typed.
struct Marking<'typed, 'look> {
    lines: &'typed [String],
    markdown: Markdown<'look>,
    found: Vec<Mark>,
}

impl Markdown<'_> {
    pub fn marks(&self, lines: &[String]) -> Vec<Mark> {
        let mut options = Options::default();
        options.extension.strikethrough = true;
        options.extension.table = true;
        options.extension.autolink = true;
        options.extension.tasklist = true;
        let arena = Arena::new();
        let document = parse_document(&arena, &lines.join("\n"), &options);
        let mut marking = Marking { lines, markdown: *self, found: Vec::new() };
        marking.walk(document, Style::new(), 0);

        marking.found
    }
}

impl Marking<'_, '_> {
    fn walk(&mut self, node: Node<'_>, inherited: Style, layer: u8) {
        let (own, at) = {
            let data = node.data.borrow();
            if let NodeValue::CodeBlock(block) = &data.value {
                self.code(block, data.sourcepos, layer);
                return;
            }
            (self.style(&data.value), data.sourcepos)
        };
        let Some(own) = own else {
            for child in node.children() {
                self.walk(child, inherited, layer);
            }
            return;
        };
        let style = inherited.patch(own);
        let start = Place { line: at.start.line.saturating_sub(1), byte: at.start.column - 1 };
        let end = Place { line: at.end.line.saturating_sub(1), byte: at.end.column };
        self.found.push(Mark { start, end, style, layer });
        for child in node.children() {
            self.walk(child, style, layer.saturating_add(1).min(DEEPEST));
        }
    }

    fn style(&self, value: &NodeValue) -> Option<Style> {
        let colors = self.markdown.colors;
        let accent = Style::new().fg(Color::from(colors.accent));
        let muted = Style::new().fg(Color::from(colors.tints.muted));

        Some(match value {
            NodeValue::Heading(heading) if heading.level <= 2 => {
                accent.add_modifier(Modifier::BOLD)
            }
            NodeValue::Heading(_) | NodeValue::Strong(_) => {
                Style::new().add_modifier(Modifier::BOLD)
            }
            NodeValue::Emph(_) => Style::new().add_modifier(Modifier::ITALIC),
            NodeValue::Strikethrough(_) => Style::new().add_modifier(Modifier::CROSSED_OUT),
            NodeValue::Code(_) => Style::new()
                .fg(Color::from(colors.tints.attention))
                .bg(Color::from(colors.tints.filler)),
            NodeValue::Link(_) => accent.add_modifier(Modifier::UNDERLINED),
            NodeValue::BlockQuote => muted,
            _ => return None,
        })
    }

    fn code(&mut self, block: &NodeCodeBlock, at: Sourcepos, layer: u8) {
        let muted = Style::new().fg(Color::from(self.markdown.colors.tints.muted));
        let first = at.start.line.saturating_sub(1);
        let last = at.end.line.saturating_sub(1);
        for line in first..=last {
            let Some(typed) = self.lines.get(line) else {
                continue;
            };
            let end = Place { line, byte: typed.len() };
            self.found.push(Mark { start: Place { line, byte: 0 }, end, style: muted, layer });
        }
        if !block.fenced {
            return;
        }

        let language = block.info.split_whitespace().next().unwrap_or_default();
        let source = Source::new(block.literal.trim_end_matches('\n').to_owned());
        let path = PathBuf::from(format!("fence.{language}"));
        let Ok(highlighting) = self.markdown.syntax.highlight(&source, &path) else {
            return;
        };
        let plain = Style::new().fg(Color::from(self.markdown.colors.tints.foreground));
        let inner = layer.saturating_add(1).min(DEEPEST);
        for (index, text) in source.lines().enumerate() {
            let line = first + 1 + index;
            let shift = block.fence_offset;
            let fits = self.lines.get(line).is_some_and(|typed| typed.len() >= shift + text.len());
            if text.is_empty() || !fits {
                continue;
            }
            let place = |byte: usize| Place { line, byte: shift + byte };
            self.found.push(Mark {
                start: place(0),
                end: place(text.len()),
                style: plain,
                layer: inner,
            });
            for token in highlighting.line(index) {
                let end = token.span.end.min(text.len());
                if token.span.start < end {
                    self.found.push(Mark {
                        start: place(token.span.start),
                        end: place(end),
                        style: Style::new().fg(Color::from(token.color)),
                        layer: inner.saturating_add(1),
                    });
                }
            }
        }
    }
}
