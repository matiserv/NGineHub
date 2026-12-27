//! Podgląd ostatniego udanego odczytu w tym uruchomieniu programu.
//! Szkic ma osobny slot w pamięci. Nigdy nie służy jako odczyt ani podstawa
//! zapisu. Nie przechowujemy uchwytów HID ani widoków.

use super::{Device, DeviceKind, Range, recovery::Proposal};
use crate::{DetectedDevice, Inventory};
use gpui::{App, BorrowAppContext};
use ngine_core::{
    device::{Profiles, Settings},
    fans::FanControl,
    i18n::{Language, language},
};
use std::{
    cell::{Cell, RefCell},
    collections::VecDeque,
    rc::Rc,
};

const CAPACITY: usize = 32;

#[derive(PartialEq, Eq)]
struct Key {
    integration: &'static str,
    kind: DeviceKind,
    instance: String,
    model: String,
    // Opcje na listach zawierają już przetłumaczone napisy.
    language: Language,
}

impl Key {
    fn identifies(&self, integration: &str, device: &DetectedDevice) -> bool {
        self.integration == integration
            && self.kind == device.kind
            && device
                .instance
                .as_ref()
                .map_or_else(|| device.name == self.model, |id| id == &self.instance)
    }
}

#[derive(Default)]
pub(super) struct Session {
    entries: VecDeque<(Key, Rc<Entry>)>,
    pub fan_control: Option<FanControl>,
}

impl gpui::Global for Session {}

impl Session {
    fn open(&mut self, key: Key) -> Rc<Entry> {
        if key.instance.trim().is_empty() {
            return Rc::default();
        }
        let entry = self
            .entries
            .iter()
            .position(|(old, _)| old == &key)
            .and_then(|index| self.entries.remove(index))
            .map(|(_, entry)| entry)
            .unwrap_or_default();
        self.entries.push_front((key, entry.clone()));
        self.entries.truncate(CAPACITY);
        entry
    }

    fn scanned(&mut self, inventory: &Inventory) {
        if inventory.scanned && !inventory.scanning {
            self.entries.retain(|(key, entry)| {
                if inventory
                    .reports
                    .iter()
                    .any(|report| key.identifies(report.entry.id, &report.device))
                {
                    return true;
                }
                // Invalidate in-flight reads. A detached draft still needs
                // a fresh connection, matching bank and explicit approval.
                entry.finish(entry.begin(), None);
                entry.proposal.borrow().is_some()
            });
        }
    }
}

pub(super) fn open(cx: &mut App, integration: &'static str, device: &Device) -> Rc<Entry> {
    if !cx.has_global::<Session>() {
        cx.set_global(Session::default());
        cx.observe_global::<Inventory>(|cx| {
            cx.update_global::<Session, _>(|session, cx| session.scanned(cx.global::<Inventory>()));
        })
        .detach();
    }
    let entry = cx.global_mut::<Session>().open(Key {
        integration,
        kind: device.kind,
        instance: device.instance.clone(),
        model: device.name.clone(),
        language: language(),
    });
    // Panel z samym podświetleniem może użyć wymiarów, ale nie odczytu
    // z wcześniejszego połączenia, którego teraz nie ma.
    if device.connection.is_none() {
        entry.finish(entry.begin(), None);
    }
    entry
}

#[derive(Clone, Copy)]
pub(super) enum Section {
    Topic(ngine_core::device::Topic),
    Editor(&'static str),
}

#[derive(Default)]
pub(super) struct Entry {
    last: RefCell<Option<Rc<Settings>>>,
    proposal: RefCell<Option<Proposal>>,
    request: Cell<u64>,
    width: Cell<Option<(Range, f32)>>,
    // The slot belongs to a physical device. Store the editor ID rather than
    // its position, which may change after a firmware or capability refresh.
    pub(super) section: Cell<Option<(Range, Section)>>,
}

impl Entry {
    pub fn remember(&self, proposal: Option<Proposal>) {
        self.proposal.replace(proposal);
    }

    pub fn proposal(&self) -> Option<Proposal> {
        self.proposal.borrow().clone()
    }

    pub fn current(&self, request: u64) -> bool {
        self.request.get() == request
    }

    pub fn preview(&self) -> Option<Rc<Settings>> {
        self.last.borrow().clone()
    }

    pub fn begin(&self) -> u64 {
        let next = self.request.get().wrapping_add(1);
        self.request.set(next);
        next
    }

    /// Odpowiedź może przyjść już po przejściu na inną stronę, a nawet po
    /// powrocie i drugim odczycie. Starszy wynik nie zastępuje nowszego.
    pub fn finish(&self, request: u64, confirmed: Option<Rc<Settings>>) {
        if request == self.request.get() {
            self.last.replace(confirmed);
        }
    }

    pub fn measure(&self, range: Range, width: f32) {
        if width > 0. {
            self.width.set(Some((range, width)));
        }
    }

    pub fn width(&self, range: Range) -> f32 {
        self.width
            .get()
            .filter(|(old, _)| *old == range)
            .map_or(0., |(_, width)| width)
    }

    fn profiles(&self) -> Option<Profiles> {
        self.preview()?
            .profiles
            .filter(|p| (1..=p.count).contains(&p.active))
    }
}

/// Ostatni odczyt dla zestawienia profili, bez ponownego otwierania urządzenia.
pub(crate) fn cached_profiles(
    cx: &App,
    integration: &str,
    device: &DetectedDevice,
) -> Option<Profiles> {
    device.instance.as_ref()?;
    let (_, entry) = cx
        .try_global::<Session>()?
        .entries
        .iter()
        .find(|(key, _)| key.identifies(integration, device) && key.language == language())?;
    entry.profiles()
}

#[cfg(test)]
mod tests {
    use super::*;
    use ngine_core::device::{Input, Origin, Setting, Storage, Topic, Unit, Value};

