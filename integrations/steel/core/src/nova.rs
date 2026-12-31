//! Protokół stacji Arctis Nova Pro, bezprzewodowej i przewodowej.
//!
//! Polecenia (`06 <kod> …`) i odpowiedzi idą kolekcją FFC0, a zdarzenia
//! (`07 <kod> …`) przychodzą kolekcją FF00. Raporty mają 64 bajty.

use std::sync::Arc;
use std::time::Duration;

use ngine_core::device::{
    Choice, Error, Input, Origin, Setting, Settings, Storage, StreamSource, Unit, Value,
};
use ngine_core::t;
use serde::{Deserialize, Serialize};

use crate::controls::{self, Control, Shape, choice, minutes, range, switch};
use crate::headsets::{calls, line_outputs, surroundings};
use crate::onboard_eq::{self, BANDS};
use crate::packet::Packet;
use crate::settings::{self, Adjustable, Port, Reading, Values, Wire};

pub type Report = [u8; 64];

pub const COMMAND: u8 = 0x06;
pub const EVENT: u8 = 0x07;

/// Numer własnego kształtu sprzętowego korektora.
const CUSTOM_PRESET: u32 = 4;
/// Czasy, które stacja przyjmuje, w minutach. Indeks to wartość w raporcie.
pub const MINUTES: [u8; 7] = [0, 1, 5, 10, 15, 30, 60];

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct NovaState {
    /// Otrzymaliśmy położenie po przekazaniu pokrętła aplikacji.
    #[serde(default)]
    pub dial_report: bool,
    #[serde(default)]
    pub instance: Option<String>,
    #[serde(default)]
    pub battery_at: Option<std::time::SystemTime>,
    /// Numer USB modelu.
    #[serde(default)]
    pub model: u16,
    pub firmware: String,
    pub connected: bool,
    pub charging: bool,
    /// 0–8.
    pub battery: u8,
    /// Zapasowa bateria w stacji, 0–8.
    pub spare: u8,
    pub mic_muted: bool,
    /// Only the 0xb0 report contains the actual microphone flag. A wired
    /// station can be present before its first reply.
    #[serde(default)]
    pub mic_reported: bool,
    /// 0 brak, 1 przepuszczanie otoczenia, 2 redukcja hałasu.
    pub anc: u8,
    pub high_gain: bool,
    pub mic_volume: u8,
    pub sidetone: u8,
    pub eq_preset: u8,
    /// Pasma sprzętowego korektora w dB.
    pub eq: [f32; 10],
    /// 1 ChatMix, 2 stream.
    pub line_out: u8,
    pub stream_mix: (u8, u8, u8),
    pub dim_minutes: u8,
    pub oled_brightness: u8,
    pub bt_on_start: bool,
    pub bt_call: u8,
    pub mute_led: u8,
    pub off_minutes: u8,
    pub range_mode: bool,
}

pub const WIRELESS: u16 = 0x12e0;

#[derive(Clone, Copy, Debug)]
pub struct Station {
    pub pid: u16,
    pub name: &'static str,
    wired: bool,
    /// Przełączanie redukcji hałasu opisano tylko dla jednego modelu.
    switches_noise_cancelling: bool,
}

const fn station(pid: u16, name: &'static str, wired: bool) -> Station {
    Station {
        pid,
        name,
        wired,
        switches_noise_cancelling: pid == WIRELESS,
    }
}

/// Stacje, które rozumieją ten protokół.
pub static MODELS: [Station; 6] = [
    station(WIRELESS, "Arctis Nova Pro Wireless", false),
    station(0x12e5, "Arctis Nova Pro Wireless X", false),
    station(0x225d, "Arctis Nova Pro Wireless X White", false),
    station(0x12cb, "Arctis Nova Pro", true),
    station(0x12cd, "Arctis Nova Pro Xbox", true),
    station(0x12fa, "Arctis Nova Pro", true),
];

pub fn find(pid: u16) -> Option<&'static Station> {
    MODELS.iter().find(|station| station.pid == pid)
}

pub fn name(pid: u16) -> Option<&'static str> {
    find(pid).map(|station| station.name)
}

/// Słuchawki na kablu nie mają baterii, radia ani redukcji hałasu.
pub fn is_wired(pid: u16) -> bool {
    find(pid).is_some_and(|station| station.wired)
}

