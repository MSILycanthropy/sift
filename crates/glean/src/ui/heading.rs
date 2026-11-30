//! The top of a pull request's screens: its title and state, and the tabs its screens sit under.

use hue::Rgb;
use ratatui::buffer::Buffer;
use ratatui::layout::Rect;
use ratatui::style::{Color, Modifier, Style};
use ratatui::text::{Line, Span};
use ratatui::widgets::Widget;

use crate::model::{PullRequest, Repository, State};
use crate::ui::listing::{CHANGES, shares};
use crate::ui::{Colors, icon};

const MARGIN: u16 = 2;
const TABS: u16 = 5;

/// Which of a pull request's screens is showing.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum Tab {
    #[default]
    Conversation,
    Commits,
    Checks,
    Files,
}

impl Tab {
    pub const ALL: [Self; 4] = [Self::Conversation, Self::Commits, Self::Checks, Self::Files];

    #[must_use]
    pub fn turned(self, forward: bool) -> Self {
        let count = Self::ALL.len();
        let now = Self::ALL.iter().position(|tab| *tab == self).unwrap_or(0);
        let next = if forward { now + 1 } else { now + count - 1 };

        Self::ALL[next % count]
    }
}

/// What the top of a pull request's screens says: whose it is and where it
/// stands, and how much sits under each tab.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct Heading {
    pub repository: Repository,
    pub pull_request: PullRequest,
    pub viewer: Option<String>,
    pub commits: Option<usize>,
    pub checks: Option<usize>,
    pub colors: Colors,
}

impl Heading {
    pub const TALL: u16 = 7;
    pub const NAMES: u16 = TABS;

    fn ink(color: Rgb) -> Style {
        Style::new().fg(Color::from(color))
    }

    fn muted(&self) -> Style {
        Self::ink(self.colors.tints.muted)
    }

    fn state(&self) -> (&'static str, &'static str, Rgb) {
        match self.pull_request.state {
            State::Open => (icon::OPEN, "Open", self.colors.tints.added_text),
            State::Draft => (icon::DRAFT, "Draft", self.colors.tints.muted),
            State::Merged => (icon::MERGED, "Merged", self.colors.merged),
            State::Closed => (icon::CLOSED, "Closed", self.colors.tints.removed_text),
        }
    }

    fn pill(&self) -> Vec<Span<'static>> {
        let (glyph, word, color) = self.state();
        let filled = Style::new()
            .bg(Color::from(color))
            .fg(Color::from(self.colors.tints.background))
            .add_modifier(Modifier::BOLD);

