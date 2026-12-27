//! Ustawienia myszy we wspólnym panelu i ich zapis w pamięci myszy.
//!
//! Myszy SteelSeries nie podają swoich ustawień. Silnik pamięta więc to,
//! co w nich zapisał, w tym samym profilu, z którego korzystają gry.

use std::sync::Arc;
use std::time::Duration;

use ngine_core::device::{
    self, Choice, Error, Input, MouseButton as Place, Origin, Setting, Settings, Storage, Unit,
    Value,
};
use ngine_core::t;

use super::{Buttons, Profile, Span, data};
use crate::config::{Mouse, MouseButton};
use crate::controls::RATES;
use crate::packet::Packet;
use crate::settings::{self, Adjustable, Port, Reading, Values, Wire};

const PATIENCE: Duration = Duration::from_millis(200);
/// Wartości pokazywane, dopóki użytkownik niczego nie wybrał.
const SLEEP: u32 = 5;
const DIM: u32 = 30;

pub fn adjustable(pid: u16) -> Option<(Port, &'static dyn Adjustable)> {
    let profile = super::find(pid)?;
    let port = Port {
        interface: profile.interface,
        page: 0xffc0,
    };
    Some((port, profile))
}

/// Czułości rozłożone nierówno są listą, reszta suwakiem.
fn dpi_name(dpi: u16) -> &'static str {
    match dpi {
        250 => "250 DPI",
        400 => "400 DPI",
        500 => "500 DPI",
        800 => "800 DPI",
        1000 => "1000 DPI",
        1200 => "1200 DPI",
        1250 => "1250 DPI",
        1500 => "1500 DPI",
        1600 => "1600 DPI",
        1750 => "1750 DPI",
        2000 => "2000 DPI",
        2400 => "2400 DPI",
        3200 => "3200 DPI",
        4000 => "4000 DPI",
        _ => "?",
    }
}

/// Działanie przycisku jako jedna liczba: rodzaj i kod.
fn action(button: MouseButton) -> u32 {
    let [kind, code] = match button {
        MouseButton::Disabled => [0, 0],
        MouseButton::Button(number) => [1, number],
        MouseButton::Dpi => [2, 0],
        MouseButton::ScrollUp => [3, 1],
        MouseButton::ScrollDown => [3, 2],
        MouseButton::Key(code) => [4, code],
        MouseButton::Media(code) => [5, code],
    };
    u16::from_be_bytes([kind, code]) as u32
}

fn button(action: u32) -> Option<MouseButton> {
    let [kind, code] = u16::try_from(action).ok()?.to_be_bytes();
    Some(match (kind, code) {
        (0, 0) => MouseButton::Disabled,
        (1, number) => MouseButton::Button(number),
        (2, 0) => MouseButton::Dpi,
        (3, 1) => MouseButton::ScrollUp,
        (3, 2) => MouseButton::ScrollDown,
        (4, code) => MouseButton::Key(code),
        (5, code) => MouseButton::Media(code),
        _ => return None,
    })
}

pub(crate) fn is_dpi(setting: &Setting) -> bool {
    matches!(setting, Setting::DpiStage(_) | Setting::DpiStageCount)
}

fn is_button(setting: &Setting) -> bool {
    matches!(setting, Setting::Button(_))
}

const TILT_LEFT: u8 = 51;
const TILT_RIGHT: u8 = 52;

impl Buttons {
    /// Przyciski pod nazwami wspólnymi dla wszystkich marek.
    fn places(&self) -> Vec<Place> {
        let mut places = Vec::new();
        for (index, factory) in self.defaults().into_iter().enumerate() {
            let place = match factory {
                MouseButton::Button(1) => Place::Left,
                MouseButton::Button(2) => Place::Right,
                MouseButton::Button(3) => Place::Middle,
                MouseButton::Button(4) => Place::Back,
                MouseButton::Button(5) => Place::Forward,
                MouseButton::Button(TILT_LEFT) => Place::TiltLeft,
                MouseButton::Button(TILT_RIGHT) => Place::TiltRight,
                MouseButton::Dpi => Place::Dpi,
                _ => Place::Extra(self.number(index)),
            };
            places.push(place);
        }
        places
    }

    /// Numer z obudowy, taki jak w opisie producenta.
    fn number(&self, index: usize) -> u8 {
        let name = self.list[index].0.trim_start_matches("Button");
        name.parse().unwrap_or(index as u8 + 1)
    }