    fn mouse() -> Key {
        Key {
            integration: "test",
            kind: DeviceKind::Mouse,
            instance: "usb-a".into(),
            model: "Wireless".into(),
            language: Language::Pl,
        }
    }

    fn reading(dpi: u32) -> Rc<Settings> {
        Rc::new(Settings::new(Storage::Device, Origin::Device).with(
            Setting::DpiStage(1),
            Input::range(dpi, 100..=8000, 100, Unit::Dpi),
        ))
    }

    #[test]
    fn mouse_reopens_on_sensitivity_with_last_reading_but_never_the_draft() {
        let mut session = Session::default();
        let entry = session.open(mouse());
        let confirmed = reading(800);
        entry.finish(entry.begin(), Some(confirmed.clone()));
        entry.measure(Range::All, 930.);
        let mut edited = (*confirmed).clone();
        assert!(edited.set(Setting::DpiStage(1), Value::Number(1200)));
        let reopened = session.open(mouse());
        assert_eq!(reopened.width(Range::All), 930.);
        assert_eq!(reopened.width(Range::Only(Topic::Equaliser)), 0.);
        let preview = reopened.preview().unwrap();
        assert_eq!(preview.topics()[0].0, Topic::Sensitivity);
        assert_eq!(preview.number(Setting::DpiStage(1)), Some(800));
        reopened.finish(reopened.begin(), Some(Rc::new(edited)));
        assert_eq!(session.open(mouse()).preview(), Some(reading(1200)));
    }

    #[test]
    fn identity_and_language_are_not_shared_and_unplug_clears_the_preview() {
        let mut session = Session::default();
        let first = session.open(mouse());
        first.finish(first.begin(), Some(reading(800)));
        for key in [
            Key {
                integration: "other",
                ..mouse()
            },
            Key {
                kind: DeviceKind::Keyboard,
                ..mouse()
            },
            Key {
                instance: "usb-b".into(),
                ..mouse()
            },
            Key {
                model: "Other".into(),
                ..mouse()
            },
            Key {
                language: Language::En,
                ..mouse()
            },
        ] {
            assert!(session.open(key).preview().is_none());
        }
        session.scanned(&Inventory {
            scanned: true,
            scanning: true,
            ..Inventory::default()
        });
        assert_eq!(session.open(mouse()).preview(), Some(reading(800)));
        session.scanned(&Inventory {
            scanned: true,
            ..Inventory::default()
        });
        assert!(session.open(mouse()).preview().is_none());
    }

    #[test]
    fn older_response_cannot_replace_a_save_or_resurrect_a_failed_snapshot() {
        let entry = Entry::default();
        let old = entry.begin();
        let new = entry.begin();
        entry.finish(new, Some(reading(1600)));
        entry.finish(old, Some(reading(800)));
        assert_eq!(entry.preview(), Some(reading(1600)));
        entry.finish(entry.begin(), None);
        entry.finish(old, Some(reading(800)));
        assert!(entry.preview().is_none());
    }

    #[test]
    fn detached_draft_is_not_a_preview_and_only_returns_to_its_original_device() {
        let mut session = Session::default();
        let entry = session.open(mouse());
        entry.finish(entry.begin(), Some(reading(800)));
        entry.remember(Some(Proposal {
            before: reading(800),
            edited: reading(1200),
        }));
        let old = entry.begin();
        session.scanned(&Inventory {
            scanned: true,
            ..Inventory::default()
        });
        entry.finish(old, Some(reading(800)));
        assert!(!entry.current(old));
        let twin = session.open(Key {
            instance: "usb-b".into(),
            ..mouse()
        });
        assert!(twin.proposal().is_none());
        let different = session.open(Key {
            model: "different".into(),
            ..mouse()
        });
        assert!(different.proposal().is_none());
        let reopened = session.open(mouse());
        assert!(reopened.preview().is_none());
        assert_eq!(reopened.proposal().unwrap().edited, reading(1200));
        let absent = || Key {
            instance: String::new(),
            ..mouse()
        };
        session.open(absent()).remember(reopened.proposal());
        assert!(session.open(absent()).proposal().is_none());
    }

    #[test]
    fn invalid_or_unknown_onboard_profile_is_not_reported() {
        let entry = Entry::default();
        for (active, count, valid) in [(0, 0, false), (0, 3, false), (4, 3, false), (2, 3, true)] {
            let mut stored = reading(800);
            Rc::make_mut(&mut stored).profiles = Some(Profiles { active, count });
            entry.finish(entry.begin(), Some(stored));
            assert_eq!(entry.profiles().is_some(), valid);
        }
    }

    #[test]
    fn cache_is_bounded_and_ignores_devices_without_instance_ids() {
        let mut session = Session::default();
        session.open(Key {
            instance: " ".into(),
            ..mouse()
        });
        assert!(session.entries.is_empty());
        for n in 0..=CAPACITY {
            session.open(Key {
                instance: n.to_string(),
                ..mouse()
            });
        }
        assert_eq!(session.entries.len(), CAPACITY);
        assert_eq!(session.entries.back().unwrap().0.instance, "1");
    }
}
