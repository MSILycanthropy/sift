//! What Glean is asking GitHub for, filter by filter, so that no filter is asked for twice at once.

use std::collections::HashMap;

use crate::github::{Cursor, Page};
use crate::model::Filter;

/// One page to ask GitHub for: a filter's first rows, or the rows after the
/// ones it has.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct Request {
    pub filter: Filter,
    pub rows: usize,
    pub after: Option<Cursor>,
}

/// Where one filter stands with GitHub: whether a page of it is on its way,
/// where its next page starts, and how many rows to reload once the page on
/// its way has landed.
#[derive(Clone, Debug, Default, PartialEq, Eq, Hash)]
struct Asked {
    flying: bool,
    next: Option<Cursor>,
    reload: Option<usize>,
}

/// Every filter's dealings with GitHub. Each method that returns a request
/// has marked it as on its way, and the caller sends it.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Requests {
    filters: HashMap<Filter, Asked>,
}

impl Requests {
    pub fn refresh(&mut self, filter: Filter, listed: usize) -> Option<Request> {
        let asked = self.filters.entry(filter).or_default();
        if asked.flying {
            return None;
        }
        asked.flying = true;

        Some(Request { filter, rows: listed.clamp(Page::ROWS, Page::MOST), after: None })
    }

    pub fn reload(&mut self, filter: Filter, listed: usize) -> Option<Request> {
        let request = self.refresh(filter, listed);
        if request.is_none() {
            self.filters.entry(filter).or_default().reload = Some(listed);
        }

        request
    }

    pub fn more(&mut self, filter: Filter) -> Option<Request> {
        let asked = self.filters.entry(filter).or_default();
        if asked.flying {
            return None;
        }
        let after = asked.next.clone()?;
        asked.flying = true;

        Some(Request { filter, rows: Page::ROWS, after: Some(after) })
    }

    pub fn listed(&mut self, filter: Filter, next: Option<Cursor>) {
        self.filters.entry(filter).or_default().next = next;
    }

    pub fn landed(&mut self, filter: Filter) -> Option<Request> {
        let asked = self.filters.entry(filter).or_default();
        asked.flying = false;
        let listed = asked.reload.take()?;

        self.refresh(filter, listed)
    }
}