    fn actions(&self) -> Arc<[Choice]> {
        let mut list = vec![
            (MouseButton::Disabled, t!("device.key.disabled")),
            (MouseButton::Button(1), t!("device.key.left_click")),
            (MouseButton::Button(2), t!("device.key.right_click")),
            (MouseButton::Button(3), t!("device.key.middle_click")),
            (MouseButton::Button(4), t!("device.mouse.back")),
            (MouseButton::Button(5), t!("device.mouse.forward")),
            (MouseButton::Dpi, t!("device.mouse.next_dpi")),
        ];
        if self.wheel {
            list.extend([
                (MouseButton::ScrollUp, t!("device.mouse.wheel_up")),
                (MouseButton::ScrollDown, t!("device.mouse.wheel_down")),
            ]);
        }
        // Dodatkowe funkcje pokazujemy tylko w myszach, które mają je fabrycznie.
        let factory = self.defaults();
        let special = [
            (MouseButton::Button(6), t!("steel.mouse.button_6")),
            (MouseButton::Button(7), t!("steel.mouse.button_7")),
            (MouseButton::Button(8), t!("steel.mouse.button_8")),
            (MouseButton::Button(TILT_LEFT), t!("device.mouse.tilt_left")),
            (
                MouseButton::Button(TILT_RIGHT),
                t!("device.mouse.tilt_right"),
            ),
        ];
        list.extend(special.into_iter().filter(|(own, _)| factory.contains(own)));
        list.extend([
            (MouseButton::Media(0xe9), t!("device.key.volume_up")),
            (MouseButton::Media(0xea), t!("device.key.volume_down")),
            (MouseButton::Media(0xe2), t!("device.key.mute")),
            (MouseButton::Media(0xcd), t!("device.key.play")),
            (MouseButton::Media(0xb5), t!("device.key.next")),
            (MouseButton::Media(0xb6), t!("device.key.previous")),
        ]);
        let keys = (0x04..=0x73).chain(0xe0..=0xe7);
        let named = keys.map(|code| (MouseButton::Key(code), device::key_name(code)));
        list.extend(named.filter(|(_, name)| *name != "?"));
        let list: Vec<_> = list
            .iter()
            .map(|(own, name)| (action(*own), *name))
            .collect();
        Choice::list(&list)
    }
}

impl Profile {
    /// Ustawienia z pliku programu pod wspólnymi nazwami.
    pub fn values(&self, mouse: &Mouse) -> Values {
        let mut values = Values::default();
        let mut number = |setting, value: u32| values.set(setting, Value::Number(value));
        let levels = mouse.dpi.iter().take(self.levels());
        number(Setting::DpiStageCount, levels.len() as u32);
        for (n, dpi) in levels.enumerate() {
            number(Setting::DpiStage(n as u8 + 1), *dpi as u32);
        }
        number(Setting::PollingRate, mouse.hz as u32);
        if let Some(minutes) = mouse.sleep {
            number(Setting::SleepTime, minutes as u32);
        }
        if let Some(seconds) = mouse.dim {
            number(Setting::LightingTimeout, seconds as u32);
        }
        let places = self.buttons.iter().flat_map(Buttons::places);
        for (place, own) in places.zip(&mouse.buttons) {
            number(Setting::Button(place), action(*own));
        }
        values
    }

    /// Które z `values` na pewno są w myszy: zapisane przez program albo
    /// wysyłane jej po każdym podłączeniu.
    pub fn stored(&self, mouse: &Mouse) -> Vec<Setting> {
        let known = |own: &Setting| {
            mouse.needs_reminding()
                || mouse.stored.contains(own)
                || (mouse.dpi_saved && is_dpi(own))
        };
        let all = self.values(mouse);
        all.iter().map(|(own, _)| own).filter(known).collect()
    }

    /// Przenosi wartości do profilu. Brakujące zostają bez zmian.
    pub fn store(&self, values: &Values, mouse: &mut Mouse) {
        let number = |setting| values.number(setting);
        let short = |setting| number(setting).map(|value| value as u16);
        if let Some(count) = number(Setting::DpiStageCount) {
            let last = mouse.dpi.last().copied().unwrap_or(800);
            mouse
                .dpi
                .resize((count as usize).clamp(1, self.levels()), last);
        }
        for (n, dpi) in mouse.dpi.iter_mut().enumerate() {
            *dpi = short(Setting::DpiStage(n as u8 + 1)).unwrap_or(*dpi);
        }
        mouse.hz = short(Setting::PollingRate).unwrap_or(mouse.hz);
        mouse.sleep = short(Setting::SleepTime).or(mouse.sleep);
        mouse.dim = short(Setting::LightingTimeout).or(mouse.dim);
        let places = self.buttons.iter().flat_map(Buttons::places);
        for (place, own) in places.zip(&mut mouse.buttons) {
            let chosen = number(Setting::Button(place)).and_then(button);
            *own = chosen.unwrap_or(*own);
        }
    }