pub fn adjustable(pid: u16) -> Option<(Port, &'static dyn Adjustable)> {
    Some((PORT, find(pid)?))
}

const PORT: Port = Port {
    interface: 4,
    page: 0xffc0,
};

pub fn report(bytes: &[u8]) -> Report {
    let mut out = [0; 64];
    out[0] = COMMAND;
    out[1..=bytes.len()].copy_from_slice(bytes);
    out
}

/// Zapytania o cały stan. Niczego nie zmieniają.
pub fn queries() -> [Report; 4] {
    [0x10, 0x20, 0x80, 0xb0].map(|code| report(&[code]))
}

pub fn chatmix(on: bool) -> [Report; 2] {
    [report(&[0x49, on as u8]), report(&[0x8d, on as u8])]
}

/// Oddaje ekran stacji jej własnemu menu.
pub fn release_screen() -> Report {
    report(&[0x95])
}

fn times() -> Arc<[Choice]> {
    minutes(&MINUTES)
}

fn sidetones() -> Arc<[Choice]> {
    Choice::list(&[
        (0, t!("steel.headset.low_off")),
        (1, t!("steel.headset.quiet")),
        (2, t!("steel.headset.medium")),
        (3, t!("steel.headset.loud")),
    ])
}

fn presets() -> Arc<[Choice]> {
    Choice::list(&[
        (0, t!("steel.eq.flat")),
        (1, t!("steel.eq.bass")),
        (2, t!("steel.eq.focus")),
        (3, t!("steel.eq.smile")),
        (CUSTOM_PRESET, t!("steel.eq.user")),
    ])
}

fn radio_modes() -> Arc<[Choice]> {
    Choice::list(&[
        (0, t!("steel.controls.normal_range")),
        (1, t!("steel.controls.range")),
    ])
}

const COMMON: &[Control] = &[
    switch(Setting::HighGain, &[0x27]).shaped(Shape::Switch { off: 1, on: 2 }),
    range(Setting::MicrophoneVolume, &[0x37], 1, 10),
    choice(Setting::Sidetone, &[0x39], sidetones),
    choice(Setting::LineOutput, &[0x43], line_outputs).starting_at(1),
    choice(Setting::ScreenTimeout, &[0x83], times).shaped(Shape::Index),
    range(Setting::ScreenBrightness, &[0x85], 1, 10),
];

const WIRELESS_ONLY: &[Control] = &[
    switch(Setting::BluetoothAtStart, &[0xb2]),
    choice(Setting::BluetoothCalls, &[0xb3], calls),
    range(Setting::MicrophoneLight, &[0xbf], 1, 10),
    choice(Setting::SleepTime, &[0xc1], times).shaped(Shape::Index),
    choice(Setting::RadioMode, &[0xc3], radio_modes),
];

const NOISE_CANCELLING: Control = choice(Setting::NoiseCancelling, &[0xbd], surroundings);

const STREAM: [StreamSource; 3] = [
    StreamSource::Computer,
    StreamSource::LineInput,
    StreamSource::Microphone,
];

const PATIENCE: Duration = Duration::from_millis(200);

fn packet(bytes: &[u8]) -> Packet {
    Packet::write(COMMAND, bytes).padded(63)
}

/// Poziomy stacja przyjmuje tylko razem.
fn stream_packet(wanted: &Values) -> Packet {
    let [computer, line, microphone] = STREAM.map(|source| {
        let level = wanted.number(Setting::StreamLevel(source));
        level.unwrap_or(100).min(100) as u8
    });
    packet(&[0x47, computer, 0, line, microphone])
}

fn equaliser_packets(wanted: &Values) -> Vec<Packet> {
    let preset = wanted.number(Setting::EqualiserPreset).unwrap_or(0);
    let select = packet(&[0x2e, preset as u8]);
    if preset != CUSTOM_PRESET {
        return vec![select];
    }
    let level = |hertz: &u16| {
        let step = wanted.number(Setting::EqualiserBand(*hertz));
        step.unwrap_or(BAND_ZERO).min(2 * BAND_ZERO) as u8
    };
    let bands: Vec<u8> = BANDS.iter().map(level).collect();
    vec![select, packet(&[&[0x33], &bands[..]].concat())]
}

/// Krok oznaczający 0 dB.
const BAND_ZERO: u32 = 20;

