//! The active page lives in the original flat layout. Inactive pages are
//! stored in display order with the active slot omitted. Switching pages only
//! moves vector headers, and rendering borrows exactly one canvas.
use super::{Kind, Layout, Widget};
use serde::{Deserialize, Serialize};

pub const MAX_PAGES: usize = 16;

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Page {
    pub name: String,
    pub background: [u8; 3],
    pub widgets: Vec<Widget>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct PageRef<'a> {
    pub name: &'a str,
    pub background: [u8; 3],
    pub widgets: &'a [Widget],
}

fn valid_name(name: &str) -> bool {
    name.chars().count() <= 64 && !name.chars().any(char::is_control)
}

impl PageRef<'_> {
    pub(super) fn valid(self) -> bool {
        valid_name(self.name)
            && self.widgets.len() <= 64
            && self
                .widgets
                .iter()
                .filter(|w| w.kind == Kind::Media)
                .count()
                <= 4
            && self.widgets.iter().all(|w| {
                w.x < 1000
                    && w.y < 1000
                    && (1..=1000).contains(&w.width)
                    && (1..=1000).contains(&w.height)
                    && w.text.len() <= 4096
                    && !w.text.contains('\0')
            })
    }
}

impl Layout {
    pub fn page_count(&self) -> usize {
        self.other_pages.len() + 1
    }

    fn valid_index(&self, index: usize) -> bool {
        self.page_count() <= MAX_PAGES
            && self.active_page < self.page_count()
            && index < self.page_count()
    }

    pub(super) fn valid_display(&self) -> bool {
        self.brightness <= 100 && matches!(self.rotation, 0 | 90 | 180 | 270)
    }

    pub fn valid(&self) -> bool {
        self.valid_display()
            && (0..self.page_count()).all(|i| self.page(i).is_some_and(PageRef::valid))
    }

    /// Settings backups retain local references, not copies of videos.
    /// Check every page before replacing a working layout.
    pub fn media_available(&self) -> bool {
        (0..self.page_count()).all(|i| {
            self.page(i).is_some_and(|p| {
                p.widgets.iter().filter(|w| w.kind == Kind::Media).all(|w| {
                    let path = std::path::Path::new(&w.text);
                    super::media::local_path(path) && path.is_file()
                })
            })
        })
    }

    pub fn page(&self, index: usize) -> Option<PageRef<'_>> {
        if !self.valid_index(index) {
            return None;
        }
        if index == self.active_page {
            return Some(PageRef {
                name: &self.page_name,
                background: self.background,
                widgets: &self.widgets,
            });
        }
        let page = self
            .other_pages
            .get(index - usize::from(index > self.active_page))?;
        Some(PageRef {
            name: &page.name,
            background: page.background,
            widgets: &page.widgets,
        })
    }

    /// The render thread never needs copies of the other pages.
    pub fn preview(&self) -> Self {
        Self {
            enabled: self.enabled,
            brightness: self.brightness,
            rotation: self.rotation,
            background: self.background,
            widgets: self.widgets.clone(),
            page_name: self.page_name.clone(),
            active_page: 0,
            other_pages: Vec::new(),
            burn_in_shift: self.burn_in_shift,
            blank_after: self.blank_after,
            notifications: self.notifications,
            app_content: self.app_content,
        }
    }

    fn replace(&mut self, page: Page) -> Page {
        Page {
            name: std::mem::replace(&mut self.page_name, page.name),
            background: std::mem::replace(&mut self.background, page.background),
            widgets: std::mem::replace(&mut self.widgets, page.widgets),
        }
    }

    pub fn select_page(&mut self, index: usize) -> bool {
        if !self.valid_index(index) {
            return false;
        }
        if index != self.active_page {
            let at = index - usize::from(index > self.active_page);
            let page = self.other_pages.remove(at);
            let previous = self.replace(page);
            let old = self.active_page - usize::from(index < self.active_page);
            self.other_pages.insert(old, previous);
            self.active_page = index;
        }
        true
    }

    fn insert_page(&mut self, page: Page, index: usize) {
        let previous = self.replace(page);
        self.other_pages.insert(self.active_page, previous);
        self.active_page = index;
    }

    /// Append a blank page without changing device-wide settings.
    pub fn add_page(&mut self, name: String) -> bool {
        if self.page_count() >= MAX_PAGES
            || !self.valid_index(self.active_page)
            || !valid_name(&name)
        {
            return false;
        }
        self.insert_page(
            Page {
                name,
                ..Page::default()
            },
            self.page_count(),
        );
        true
    }

    /// Place the independent copy immediately after the source.
    pub fn duplicate_page(&mut self, name: String) -> bool {
        if self.page_count() >= MAX_PAGES
            || !self.valid_index(self.active_page)
            || !valid_name(&name)
        {
            return false;
        }
        let copy = Page {
            name,
            background: self.background,
            widgets: self.widgets.clone(),
        };
        self.insert_page(copy, self.active_page + 1);
        true
    }

    pub fn move_page(&mut self, to: usize) -> bool {
        if !self.valid_index(to) {
            return false;
        }
        self.active_page = to;
        true
    }

    pub fn remove_page(&mut self) -> bool {
        if self.other_pages.is_empty() || !self.valid_index(self.active_page) {
            return false;
        }
        self.active_page = self.active_page.min(self.other_pages.len() - 1);
        let next = self.other_pages.remove(self.active_page);
        self.replace(next);
        true
    }
}