    /// Pierwsze i drugie pole starszych myszy to zawsze dwa poziomy.
    fn has_fixed_levels(&self) -> bool {
        self.dpi.second.is_some()
    }

    fn dpi_input(&self, dpi: u32) -> Input {
        let table = &data().tables[self.dpi.table].0;
        let step = table[1] - table[0];
        let even = table.windows(2).all(|pair| pair[1] - pair[0] == step);
        if even {
            let (low, high) = self.dpi_range();
            return Input::range(dpi, low as u32..=high as u32, step as u32, Unit::Dpi);
        }
        let list: Vec<_> = table
            .iter()
            .map(|dpi| (*dpi as u32, dpi_name(*dpi)))
            .collect();
        let nearest = self.nearest_dpi(dpi as u16) as u32;
        Input::choice(nearest, &Choice::list(&list))
    }

    fn rate_input(&self, hertz: u32) -> Input {
        let known = |rate: &&(u32, &str)| self.rates().contains(&(rate.0 as u16));
        let list: Vec<_> = RATES.iter().filter(known).copied().collect();
        Input::choice(hertz, &Choice::list(&list))
    }

    /// Zmiana jednego poziomu wysyła wszystkie, tak samo jest z przyciskami.
    /// Dopóki są domysłem, trzeba o tym uprzedzić przed zapisem.
    fn notice(&self, stored: &[Setting]) -> Option<&'static str> {
        let guessed = |part: fn(&Setting) -> bool| !stored.iter().any(part);
        if self.buttons.is_none() {
            return guessed(is_dpi).then(|| t!("device.dpi_together"));
        }
        let any = guessed(is_dpi) || guessed(is_button);
        any.then(|| t!("device.dpi_and_buttons_together"))
    }

    fn changes(&self, mouse: &Mouse, changed: &[Setting]) -> Vec<Packet> {
        let has = |part: fn(&Setting) -> bool| changed.iter().any(part);
        let mut packets = Vec::new();
        if has(is_dpi) {
            packets.extend(self.dpi_packets(&mouse.dpi));
        }
        if has(|s| *s == Setting::PollingRate) {
            packets.push(self.rate_packet(mouse.hz));
        }
        if has(is_button) {
            packets.extend(self.buttons.as_ref().map(|b| b.packet(&mouse.buttons)));
        }
        let timer = |setting, span: &Option<Span>, value: Option<u16>| {
            let span = span.as_ref().filter(|_| changed.contains(&setting))?;
            Some(span.packet(value? as u32))
        };
        packets.extend(timer(Setting::SleepTime, &self.sleep, mouse.sleep));
        packets.extend(timer(Setting::LightingTimeout, &self.dim, mouse.dim));
        packets
    }
}

impl Adjustable for Profile {
    fn describe(&self, reading: &Reading) -> Settings {
        let mut mouse = self.defaults(self.models[0].0);
        self.store(&reading.values, &mut mouse);
        let mut settings = Settings::new(Storage::Device, Origin::Assumed)
            .with(Setting::PollingRate, self.rate_input(mouse.hz as u32));
        settings.battery_percent = reading.battery;
        settings.notice = self.notice(&reading.stored);
        if !self.has_fixed_levels() {
            let most = self.levels() as u32;
            let count = Input::range(mouse.dpi.len() as u32, 1..=most, 1, Unit::Level);
            settings = settings.with(Setting::DpiStageCount, count);
        }
        for (n, dpi) in mouse.dpi.iter().enumerate() {
            let stage = Setting::DpiStage(n as u8 + 1);
            settings = settings.with(stage, self.dpi_input(*dpi as u32));
        }
        if let Some(span) = &self.sleep {
            let minutes = mouse.sleep.map_or(SLEEP, u32::from);
            let input = Input::range(minutes, span.min..=span.max, 1, Unit::MinutesOrOff);
            settings = settings.with(Setting::SleepTime, input);
        }
        if let Some(span) = &self.dim {
            let seconds = mouse.dim.map_or(DIM, u32::from);
            let input = Input::range(seconds, span.min..=span.max, 5, Unit::SecondsOrOff);
            settings = settings.with(Setting::LightingTimeout, input);
        }
        if let Some(buttons) = &self.buttons {
            let actions = buttons.actions();
            for (place, own) in buttons.places().into_iter().zip(&mouse.buttons) {
                let input = Input::choice(action(*own), &actions);
                settings = settings.with(Setting::Button(place), input);
            }
        }
        settings
    }