/// Kopia ustawień stacji z własnym kształtem korektora.
pub fn with_equaliser(mut settings: Settings, gains: [f32; 10]) -> Settings {
    settings.set(Setting::EqualiserPreset, Value::Number(CUSTOM_PRESET));
    for (hertz, gain) in BANDS.iter().zip(gains) {
        let step = Value::Number(band_step(gain));
        settings.set(Setting::EqualiserBand(*hertz), step);
    }
    settings
}

/// Pasmo sprzętowego korektora jako krok po pół decybela.
fn band_step(decibels: f32) -> u32 {
    ((decibels.clamp(-10.0, 10.0) + 10.0) * 2.0).round() as u32
}

impl Station {
    fn ask(&self, wire: &mut dyn Wire, code: u8) -> Result<Vec<u8>, Error> {
        let mine = |reply: &[u8]| reply.len() >= 32 && reply.starts_with(&[COMMAND, code]);
        settings::ask(wire, &packet(&[code]), PATIENCE, mine)?.ok_or(Error::UnexpectedReply)
    }

    /// Zmiany użytkownika na tle tego, co stacja ma teraz. Poziomy i pasma idą
    /// razem, a mogło je zmienić jej menu, odkąd strona jest otwarta.
    fn updated(
        &self,
        wire: &mut dyn Wire,
        wanted: &Values,
        changed: &[Setting],
    ) -> Result<Values, Error> {
        let mut state = NovaState::default();
        state.apply(&self.ask(wire, 0x20)?);
        let mut values = state.values();
        values.merge(&wanted.only(changed));
        let is_band = |setting: &Setting| matches!(setting, Setting::EqualiserBand(_));
        if changed.iter().any(is_band) {
            values.set(Setting::EqualiserPreset, Value::Number(CUSTOM_PRESET));
        }
        Ok(values)
    }

    fn controls(&self) -> impl Iterator<Item = &'static [Control]> {
        [Some(COMMON), (!self.wired).then_some(WIRELESS_ONLY)]
            .into_iter()
            .flatten()
    }

    /// Redukcję hałasu wykonują słuchawki, więc muszą być włączone i w zasięgu.
    fn switch_noise_cancelling(&self, wire: &mut dyn Wire, wanted: Value) -> Result<(), Error> {
        let status = self.ask(wire, 0xb0)?;
        let linked = status[14] == 8;
        let awake = matches!(status[15], 2 | 8);
        if !linked || !awake {
            return Err(Error::Asleep);
        }
        for bytes in NOISE_CANCELLING.packets(wanted) {
            wire.send(&packet(&bytes))?;
        }
        Ok(())
    }
}

impl Adjustable for Station {
    fn describe(&self, reading: &Reading) -> Settings {
        let known = &reading.values;
        let mut settings = Settings::new(Storage::Device, Origin::Device);
        settings.battery_percent = reading.battery;
        for controls in self.controls() {
            settings = controls::describe(controls, known, settings);
        }
        for source in STREAM {
            let setting = Setting::StreamLevel(source);
            let level = known.number(setting).unwrap_or(100);
            settings = settings.with(setting, Input::range(level, 0..=100, 1, Unit::Percent));
        }
        if self.switches_noise_cancelling {
            settings.maybe_forgotten.push(Setting::NoiseCancelling);
            settings = controls::describe(&[NOISE_CANCELLING], known, settings);
        }
        let preset = known.number(Setting::EqualiserPreset).unwrap_or(0);
        let settings = settings.with(Setting::EqualiserPreset, Input::choice(preset, &presets()));
        onboard_eq::bands(settings, BAND_ZERO, |n| {
            known.number(Setting::EqualiserBand(BANDS[n]))
        })
    }

    /// Suwaki należą do własnego kształtu. Gotowych stacja nie pokazuje w dB.
    fn reshape(&self, changed: Setting, mut draft: Settings) -> Settings {
        if let Setting::EqualiserBand(_) = changed {
            draft.set(Setting::EqualiserPreset, Value::Number(CUSTOM_PRESET));
        }
        draft
    }

    fn read(&self, wire: &mut dyn Wire) -> Result<Reading, Error> {
        let mut state = NovaState {
            model: self.pid,
            ..Default::default()
        };
        for code in [0x20, 0x80, 0xb0] {
            state.apply(&self.ask(wire, code)?);
        }
        Ok(Reading {
            values: state.values(),
            battery: state.battery_level(),
            ..Default::default()
        })
    }

