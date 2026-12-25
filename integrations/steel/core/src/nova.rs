//! Protokół stacji Arctis Nova Pro, bezprzewodowej i przewodowej.
//!
//! Polecenia (`06 <kod> …`) i odpowiedzi idą kolekcją FFC0, a zdarzenia
//! (`07 <kod> …`) przychodzą kolekcją FF00. Raporty mają 64 bajty.

use serde::{Deserialize, Serialize};

pub type Report = [u8; 64];

pub const COMMAND: u8 = 0x06;
pub const EVENT: u8 = 0x07;

/// Wartości `eq_preset` sprzętowego korektora: 4 to własny.
pub const CUSTOM_PRESET: u8 = 4;
/// Czasy, które stacja przyjmuje, w minutach. Indeks to wartość w raporcie.
pub const MINUTES: [u8; 7] = [0, 1, 5, 10, 15, 30, 60];

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct NovaState {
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
    pub simple_screen: bool,
    pub bt_on_start: bool,
    pub bt_call: u8,
    pub mute_led: u8,
    pub off_minutes: u8,
    pub range_mode: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub enum NovaSetting {
    HighGain(bool),
    MicVolume(u8),
    Sidetone(u8),
    EqPreset(u8),
    Eq([f32; 10]),
    LineOut(u8),
    StreamMix(u8, u8, u8),
    DimMinutes(u8),
    OledBrightness(u8),
    SimpleScreen(bool),
    BtOnStart(bool),
    BtCall(u8),
    MuteLed(u8),
    OffMinutes(u8),
    RangeMode(bool),
}

pub const WIRELESS: u16 = 0x12e0;

/// Stacje, które rozumieją ten protokół.
pub const MODELS: [(u16, &str); 6] = [
    (WIRELESS, "Arctis Nova Pro Wireless"),
    (0x12e5, "Arctis Nova Pro Wireless X"),
    (0x225d, "Arctis Nova Pro Wireless X White"),
    (0x12cb, "Arctis Nova Pro"),
    (0x12cd, "Arctis Nova Pro Xbox"),
    (0x12fa, "Arctis Nova Pro"),
];

pub fn name(pid: u16) -> Option<&'static str> {
    MODELS
        .iter()
        .find(|(id, _)| *id == pid)
        .map(|(_, name)| *name)
}

/// Słuchawki na kablu nie mają baterii, radia ani redukcji hałasu.
pub fn is_wired(pid: u16) -> bool {
    matches!(pid, 0x12cb | 0x12cd | 0x12fa)
}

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

/// Utrwala ustawienia w pamięci stacji.
pub fn save() -> Report {
    report(&[0x09])
}

/// Oddaje ekran stacji jej własnemu menu.
pub fn release_screen() -> Report {
    report(&[0x95])
}

fn minutes_index(minutes: u8) -> u8 {
    MINUTES
        .iter()
        .position(|m| *m >= minutes)
        .unwrap_or(MINUTES.len() - 1) as u8
}