    /// Liczba poziomów decyduje, ile suwaków czułości widać.
    fn reshape(&self, changed: Setting, mut draft: Settings) -> Settings {
        if changed != Setting::DpiStageCount {
            return draft;
        }
        let count = draft.number(Setting::DpiStageCount).unwrap_or(1) as u8;
        let mut last = 800;
        for number in 1..=self.levels() as u8 {
            let stage = Setting::DpiStage(number);
            match draft.number(stage) {
                Some(_) if number > count => draft = draft.without(stage),
                Some(dpi) => last = dpi,
                None if number <= count => draft = draft.with(stage, self.dpi_input(last)),
                None => {}
            }
        }
        draft
    }

    /// Wszystkie poziomy czułości idą jednym poleceniem, a wszystkie przyciski
    /// drugim.
    fn written(&self, wanted: &Values, changed: &[Setting]) -> Vec<Setting> {
        let groups = [is_dpi as fn(&Setting) -> bool, is_button];
        let sent = |own: &Setting| {
            let mut together = groups.iter().filter(|part| part(own));
            changed.contains(own) || together.any(|part| changed.iter().any(part))
        };
        let all = wanted.iter().map(|(setting, _)| setting);
        all.filter(sent).collect()
    }

    fn read(&self, wire: &mut dyn Wire) -> Result<Reading, Error> {
        let Some(query) = self.battery_query() else {
            return Ok(Reading::default());
        };
        let question = Packet {
            reply: false,
            ..query
        };
        let is_battery = |raw: &[u8]| self.battery(raw).is_some();
        let reply = settings::ask(wire, &question, PATIENCE, is_battery)?;
        let level = reply.and_then(|raw| self.battery(&raw));
        Ok(Reading {
            battery: level.map(|(percent, _)| percent),
            ..Default::default()
        })
    }

    fn write(
        &self,
        wire: &mut dyn Wire,
        wanted: &Values,
        changed: &[Setting],
    ) -> Result<(), Error> {
        // Odbiornik przyjmuje polecenia także za uśpioną mysz i je gubi.
        if self.has_battery() && self.read(wire)?.battery.is_none() {
            return Err(Error::Asleep);
        }
        let mut mouse = self.defaults(self.models[0].0);
        self.store(wanted, &mut mouse);
        let packets = self.changes(&mouse, changed);
        packets.iter().try_for_each(|packet| wire.send(packet))?;
        wire.send(&self.save())
    }
}

#[cfg(test)]
mod tests {
    use super::super::{RIVAL_5, find, profiles};
    use super::*;
    use crate::settings::fake::Recorder;
    use crate::settings::{Action, perform};

    fn write(before: &Settings, after: &Settings) -> Action {
        Action::Write {
            wanted: Values::of(after),
            changed: after.changed_from(before),
            shown_profile: None,
        }
    }

    #[test]
    fn the_shared_panel_starts_from_the_factory_buttons_of_every_model() {
        for profile in profiles() {
            // Opisanie ustawienia dwa razy przerywa program.
            let settings = profile.describe(&Reading::default());
            let mut mouse = profile.defaults(profile.models[0].0);
            let factory = mouse.clone();
            profile.store(&Values::of(&settings), &mut mouse);
            assert_eq!(mouse.buttons, factory.buttons);
            assert_eq!(mouse.dpi.len(), 2);
            for (_, controls) in settings.topics() {
                for (setting, input) in controls {
                    if let Input::Choice { options, .. } = input {
                        let unknown =
                            |o: &Choice| matches!(o.label, "?") || o.label == t!("device.other");
                        assert!(!options.iter().any(unknown), "{setting:?}");
                    }
                }
            }
        }
    }

    #[test]
    fn only_changed_parts_are_sent_and_then_saved_once() {
        let profile = find(RIVAL_5).unwrap();
        let before = profile.describe(&Reading::default());
        let mut after = before.clone();
        assert!(after.set(Setting::PollingRate, Value::Number(500)));
        let key = action(MouseButton::Key(58));
        assert!(after.set(Setting::Button(Place::Extra(6)), Value::Number(key)));
        let mut wire = Recorder::default();
        perform(profile, &mut wire, &write(&before, &after)).unwrap();
        let sent = wire.commands();
        assert_eq!(sent[0][..2], [0x2b, 2]);
        assert_eq!(sent[1][0], 0x2a);
        assert_eq!(sent[1][26..28], [0x51, 58]);
        assert_eq!(sent[2], [0x11, 0]);
        assert_eq!(sent.len(), 3);
    }