    fn write(
        &self,
        wire: &mut dyn Wire,
        wanted: &Values,
        changed: &[Setting],
    ) -> Result<(), Error> {
        let mut packets: Vec<Packet> = self
            .controls()
            .flat_map(|controls| controls::changes(controls, wanted, changed))
            .map(|bytes| packet(&bytes))
            .collect();
        let has = |part: fn(&Setting) -> bool| changed.iter().any(part);
        let stream = has(|setting| matches!(setting, Setting::StreamLevel(_)));
        let equaliser = has(|setting| onboard_eq::is_part(*setting));
        if stream || equaliser {
            let values = self.updated(wire, wanted, changed)?;
            packets.extend(stream.then(|| stream_packet(&values)));
            if equaliser {
                packets.extend(equaliser_packets(&values));
            }
        }
        if !packets.is_empty() {
            packets.push(packet(&[0x09]));
        }
        packets.iter().try_for_each(|packet| wire.send(packet))?;
        // Po zapisie pozostałych, bo tego trybu nie utrwalamy.
        let noise = wanted
            .get(Setting::NoiseCancelling)
            .filter(|_| changed.contains(&Setting::NoiseCancelling));
        match noise {
            Some(wanted) if self.switches_noise_cancelling => {
                self.switch_noise_cancelling(wire, wanted)
            }
            _ => Ok(()),
        }
    }
}

/// Co wynikło z raportu.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Parsed {
    pub changed: bool,
    pub chatmix: Option<(u8, u8)>,
    /// Zmieniło się połączenie, więc trzeba zapytać o wszystko od nowa.
    pub requery: bool,
}

fn percent_of_eighths(level: u8) -> u8 {
    (level.min(8) as u16 * 100 / 8) as u8
}

impl NovaState {
    pub fn apply(&mut self, r: &[u8]) -> Parsed {
        let mut parsed = Parsed::default();
        if r.len() < 32 || !(r[0] == COMMAND || r[0] == EVENT) {
            return parsed;
        }
        let before = self.clone();
        let minutes = |v: u8| MINUTES.get(v as usize).copied().unwrap_or(0);
        let mix = |a: u8, b: u8| Some((a.min(100), b.min(100)));
        match (r[0], r[1]) {
            (COMMAND, 0x10) => {
                self.firmware = r[2..]
                    .iter()
                    .take_while(|b| b.is_ascii_graphic())
                    .map(|b| *b as char)
                    .collect();
            }
            (COMMAND, 0x20) => {
                self.high_gain = r[4] == 2;
                self.eq_preset = r[6];
                for (band, raw) in self.eq.iter_mut().zip(&r[7..17]) {
                    *band = (*raw).min(40) as f32 / 2.0 - 10.0;
                }
                self.mic_volume = r[17];
                self.sidetone = r[18];
                self.line_out = r[19];
                parsed.chatmix = mix(r[20], r[21]);
                self.stream_mix = (r[22], r[24], r[25]);
            }
            (COMMAND, 0x80) => {
                self.dim_minutes = minutes(r[2]);
                self.oled_brightness = r[3];
            }
            (COMMAND, 0xb0) => {
                self.bt_on_start = r[2] == 1;
                self.bt_call = r[3];
                self.battery = r[6];
                self.spare = r[7];
                self.battery_at = Some(std::time::SystemTime::now());
                self.mic_muted = r[9] == 1;
                self.mic_reported = r[9] <= 1;
                self.anc = r[10];
                self.mute_led = r[11];
                self.off_minutes = minutes(r[12]);
                self.range_mode = r[13] == 1;
                self.connected = is_wired(self.model) || r[14] == 8;
                self.charging = !is_wired(self.model) && r[15] == 2;
            }
            (_, 0xb7) if !is_wired(self.model) => {
                self.battery = r[2];
                self.spare = r[3];
                self.battery_at = Some(std::time::SystemTime::now());
                self.charging = r[4] == 2;
            }
            (EVENT, 0x45) => parsed.chatmix = mix(r[2], r[3]),
            (EVENT, 0xb5) if !is_wired(self.model) => {
                self.connected = r[4] == 8;
                self.battery_at = None;
                self.mic_reported = false;
                parsed.requery = true;
            }
            (EVENT, 0x27) => self.high_gain = r[2] == 2,
            (EVENT, 0x2e) => self.eq_preset = r[2],
            (EVENT, 0x37) => self.mic_volume = r[2],
            (EVENT, 0x39) => self.sidetone = r[2],
            (EVENT, 0x43) => self.line_out = r[2],
            (EVENT, 0x47) => self.stream_mix = (r[2], r[4], r[5]),
            (EVENT, 0x83) => self.dim_minutes = minutes(r[2]),
            (EVENT, 0x85) => self.oled_brightness = r[2],
            (EVENT, 0xb2) => self.bt_on_start = r[2] == 1,
            (EVENT, 0xb3) => self.bt_call = r[2],
            (EVENT, 0xbf) => {
                self.mute_led = r[2];
                parsed.requery = true;
            }
            (EVENT, 0xc1) => self.off_minutes = minutes(r[2]),
            (EVENT, 0xc3) => self.range_mode = r[2] == 1,
            _ => {}
        }
        parsed.changed = *self != before;
        parsed
    }

