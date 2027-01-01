//! Historia przechowuje adresy stron, nie działające panele ani uchwyty HID.
use crate::DeviceKind;
use gpui::NavigationDirection;

const LIMIT: usize = 64;

#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct Page {
    pub id: &'static str,
    pub device: Option<DeviceKind>,
    pub instance: Option<String>,
    /// Discovery may resolve an initially empty route, never an explicit chooser.
    pub choosing: bool,
    pub provider: Option<&'static str>,
    /// Device-based Studio links use stable identities. Slot indices belong
    /// to a single profile and must never be restored from navigation history.
    pub rgb: Option<crate::studio::Target>,
    /// Parametr przekazany przy uruchomieniu programu samodzielnego.
    pub launch_tab: Option<String>,
    /// Wewnętrzna zakładka panelu. Etykieta sprzed tłumaczenia, nie indeks.
    pub section: Option<&'static str>,
}

impl Page {
    pub fn new(id: &'static str, device: Option<DeviceKind>, instance: Option<String>) -> Self {
        Self {
            id,
            device,
            instance,
            choosing: false,
            provider: None,
            rgb: None,
            launch_tab: None,
            section: None,
        }
    }

    pub fn same_panel(&self, other: &Self) -> bool {
        self.id == other.id
            && self.device == other.device
            && self.instance == other.instance
            && self.choosing == other.choosing
            && self.provider == other.provider
            && self.rgb == other.rgb
    }

    /// Tylko pusty wybór kategorii czeka na pierwsze urządzenie. Odpięcie
    /// wybranego egzemplarza nie może przenieść jego ustawień na drugi.
    pub fn waiting_for(&self) -> Option<DeviceKind> {
        self.device.filter(|_| {
            self.id == super::HUB
                && self.instance.is_none()
                && !self.choosing
                && self.provider.is_none()
        })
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

    pub fn require_choice(&mut self) {
        if self.current().waiting_for().is_some() {
            self.pages[self.index].choosing = true;
        }
    }

    pub fn resolve_device(&mut self, provider: &'static str, instance: Option<String>) {
        if self.current().waiting_for().is_none() {
            return;
        }
        let page = &mut self.pages[self.index];
        page.id = provider;
        page.instance = instance;
    }

    /// Urządzenie przełączone na odbiornik albo kabel ma nowy klucz USB. Zmieniają
    /// go wszystkie strony, żeby „wstecz” też trafiało na to samo urządzenie.
    pub fn move_device(&mut self, provider: &str, before: &str, now: &str) {
        for page in &mut self.pages {
            if page.id == provider && page.instance.as_deref() == Some(before) {
                page.instance = Some(now.to_owned());
            }
        }
    }

    pub fn visit(&mut self, page: Page) {
        if self.current() == &page {
            return;
        }
        self.pages.truncate(self.index + 1);
        self.pages.push(page);
        if self.pages.len() > LIMIT {
            self.pages.remove(0);
        }
        self.index = self.pages.len() - 1;
    }

    pub fn section(&mut self, previous: &'static str, next: &'static str) {
        if previous == next {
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
    fn hotplug_only_resolves_the_open_category_without_adding_a_history_step() {
        let home = Page::new(super::super::HUB, None, None);
        let mut history = History::new(home.clone());
        history.resolve_device("hyperngine", Some("one".into()));
        assert_eq!(history.current(), &home);
        let waiting = Page::new(super::super::HUB, Some(DeviceKind::Mouse), None);
        history.visit(waiting.clone());
        history.visit(Page::new(super::super::RGB, None, None));
        assert_eq!(history.current().waiting_for(), None);
        history.step(Back);
        assert_eq!(history.current().waiting_for(), Some(DeviceKind::Mouse));
        history.resolve_device("hyperngine", Some("one".into()));
        history.resolve_device("hyperngine", Some("two".into()));
        assert_eq!(history.current(), &mouse("one"));
        history.step(Back);
        assert_eq!(history.current(), &home);
        history.step(Forward);
        assert_eq!(history.current(), &mouse("one"));
        history.step(Forward);
        assert_eq!(history.current().id, super::super::RGB);
        assert_eq!(history.current().instance, None);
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
        history.visit(Page::new(super::super::RGB, None, None));
        history.step(Back);
        assert_eq!(history.current(), &base);
        history.step(Back);
        assert_eq!(history.current().section, Some("Mysz"));
        history.step(Forward);
        history.step(Forward);
        assert_eq!(history.current().id, super::super::RGB);
        history.step(Back);
        assert_eq!(history.current().section, Some("Program"));
        assert_eq!(history.current().instance.as_deref(), Some("one"));
    }

    #[test]
    fn studio_links_keep_the_same_device_and_do_not_select_a_sidebar_device() {
        let link = |provider, instance: &str| {
            let mut page = Page::new(super::super::RGB, None, None);
            page.rgb = Some(crate::studio::Target {
                provider,
                part: DeviceKind::Mouse.art(),
                instance: instance.into(),
            });
            page
        };
        let card = mouse("one");
        let mut history = History::new(card.clone());
        let focus = link("test", "one");
        assert!(!focus.same_panel(&link("test", "two")));
        assert!(!focus.same_panel(&link("different", "one")));
        history.visit(focus.clone());
        history.step(Back);
        assert_eq!(history.current(), &card);
        history.step(Forward);
        assert_eq!(history.current(), &focus);
        assert!(history.current().device.is_none());
    }

    #[test]
    fn equaliser_history_distinguishes_providers_using_the_same_instance_id() {
        let sound = |id| {
            let mut page = Page::new(
                super::super::sound::PAGE,
                Some(DeviceKind::Headset),
                Some("usb".into()),
            );
            page.provider = Some(id);
            page
        };
        let first = sound("left");
        let second = sound("right");
        assert!(!first.same_panel(&second));
        assert!(first.waiting_for().is_none());
        let mut history = History::new(first.clone());
        history.visit(second.clone());
        history.step(Back);
        assert_eq!(history.current(), &first);
        history.step(Forward);
        assert_eq!(history.current(), &second);
    }

    #[test]
    fn long_sessions_keep_a_bounded_history_across_rgb_visits() {
        let mut history = History::new(mouse("one"));
        for id in 0..LIMIT {
            history.visit(Page::new(super::super::RGB, None, None));
            history.visit(mouse(&id.to_string()));
        }
        assert!(history.pages.len() <= LIMIT);
        while history.can_step(Back) {
            history.step(Back);
        }
        assert!(history.can_step(Forward));
    }
    #[test]
    fn chooser_never_resolves_by_unplugging_a_twin() {
        let mouse = Page::new(super::super::HUB, Some(DeviceKind::Mouse), None);
        let mut history = History::new(mouse);
        history.require_choice();
        history.resolve_device("provider", Some("remaining".into()));
        assert!(history.current().choosing);
        assert!(history.current().instance.is_none());
        assert_eq!(history.current().waiting_for(), None);
    }
}