impl NovaSetting {
    pub fn reports(self) -> Vec<Report> {
        use NovaSetting::*;
        let one = |code: u8, value: u8| vec![report(&[code, value])];
        match self {
            HighGain(on) => one(0x27, 1 + on as u8),
            MicVolume(v) => one(0x37, v.clamp(1, 10)),
            Sidetone(v) => one(0x39, v.min(3)),
            EqPreset(v) => one(0x2e, v.min(18)),
            Eq(bands) => {
                let mut bytes = [0x33; 11];
                for (byte, db) in bytes[1..].iter_mut().zip(bands) {
                    *byte = ((db.clamp(-10.0, 10.0) + 10.0) * 2.0).round() as u8;
                }
                vec![report(&[0x2e, CUSTOM_PRESET]), report(&bytes)]
            }
            LineOut(v) => one(0x43, v.clamp(1, 2)),
            StreamMix(main, aux, mic) => {
                vec![report(&[
                    0x47,
                    main.min(100),
                    0,
                    aux.min(100),
                    mic.min(100),
                ])]
            }
            DimMinutes(v) => one(0x83, minutes_index(v)),
            OledBrightness(v) => one(0x85, v.clamp(1, 10)),
            SimpleScreen(on) => one(0x89, on as u8),
            BtOnStart(on) => one(0xb2, on as u8),
            BtCall(v) => one(0xb3, v.min(2)),
            MuteLed(v) => one(0xbf, v.clamp(1, 10)),
            OffMinutes(v) => one(0xc1, minutes_index(v)),
            RangeMode(on) => one(0xc3, on as u8),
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
                self.simple_screen = r[5] == 1;
            }
            (COMMAND, 0xb0) => {
                self.bt_on_start = r[2] == 1;
                self.bt_call = r[3];
                self.battery = r[6].min(8);
                self.spare = r[7].min(8);
                self.mic_muted = r[9] == 1;
                self.anc = r[10];
                self.mute_led = r[11];
                self.off_minutes = minutes(r[12]);
                self.range_mode = r[13] == 1;
                self.connected = is_wired(self.model) || r[14] == 8;
                self.charging = !is_wired(self.model) && r[15] == 2;
            }
            (_, 0xb7) if !is_wired(self.model) => {
                self.battery = r[2].min(8);
                self.spare = r[3].min(8);
                self.charging = r[4] == 2;
            }
            (EVENT, 0x45) => parsed.chatmix = mix(r[2], r[3]),
            (EVENT, 0xb5) if !is_wired(self.model) => {
                self.connected = r[4] == 8;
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
            (EVENT, 0x89) => self.simple_screen = r[2] == 1,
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

    /// Stan po zmianie z panelu, zanim stacja ją potwierdzi.
    pub fn assume(&mut self, setting: NovaSetting) {
        use NovaSetting::*;
        match setting {
            HighGain(on) => self.high_gain = on,
            MicVolume(v) => self.mic_volume = v,
            Sidetone(v) => self.sidetone = v,
            EqPreset(v) => self.eq_preset = v,
            Eq(bands) => {
                self.eq_preset = CUSTOM_PRESET;
                self.eq = bands;
            }
            LineOut(v) => self.line_out = v,
            StreamMix(a, b, c) => self.stream_mix = (a, b, c),
            DimMinutes(v) => self.dim_minutes = v,
            OledBrightness(v) => self.oled_brightness = v,
            SimpleScreen(on) => self.simple_screen = on,
            BtOnStart(on) => self.bt_on_start = on,
            BtCall(v) => self.bt_call = v,
            MuteLed(v) => self.mute_led = v,
            OffMinutes(v) => self.off_minutes = v,
            RangeMode(on) => self.range_mode = on,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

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
    fn dial_event_moves_the_mix_without_touching_settings() {
        let mut nova = NovaState::default();
        let parsed = nova.apply(&bytes("07 45 64 28"));
        assert_eq!(parsed.chatmix, Some((100, 40)));
        assert!(!parsed.changed);
        assert_eq!(nova.apply(&bytes("07 45 ff 00")).chatmix, Some((100, 0)));
    }

    #[test]
    fn settings_encode_as_documented() {
        let first = |s: NovaSetting| s.reports()[0][..4].to_vec();
        assert_eq!(first(NovaSetting::HighGain(true)), [6, 0x27, 2, 0]);
        assert_eq!(first(NovaSetting::OffMinutes(30)), [6, 0xc1, 5, 0]);
        assert_eq!(first(NovaSetting::OffMinutes(200)), [6, 0xc1, 6, 0]);
        assert_eq!(first(NovaSetting::MicVolume(0)), [6, 0x37, 1, 0]);
        let eq = NovaSetting::Eq([-10.0, 0.0, 10.0, 0.5, 0.0, 0.0, 0.0, 0.0, 0.0, 99.0]).reports();
        assert_eq!(eq[0][..3], [6, 0x2e, 4]);
        assert_eq!(
            eq[1][..12],
            [6, 0x33, 0, 20, 40, 21, 20, 20, 20, 20, 20, 40]
        );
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