    pub fn battery_percent(&self) -> u8 {
        percent_of_eighths(self.battery)
    }

    pub fn battery_level(&self) -> Option<u8> {
        (self.connected
            && !is_wired(self.model)
            && self.battery <= 8
            && crate::battery_fresh(self.battery_at))
        .then(|| self.battery_percent())
    }

    pub fn spare_level(&self) -> Option<u8> {
        (!is_wired(self.model) && self.spare <= 8 && crate::battery_fresh(self.battery_at))
            .then(|| self.spare_percent())
    }

    /// Bateria ładowana w stacji.
    pub fn spare_percent(&self) -> u8 {
        percent_of_eighths(self.spare)
    }

    fn values(&self) -> Values {
        let number = |setting, value: u8| (setting, Value::Number(value as u32));
        let (computer, line, microphone) = self.stream_mix;
        let mut list = vec![
            (Setting::HighGain, Value::Toggle(self.high_gain)),
            number(Setting::MicrophoneVolume, self.mic_volume),
            number(Setting::Sidetone, self.sidetone),
            number(Setting::LineOutput, self.line_out),
            number(Setting::StreamLevel(StreamSource::Computer), computer),
            number(Setting::StreamLevel(StreamSource::LineInput), line),
            number(Setting::StreamLevel(StreamSource::Microphone), microphone),
            number(Setting::ScreenTimeout, self.dim_minutes),
            number(Setting::ScreenBrightness, self.oled_brightness),
            (Setting::BluetoothAtStart, Value::Toggle(self.bt_on_start)),
            number(Setting::BluetoothCalls, self.bt_call),
            number(Setting::MicrophoneLight, self.mute_led),
            number(Setting::SleepTime, self.off_minutes),
            number(Setting::RadioMode, self.range_mode as u8),
            number(Setting::NoiseCancelling, self.anc),
            number(Setting::EqualiserPreset, self.eq_preset),
        ];
        let bands = BANDS.iter().zip(self.eq);
        list.extend(bands.map(|(hertz, decibels)| {
            let step = Value::Number(band_step(decibels));
            (Setting::EqualiserBand(*hertz), step)
        }));
        list.into()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::settings::fake::Recorder;
    use crate::settings::{Action, perform};

    fn bytes(hex: &str) -> Report {
        let mut out = [0; 64];
        for (slot, byte) in out.iter_mut().zip(hex.split(' ')) {
            *slot = u8::from_str_radix(byte, 16).unwrap();
        }
        out
    }

    /// Odpowiedzi odczytane z prawdziwej stacji 25.12.2026.
    #[test]
    fn reads_the_real_station() {
        let mut nova = NovaState::default();
        let audio = nova.apply(&bytes(
            "06 20 00 00 02 00 00 14 14 14 00 00 00 00 00 00 00 0a 00 01 08 64 64 00 64 00 00 00",
        ));
        assert_eq!(audio.chatmix, Some((8, 100)));
        nova.apply(&bytes("06 80 01 0a 01 00 00 00"));
        nova.apply(&bytes(
            "06 b0 00 00 04 01 08 02 0a 00 00 0a 05 00 08 08 00 00",
        ));

        // Zgadza się z ustawieniami zapisanymi w GG.
        assert!(nova.high_gain && nova.connected && !nova.charging);
        assert_eq!((nova.mic_volume, nova.sidetone, nova.line_out), (10, 0, 1));
        assert_eq!(nova.eq[..4], [0.0, 0.0, 0.0, -10.0]);
        assert_eq!((nova.dim_minutes, nova.off_minutes), (1, 30));
        assert_eq!((nova.oled_brightness, nova.mute_led), (10, 10));
        assert_eq!((nova.battery, nova.spare), (8, 2));
        assert!(!nova.range_mode && !nova.bt_on_start);
    }

    #[test]
    fn a_reconnected_station_waits_for_the_next_battery_reply() {
        let mut nova = NovaState {
            model: WIRELESS,
            connected: true,
            ..Default::default()
        };
        assert_eq!(nova.battery_level(), None);
        nova.apply(&bytes("07 b7 00 04 00"));
        assert_eq!(nova.battery_level(), Some(0));
        assert_eq!(nova.spare_level(), Some(50));
        nova.apply(&bytes("06 b0 00 00 00 00 01 04 00 01 00 00 00 00 08 00"));
        assert!(nova.mic_reported && nova.mic_muted);
        nova.apply(&bytes("07 b5 00 00 08"));
        assert!(!nova.mic_reported);
        assert_eq!(nova.battery_level(), None);
        nova.apply(&bytes("07 b7 ff ff 00"));
        assert_eq!(nova.battery_level(), None);
        assert_eq!(nova.spare_level(), None);
    }

    #[test]
    fn dial_event_moves_the_mix_without_touching_settings() {
        let mut nova = NovaState::default();
        let parsed = nova.apply(&bytes("07 45 64 28"));
        assert_eq!(parsed.chatmix, Some((100, 40)));
        assert!(!parsed.changed);
        assert_eq!(nova.apply(&bytes("07 45 ff 00")).chatmix, Some((100, 0)));
    }

    #[test]
    fn a_transferred_curve_becomes_the_custom_preset() {
        let before = wireless().describe(&Reading::default());
        let mut gains = [0.0; 10];
        gains[0] = 3.5;
        let after = with_equaliser(before, gains);
        assert_eq!(after.number(Setting::EqualiserPreset), Some(4));
        assert_eq!(after.number(Setting::EqualiserBand(31)), Some(27));
        assert_eq!(after.number(Setting::EqualiserBand(16_000)), Some(20));
    }

    fn wireless() -> &'static Station {
        find(WIRELESS).unwrap()
    }

