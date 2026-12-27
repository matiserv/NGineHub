//! Klawisze G korzystają z tych samych banków, makr i obsługi zwalniania
//! przycisków co HID++. Stan urządzenia nie zawiera programu makra.
use super::{
    Frame, FrameStatus, Gadget, Input, Lamp, Light, Lit, Macro, Mode, Presses, Profile, Settings,
    next_connection,
};
use lifengine_core::VENDOR;
use lifengine_device::game_panel::{self, Board, Keys};
use ngine_core::{adapters::HardwareSnapshot, hid::lent};
use std::time::{Duration, Instant};

struct Panel {
    wire: Keys,
    gadget: Gadget,
    input: Option<(Input, Presses)>,
    failed: bool,
}
impl Lamp for Panel {
    fn gadget(&self) -> &Gadget {
        &self.gadget
    }
    fn show(&mut self, frame: Option<&Frame>) -> FrameStatus {
        let result = self.wire.show(frame.and_then(|f| f.zones.first().copied()));
        self.gadget.refuses_colors = result == FrameStatus::NotShown;
        result
    }
}

impl Panel {
    fn bind(&mut self, settings: &Settings, macros: &[Macro]) {
        let active = settings
            .get(&self.gadget.id)
            .filter(|s| s.managed && s.bindings().next().is_some());
        if self.wire.input(active.is_some()).is_err() {
            self.input = None;
            self.failed = true;
            return;
        }
        let Some(s) = active else {
            self.input = None;
            return;
        };
        let profile = Profile {
            bindings: s.bank(self.gadget.bank).clone(),
            ..Profile::default()
        };
        let (input, presses) = self.input.get_or_insert_with(|| {
            let input = Input::new();
            let presses = input.presses();
            (input, presses)
        });
        presses.send(0);
        input.set(profile, macros.to_vec());
    }
    fn listen(&mut self, settings: &Settings, macros: &[Macro], wait: i32) -> bool {
        if self.input.is_none() || self.failed {
            return false;
        }
        let event = self.wire.next_event(wait);
        match event {
            Ok(Some((bits, bank))) => {
                if let Some(bank) = bank
                    && self.gadget.bank != bank
                {
                    self.gadget.bank = bank;
                    self.bind(settings, macros);
                }
                if let Some((_, presses)) = &mut self.input {
                    presses.send(bits);
                }
            }
            Err(_) => {
                self.input = None;
                self.failed = true;
            }
            _ => (),
        }
        true
    }
}

#[derive(Default)]
pub(super) struct Panels(Vec<(Panel, Option<Light>)>);

impl Panels {
    pub fn scan(&mut self, mode: Mode, settings: &Settings, macros: &[Macro]) {
        let scan = HardwareSnapshot::default();
        let wanted: Vec<_> = scan
            .usb()
            .iter()
            .filter(|usb| usb.vid == VENDOR)
            .filter_map(|usb| Board::new(usb.pid, usb.id.clone()))
            .map(|b| {
                let g = b.gadget();
                (b, g)
            })
            .filter(|(_, g)| {
                (mode == Mode::Full || g.software_rgb()) && !lent::is_lent(&g.instance)
            })
            .collect();
        if wanted.is_empty() || game_panel::conflict() || ngine_core::openrgb::external_active() {
            self.0.clear();
            return;
        }
        self.0
            .retain(|(p, _)| !p.failed && wanted.iter().any(|(_, g)| g.id == p.gadget.id));
        for (board, mut gadget) in wanted {
            if self.gadgets().any(|g| g.id == gadget.id) {
                continue;
            }
            gadget.connection = next_connection();
            let light = Light::new(&gadget);
            let mut panel = Panel {
                gadget,
                wire: Keys::new(board),
                input: None,
                failed: false,
            };
            if mode == Mode::Full {
                panel.bind(settings, macros);
            }
            self.0.push((panel, light));
        }
    }
    pub fn change(&mut self, settings: &Settings, macros: &[Macro]) {
        for (p, _) in &mut self.0 {
            p.bind(settings, macros);
        }
    }
    pub fn listen(&mut self, settings: &Settings, macros: &[Macro], wait: Duration) -> bool {
        let mut waited = false;
        for (p, _) in &mut self.0 {
            waited |= p.listen(
                settings,
                macros,
                if waited { 0 } else { wait.as_millis() as i32 },
            );
        }
        waited
    }
    pub fn gadgets(&self) -> impl Iterator<Item = &Gadget> + Clone {
        self.0.iter().map(|(p, _)| &p.gadget)
    }
    pub fn next(&self, now: Instant) -> Option<Instant> {
        self.0
            .iter()
            .filter_map(|(_, l)| l.as_ref()?.next(now))
            .min()
    }
    pub fn draw<'a>(&'a mut self, lit: &mut Vec<Lit<'a>>, fresh: bool, revision: u64) {
        for (panel, light) in &mut self.0 {
            if let Some(light) = light {
                light.stale |= fresh || light.resumed(revision);
                lit.push((panel, light));
            }
        }
    }
}