    /// Zapis w pamięci utrwala stan myszy, a każda grupa ma własne polecenie.
    #[test]
    fn the_first_save_leaves_out_everything_the_user_did_not_change() {
        for profile in profiles() {
            let before = profile.describe(&Reading::default());
            let mut after = before.clone();
            assert!(after.set(Setting::PollingRate, Value::Number(500)));
            let changed = settings::to_write(&before, &after);
            assert_eq!(changed, [Setting::PollingRate]);
            let mouse = profile.defaults(profile.models[0].0);
            assert_eq!(profile.changes(&mouse, &changed).len(), 1);
            assert_eq!(profile.written(&Values::of(&after), &changed), changed);
        }
    }

    #[test]
    fn values_written_together_are_announced_until_the_program_knows_them() {
        let notice = |pid, stored: &[Setting]| {
            let reading = Reading {
                stored: stored.to_vec(),
                ..Default::default()
            };
            find(pid).unwrap().describe(&reading).notice
        };
        let both = Some(t!("device.dpi_and_buttons_together"));
        let button = Setting::Button(Place::Left);
        assert_eq!(notice(RIVAL_5, &[]), both);
        assert_eq!(notice(RIVAL_5, &[Setting::PollingRate, button]), both);
        assert_eq!(notice(RIVAL_5, &[Setting::DpiStage(1), button]), None);
        // Rival 100 nie ma w panelu przycisków.
        assert_eq!(notice(0x1702, &[]), Some(t!("device.dpi_together")));
        assert_eq!(notice(0x1702, &[Setting::DpiStage(1)]), None);
    }

    #[test]
    fn changing_the_number_of_levels_adds_and_removes_sliders() {
        let profile = find(RIVAL_5).unwrap();
        let before = profile.describe(&Reading::default());
        let resized = |count| {
            let mut draft = before.clone();
            assert!(draft.set(Setting::DpiStageCount, Value::Number(count)));
            profile.reshape(Setting::DpiStageCount, draft)
        };
        let more = resized(4);
        assert_eq!(more.number(Setting::DpiStage(4)), Some(1600));
        assert_eq!(resized(1).number(Setting::DpiStage(2)), None);
        let mut wire = Recorder::default();
        perform(profile, &mut wire, &write(&before, &more)).unwrap();
        assert_eq!(wire.commands()[0][..2], [0x2d, 4]);
    }

    #[test]
    fn a_sleeping_wireless_mouse_is_not_reported_as_saved() {
        let profile = find(0x1838).unwrap();
        let before = profile.describe(&Reading::default());
        let mut after = before.clone();
        assert!(after.set(Setting::PollingRate, Value::Number(500)));
        let action = write(&before, &after);
        let mut asleep = Recorder::answering(&[(&[0xd2], &[0xd2, 0])]);
        assert_eq!(perform(profile, &mut asleep, &action), Err(Error::Asleep));
        assert!(asleep.commands().is_empty());
        let mut awake = Recorder::answering(&[(&[0xd2], &[0xd2, 15])]);
        let reading = perform(profile, &mut awake, &action).unwrap();
        assert_eq!(reading.battery, Some(70));
        assert_eq!(awake.commands()[1][..2], [0x51, 0]);
    }

    /// 91 i D1 przywracają ustawienia fabryczne i od razu je zapisują.
    #[test]
    fn no_mouse_ever_gets_a_factory_reset() {
        for profile in profiles() {
            let mouse = profile.defaults(profile.models[0].0);
            let zones = vec![crate::config::Rgb(1, 2, 3); profile.zones.len()];
            let all = [
                profile.setup(&mouse),
                profile.steady(),
                profile.colors(&zones, None),
                vec![profile.save()],
                profile.battery_query().into_iter().collect(),
            ];
            for packet in all.iter().flatten() {
                assert!(!matches!(packet.bytes[0], 0x91 | 0xd1));
            }
        }
    }

    #[test]
    fn every_action_survives_the_trip_through_the_panel() {
        for own in [
            MouseButton::Disabled,
            MouseButton::Button(8),
            MouseButton::Dpi,
            MouseButton::ScrollDown,
            MouseButton::Key(0xe7),
            MouseButton::Media(0xe9),
        ] {
            assert_eq!(button(action(own)), Some(own));
        }
        assert_eq!(button(0x900), None);
    }
}