    /// Odpowiedzi stacji. `noise` to tryb redukcji hałasu, `link` połączenie.
    fn replies(noise: u8, link: u8) -> Recorder {
        let mut audio = bytes("06 20 00 00 02 00 00 14 14 14 00 00 00 00 00 00 00 0a 00 01");
        audio[22..26].copy_from_slice(&[100, 0, 100, 0]);
        let screen = bytes("06 80 01 0a 01");
        let mut status = bytes("06 b0 00 00 04 01 08 02 0a 00 00 0a 05 00 08 08");
        (status[10], status[14]) = (noise, link);
        Recorder::answering(&[(&[0x20], &audio), (&[0x80], &screen), (&[0xb0], &status)])
    }

    fn write(list: &[(Setting, Value)]) -> Action {
        Action::Write {
            wanted: list.to_vec().into(),
            changed: list.iter().map(|(setting, _)| *setting).collect(),
            shown_profile: None,
        }
    }

    #[test]
    fn a_change_is_followed_by_one_save() {
        let mut wire = replies(0, 8);
        let action = write(&[
            (Setting::HighGain, Value::Toggle(true)),
            (Setting::SleepTime, Value::Number(30)),
        ]);
        let reading = perform(wireless(), &mut wire, &action).unwrap();
        assert_eq!(reading.battery, Some(100));
        let sent: Vec<_> = wire
            .commands()
            .iter()
            .map(|bytes| bytes[..2].to_vec())
            .collect();
        assert_eq!(sent, [[0x27, 2], [0xc1, 5], [0x09, 0]]);
        assert!(wire.sent.iter().all(|p| p.id == 6 && p.raw().len() == 64));
    }