        vec![
            Span::styled(icon::CAP_LEFT, Self::ink(color)),
            Span::styled(format!(" {glyph} {word} "), filled),
            Span::styled(icon::CAP_RIGHT, Self::ink(color)),
        ]
    }

    fn title(&self) -> Vec<Span<'static>> {
        vec![
            Span::styled(
                self.pull_request.title.clone(),
                Style::new().add_modifier(Modifier::BOLD),
            ),
            Span::styled(format!("  #{}", self.pull_request.number), self.muted()),
        ]
    }

    fn tabs(&self, showing: Tab) -> tabs::Tabs {
        let standing = self.pull_request.standing.as_ref();
        let counted = |count: Option<usize>| {
            count.map_or_else(|| icon::COUNTING.to_owned(), |count| count.to_string())
        };
        let files = counted(standing.map(|standing| standing.changed_files));
        let tab = |glyph: &'static str, name: &str, count: String| {
            tabs::Tab::new(name).icon(glyph).count(count)
        };

        tabs::Tabs {
            tabs: vec![
                tab(icon::CONVERSATION, "Conversation", self.pull_request.comments.to_string()),
                tab(icon::COMMIT, "Commits", counted(self.commits)),
                tab(icon::CHECKS, "Checks", counted(self.checks)),
                tab(icon::CHANGES_REQUESTED, "Files changed", files),
            ],
            chosen: match showing {
                Tab::Conversation => 0,
                Tab::Commits => 1,
                Tab::Checks => 2,
                Tab::Files => 3,
            },
            inset: MARGIN - 1,
            styles: self.colors.tabs(),
        }
    }

    fn row(area: Rect) -> Rect {
        Rect {
            x: area.x + 1,
            y: area.y + TABS - 1,
            width: area.width.saturating_sub(2),
            height: area.height.saturating_sub(TABS - 1).min(tabs::Tabs::TALL),
        }
    }

    pub fn tabs_end(&self, area: Rect) -> u16 {
        let row = Self::row(area);
        let tabs = self.tabs(Tab::Files);
        let changed = u16::try_from(self.changed().width()).unwrap_or(u16::MAX);

        row.x.saturating_add(tabs.inset + tabs.width() + 1).saturating_add(changed)
    }

    pub fn tab_at(&self, area: Rect, column: u16, row: u16) -> Option<Tab> {
        match self.tabs(Tab::Conversation).at(Self::row(area), column, row) {
            Some(0) => Some(Tab::Conversation),
            Some(1) => Some(Tab::Commits),
            Some(2) => Some(Tab::Checks),
            Some(3) => Some(Tab::Files),
            _ => None,
        }
    }

    fn changed(&self) -> Line<'static> {
        let Some(standing) = &self.pull_request.standing else {
            return Line::default();
        };
        let (grown, shrunk) = shares(standing.added, standing.removed);
        let rest = usize::from(CHANGES).saturating_sub(grown + shrunk);
        let added = Self::ink(self.colors.tints.added_text);
        let removed = Self::ink(self.colors.tints.removed_text);

        Line::from(vec![
            Span::styled(format!("+{}", standing.added), added),
            Span::styled(format!(" −{} ", standing.removed), removed),
            Span::styled(icon::CHANGE.repeat(grown), added),
            Span::styled(icon::CHANGE.repeat(shrunk), removed),
            Span::styled(icon::CHANGE.repeat(rest), Self::ink(self.colors.tints.gutter)),
        ])
    }

    fn ground(&self, area: Rect, buffer: &mut Buffer) {
        let base = Style::new()
            .bg(Color::from(self.colors.tints.background))
            .fg(Color::from(self.colors.tints.foreground));
        buffer.set_style(area, base);
    }

    pub fn draw(&self, showing: Tab, area: Rect, buffer: &mut Buffer) {
        let area = Rect { height: area.height.min(Self::TALL), ..area };
        self.ground(area, buffer);
        let pull_request = &self.pull_request;
        let crumb = Line::from(vec![
            Span::styled(format!("{} ", icon::REPOSITORY), Self::ink(self.colors.accent)),
            Span::styled(format!("{}/", self.repository.owner), self.muted()),
            Span::styled(self.repository.name.clone(), Style::new().add_modifier(Modifier::BOLD)),
            Span::styled(format!("  ›  #{}", pull_request.number), self.muted()),
        ]);

        let mine = self.viewer.as_deref() == Some(pull_request.author.as_str());
        let doing = match (pull_request.state, mine) {
            (State::Merged, _) => "merged",
            (_, true) => "want to merge",
            (_, false) => "wants to merge",
        };
        let merging = match self.commits.unwrap_or(0) {
            0 => format!(" {doing} into "),
            1 => format!(" {doing} 1 commit into "),
            commits => format!(" {doing} {commits} commits into "),
        };
        let author = if mine { "you".to_owned() } else { pull_request.author.clone() };
        let mut about = self.pill();
        about.extend([
            Span::raw("  "),
            Span::raw(author),
            Span::styled(merging, self.muted()),
            Span::styled(pull_request.base.name.clone(), Self::ink(self.colors.accent)),
            Span::styled(" from ", self.muted()),
            Span::styled(pull_request.head.name.clone(), Self::ink(self.colors.accent)),
        ]);

        let width = area.width.saturating_sub(2 * MARGIN);
        for (row, line) in [(0, crumb), (2, Line::from(self.title())), (3, Line::from(about))] {
            if row < area.height {
                buffer.set_line(area.x + MARGIN, area.y + row, &line, width);
            }
        }
        let row = Self::row(area);
        let tabs = self.tabs(showing);
        tabs.render(row, buffer);
        let faint =
            self.colors.tints.background.blend(self.colors.tints.foreground, icon::COUNTING_FAINT);
        let tabbed = row.x.saturating_add(tabs.inset + tabs.width()).min(row.right());
        for x in row.x..tabbed {
            if row.height > 1 && icon::COUNTING.starts_with(buffer[(x, row.y + 1)].symbol()) {
                buffer[(x, row.y + 1)].set_style(Self::ink(faint));
            }
        }
        let after = tabs.inset + tabs.width() + 1;
        if row.height > 1 && after < row.width {
            buffer.set_line(row.x + after, row.y + 1, &self.changed(), row.width - after);
        }
    }
}
