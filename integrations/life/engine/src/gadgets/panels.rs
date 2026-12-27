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
    applied: Option<(Profile, Vec<Macro>)>,
}
impl Lamp for Panel {
    fn gadget(&self) -> &Gadget {
        &self.gadget
    }
    fn show(&mut self, frame: Option<&Frame>) -> FrameStatus {
        let result = self.wire.show(frame.and_then(|f| f.zones.first().copied()));
        self.gadget.refuses_colors = result == FrameStatus::NotShown;
        self.failed |= self.gadget.refuses_colors;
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
            self.applied = None;
            self.input = None;
            return;
        };
        let profile = Profile {
            bindings: s.bank(self.gadget.bank).clone(),
            ..Profile::default()
        };
        if self
            .applied
            .as_ref()
            .is_some_and(|(previous, programs)| *previous == profile && programs == macros)
            && self.input.is_some()
        {
            return;
        }
        self.applied = Some((profile.clone(), macros.to_vec()));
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
pub(super) struct Panels(
    Vec<(Panel, Option<Light>)>,
    std::collections::BTreeMap<String, (Instant, u8)>,
);

fn retry_delay(failures: u8) -> Duration {
    Duration::from_secs((2u64 << failures.min(6)).min(120))
}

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
                (mode == Mode::Full || g.software_rgb())
                    && !lent::is_leaving(&g.instance)
                    && !lent::is_lent(&g.instance)
            })
            .collect();
        if wanted.is_empty() || game_panel::conflict() || ngine_core::openrgb::external_active() {
            self.0.clear();
            self.1.clear();
            return;
        }
        let now = Instant::now();
        self.1
            .retain(|id, _| wanted.iter().any(|(_, g)| g.id == *id));
        self.0.retain(|(p, _)| {
            let same = wanted
                .iter()
                .any(|(b, g)| g.id == p.gadget.id && p.wire.same_device(b));
            if same && p.failed {
                let failed = self.1.entry(p.gadget.id.clone()).or_insert((now, 0));
                failed.0 = now + retry_delay(failed.1);
                failed.1 = failed.1.saturating_add(1);
            } else if same {
                self.1.remove(&p.gadget.id);
            }
            same && !p.failed
        });
        let mut scan = None;
        for (board, mut gadget) in wanted {
            if self.gadgets().any(|g| g.id == gadget.id)
                || self
                    .1
                    .get(&gadget.id)
                    .is_some_and(|(retry, _)| now < *retry)
            {
                continue;
            }
            let interfaces = scan.get_or_insert_with(|| {
                std::sync::Arc::<[ngine_core::hid::Interface]>::from(ngine_core::hid::survey())
            });
            gadget.connection = next_connection();
            let light = Light::new(&gadget);
            let mut panel = Panel {
                gadget,
                wire: Keys::from_scan(board, interfaces.clone()),
                applied: None,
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
        self.0
            .retain(|(p, _)| !lent::is_leaving(&p.gadget.instance));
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
                let refresh = light.resumed(revision) || fresh;
                if refresh {
                    panel.wire.resume_lights();
                }
                light.stale |= refresh;
                lit.push((panel, light));
            }
        }
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn unavailable_panels_retry_less_frequently() {
        assert_eq!(
            [0, 1, 2, 3, 7, 255].map(|n| super::retry_delay(n).as_secs()),
            [2, 4, 8, 16, 120, 120]
        );
    }
}