    #[test]
    fn moving_a_band_selects_the_custom_shape_first() {
        let mut wire = replies(0, 8);
        let reading = perform(wireless(), &mut wire, &Action::Read).unwrap();
        let band = Setting::EqualiserBand(31);
        let mut draft = wireless().describe(&reading);
        assert!(draft.set(band, Value::Number(0)));
        let draft = wireless().reshape(band, draft);
        let action = Action::Write {
            wanted: Values::of(&draft),
            changed: vec![Setting::EqualiserPreset, band],
            shown_profile: None,
        };
        // Atrapa nie zmienia odpowiedzi, więc zapis zostaje niepotwierdzony.
        let result = perform(wireless(), &mut wire, &action);
        assert_eq!(result, Err(Error::NotConfirmed));
        let sent = wire.commands();
        assert_eq!(sent[0][..2], [0x2e, 4]);
        assert_eq!(sent[1][..5], [0x33, 0, 20, 20, 0]);
        assert_eq!((sent[2][0], sent.len()), (0x09, 3));
    }

    /// Strona sprzed zmiany w menu stacji nie może cofnąć pozostałych wartości.
    #[test]
    fn levels_and_bands_changed_on_the_station_survive_a_save_from_an_old_page() {
        let mut wire = replies(0, 8);
        let reading = perform(wireless(), &mut wire, &Action::Read).unwrap();
        let before = wireless().describe(&reading);
        let computer = Setting::StreamLevel(StreamSource::Computer);
        let band = Setting::EqualiserBand(31);
        let mut after = before.clone();
        assert!(after.set(computer, Value::Number(70)));
        assert!(after.set(band, Value::Number(0)));
        // Menu stacji: mikrofon 55, pasmo 62 Hz 30, gotowy kształt.
        let audio = &mut wire.replies[0].1;
        (audio[25], audio[8], audio[6]) = (55, 30, 2);
        let action = Action::Write {
            wanted: Values::of(&after),
            changed: vec![computer, band],
            shown_profile: None,
        };
        // Atrapa nie zmienia odpowiedzi, więc zapis zostaje niepotwierdzony.
        let result = perform(wireless(), &mut wire, &action);
        assert_eq!(result, Err(Error::NotConfirmed));
        let sent = wire.commands();
        assert_eq!(sent[0][..5], [0x47, 70, 0, 100, 55]);
        assert_eq!(sent[1][..2], [0x2e, 4]);
        assert_eq!(sent[2][..5], [0x33, 0, 30, 20, 0]);
        assert_eq!((sent[3][0], sent.len()), (0x09, 4));
    }

    #[test]
    fn noise_cancelling_is_switched_once_and_never_saved() {
        let action = write(&[(Setting::NoiseCancelling, Value::Number(2))]);
        let mut wire = replies(2, 8);
        perform(wireless(), &mut wire, &action).unwrap();
        let sent: Vec<_> = wire
            .commands()
            .iter()
            .map(|bytes| bytes[..2].to_vec())
            .collect();
        assert_eq!(sent, [[0xbd, 2]]);

        let mut wire = replies(0, 1);
        let result = perform(wireless(), &mut wire, &action);
        assert_eq!(result, Err(Error::Asleep));
        assert!(wire.commands().is_empty());

        // Dla pozostałych stacji polecenia nikt nie opisał.
        let mut wire = replies(2, 8);
        perform(find(0x12e5).unwrap(), &mut wire, &action).unwrap();
        assert!(wire.commands().is_empty());
    }

    #[test]
    fn wired_stations_do_not_offer_wireless_settings() {
        let settings = |pid| find(pid).unwrap().describe(&Reading::default());
        for setting in [
            Setting::SleepTime,
            Setting::NoiseCancelling,
            Setting::RadioMode,
        ] {
            assert!(settings(WIRELESS).value(setting).is_some());
            assert!(settings(0x12cb).value(setting).is_none());
        }
    }

    #[test]
    fn wireless_fields_do_not_disconnect_a_wired_station() {
        let mut nova = NovaState {
            model: 0x12cb,
            connected: true,
            ..Default::default()
        };
        nova.apply(&bytes("06 b0"));
        nova.apply(&bytes("07 b5"));
        nova.apply(&bytes("07 b7 03 02 02"));
        assert!(nova.connected && !nova.charging);
    }

    #[test]
    fn short_or_foreign_reports_are_ignored() {
        let mut nova = NovaState::default();
        assert_eq!(nova.apply(&[7, 0x45, 1, 2]), Parsed::default());
        assert_eq!(nova.apply(&[0x45; 64]), Parsed::default());
        assert_eq!(nova, NovaState::default());
    }
}
