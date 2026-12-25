//! Historia przechowuje adresy stron, nie działające panele ani uchwyty HID.
use crate::DeviceKind;
use gpui::NavigationDirection;

const LIMIT: usize = 64;

#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct Page {
    pub id: &'static str,
    pub device: Option<DeviceKind>,
    pub instance: Option<String>,
    /// Parametr przekazany przy uruchomieniu programu samodzielnego.
    pub launch_tab: Option<String>,
    /// Wewnętrzna zakładka panelu. Etykieta sprzed tłumaczenia, nie indeks.
    pub section: Option<&'static str>,
    pub editor: bool,
}

impl Page {
    pub fn new(id: &'static str, device: Option<DeviceKind>, instance: Option<String>) -> Self {
        Self {
            id,
            device,
            instance,
            launch_tab: None,
            section: None,
            editor: false,
        }
    }

    pub fn same_panel(&self, other: &Self) -> bool {
        self.id == other.id && self.device == other.device && self.instance == other.instance
    }
}

pub(super) struct History {
    pages: Vec<Page>,
    index: usize,
}

impl History {
    pub fn new(first: Page) -> Self {
        Self {
            pages: vec![first],
            index: 0,
        }
    }

    pub fn current(&self) -> &Page {
        &self.pages[self.index]
    }

    pub fn visit(&mut self, page: Page) {
        if self.current() == &page {
            return;
        }
        self.pages.truncate(self.index + 1);
        self.pages.push(page);
        if self.pages.len() > LIMIT {
            self.pages.remove(0);
            // Edytor musi mieć stronę, na którą może bezpiecznie wrócić.
            if self.pages[0].editor {
                self.pages.remove(0);
            }
        }
        self.index = self.pages.len() - 1;
    }

    pub fn section(&mut self, previous: &'static str, next: &'static str) {
        if previous == next || self.current().editor {
            return;
        }
        self.pages[self.index].section = Some(previous);
        self.visit(Page {
            section: Some(next),
            ..self.current().clone()
        });
    }

    pub fn can_step(&self, direction: NavigationDirection) -> bool {
        match direction {
            NavigationDirection::Back => self.index > 0,
            NavigationDirection::Forward => self.index + 1 < self.pages.len(),
        }
    }

    pub fn step(&mut self, direction: NavigationDirection) {
        if self.can_step(direction) {
            match direction {
                NavigationDirection::Back => self.index -= 1,
                NavigationDirection::Forward => self.index += 1,
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use NavigationDirection::{Back, Forward};

    fn mouse(id: &str) -> Page {
        Page::new("hyperngine", Some(DeviceKind::Mouse), Some(id.to_owned()))
    }

    #[test]
    fn back_restores_exact_usb_target_and_a_new_branch_replaces_future() {
        let mut history = History::new(mouse("one"));
        history.visit(mouse("two"));
        history.step(Back);
        assert_eq!(history.current(), &mouse("one"));
        history.visit(mouse("one"));
        assert!(history.can_step(Forward));
        history.step(Forward);
        assert_eq!(history.current(), &mouse("two"));
        history.step(Back);
        history.visit(Page::new("hub-rgb", None, None));
        assert!(!history.can_step(Forward));
        history.step(Back);
        assert!(!history.can_step(Back));
    }

    #[test]
    fn editor_returns_to_its_original_panel_and_section() {
        let mut history = History::new(mouse("one"));
        history.section("Mysz", "Program");
        let base = history.current().clone();
        history.visit(Page {
            editor: true,
            ..base.clone()
        });
        history.step(Back);
        assert_eq!(history.current(), &base);
        history.step(Back);
        assert_eq!(history.current().section, Some("Mysz"));
        history.step(Forward);
        history.step(Forward);
        assert!(history.current().editor);
        assert_eq!(history.current().section, Some("Program"));
        assert_eq!(history.current().instance.as_deref(), Some("one"));
    }

    #[test]
    fn long_sessions_keep_a_bounded_history_with_an_exit_from_the_editor() {
        let mut history = History::new(mouse("one"));
        for id in 0..LIMIT {
            history.visit(Page {
                editor: true,
                ..history.current().clone()
            });
            history.visit(mouse(&id.to_string()));
        }
        assert!(history.pages.len() <= LIMIT);
        while history.can_step(Back) {
            history.step(Back);
        }
        assert!(!history.current().editor);
    }
}
