//! Słuchawki z protokołem Centurion: PRO X 2, PRO X 3, G522 i G325. Program
//! widzi odbiornik, a słuchawki są za jego „mostem”. Kształt ramek i numery
//! funkcji ustaliło HeadsetControl. Źródła są w URZADZENIA.md.

use std::sync::Mutex;
use std::time::{Duration, Instant};

use lifengine_core::VENDOR;
use lifengine_core::controls::{number, sleep_times};
use ngine_core::device::{Connection, Error, Input, Origin, Setting, Settings, Storage, Unit};
use ngine_core::hid::{self, Collection, HidDevice};

const FRAME: usize = 64;
type Frame = [u8; FRAME];

/// Naszym pytaniom nadajemy ten numer, żeby poznać odpowiedzi na nie.
const SOFTWARE: u8 = 1;
const ROOT: u8 = 0;
const FAILURE: u8 = 0xff;
/// Tyle obcych ramek pomijamy, czekając na odpowiedź.
const MOST_FRAMES: usize = 16;
const ANSWER: Duration = Duration::from_millis(1500);

mod feature {
    pub const BRIDGE: u16 = 0x0003;
    pub const BATTERY: u16 = 0x0104;
    pub const SLEEP: u16 = 0x0108;
    pub const NOISE_REDUCTION: u16 = 0x0602;
    pub const SIDETONE: u16 = 0x0604;
    pub const LIMITER: u16 = 0x060d;
}

#[derive(Debug)]
pub struct Model {
    pid: u16,
    /// Początek każdej ramki, razem z numerem raportu.
    prefix: &'static [u8],
    /// Numer mikrofonu w poleceniu odsłuchu.
    microphone: u8,
    loudest_sidetone: u8,
    /// Czas do uśpienia dzieli polecenie z czasami przygasania świateł.
    has_light_timers: bool,
    /// Przełącznik redukcji szumów i ogranicznika głośności.
    has_switches: bool,
}

const MODELS: [Model; 6] = [
    // ASTRO A20 X: USB bez mostu i odbiornik radiowy.
    Model {
        pid: 0x0b2e,
        prefix: &[0x50, 0x23],
        microphone: 0,
        loudest_sidetone: 0,
        has_light_timers: false,
        has_switches: false,
    },
    Model {
        pid: 0x0b35,
        prefix: &[0x50, 0x23],
        microphone: 0,
        loudest_sidetone: 0,
        has_light_timers: false,
        has_switches: false,
    },
    // PRO X 2
    Model {
        pid: 0x0af7,
        prefix: &[0x51],
        microphone: 1,
        loudest_sidetone: 100,
        has_light_timers: false,
        has_switches: false,
    },
    // G522
    Model {
        pid: 0x0b18,
        prefix: &[0x50, 0x23],
        microphone: 1,
        loudest_sidetone: 9,
        has_light_timers: true,
        has_switches: false,
    },
    // G325
    Model {
        pid: 0x0b21,
        prefix: &[0x50, 0x23],
        microphone: 0,
        loudest_sidetone: 9,
        has_light_timers: false,
        has_switches: true,
    },
    // PRO X 3
    Model {
        pid: 0x0b45,
        prefix: &[0x50, 0x23],
        microphone: 1,
        loudest_sidetone: 9,
        has_light_timers: true,
        has_switches: false,
    },
];

impl Model {
    pub fn find(pid: u16) -> Option<&'static Self> {
        MODELS.iter().find(|model| model.pid == pid)
    }

    fn frame(&self, payload: &[u8]) -> Frame {
        let start = self.prefix.len();
        let mut frame = [0; FRAME];
        frame[..start].copy_from_slice(self.prefix);
        // Długość obejmuje też bajt z numerem części, u nas zawsze zerowy.
        frame[start] = payload.len() as u8 + 1;
        frame[start + 2..][..payload.len()].copy_from_slice(payload);
        frame
    }

    /// Treść ramki bez nagłówka. `None`, gdy to nie jest ramka tego modelu.
    fn payload<'a>(&self, frame: &'a [u8]) -> Option<&'a [u8]> {
        let rest = frame.strip_prefix(self.prefix)?;
        let length = usize::from(*rest.first()?).checked_sub(1)?;
        rest.get(2..2 + length)
    }
}

trait Port {
    fn send(&mut self, frame: &Frame) -> Result<(), Error>;
    /// `None`, gdy przez cały czas oczekiwania nic nie przyszło.
    fn receive(&mut self) -> Result<Option<Vec<u8>>, Error>;
}

/// Rozmowa ze słuchawkami, gdy znamy już miejsce mostu w odbiorniku.
struct Talk<P> {
    model: &'static Model,
    port: P,
    bridge: u8,
}

fn function(number: u8) -> u8 {
    number << 4 | SOFTWARE
}

impl<P: Port> Talk<P> {
    fn open(model: &'static Model, port: P) -> Result<Self, Error> {
        let mut talk = Self {
            model,
            port,
            bridge: ROOT,
        };
        if model.pid == 0x0b2e {
            return Ok(talk);
        }
        let [high, low] = feature::BRIDGE.to_be_bytes();
        talk.send(&[ROOT, function(0), high, low])?;
        talk.bridge = talk.answer(|payload| match payload {
            [ROOT, called, index, ..] if *called == function(0) => Some(Ok(*index)),
            _ => None,
        })?;
        if talk.bridge == ROOT {
            return Err(Error::UnexpectedReply);
        }
        Ok(talk)
    }

    fn send(&mut self, payload: &[u8]) -> Result<(), Error> {
        self.port.send(&self.model.frame(payload))
    }

    /// Pierwsza ramka, którą rozpozna `pick`. Zdarzenia słuchawek pomijamy.
    fn answer<T>(&mut self, pick: impl Fn(&[u8]) -> Option<Result<T, Error>>) -> Result<T, Error> {
        for _ in 0..MOST_FRAMES {
            let frame = self.port.receive()?.ok_or(Error::Unavailable)?;
            if let Some(result) = self.model.payload(&frame).and_then(&pick) {
                return result;
            }
        }
        Err(Error::UnexpectedReply)
    }

    /// Pytanie do słuchawek. Odbiornik najpierw potwierdza jego przekazanie,
    /// a odpowiedź przysyła jako zdarzenie mostu.
    fn call(&mut self, index: u8, number: u8, parameters: &[u8]) -> Result<Vec<u8>, Error> {
        if self.model.pid == 0x0b2e {
            let called = function(number);
            self.send(&[&[index, called][..], parameters].concat())?;
            return self.answer(|payload| match payload {
                [FAILURE, refused, ..] if *refused == index => Some(Err(Error::UnexpectedReply)),
                [from, answer, data @ ..] if *from == index && *answer == called => {
                    Some(Ok(data.to_vec()))
                }
                _ => None,
            });
        }
        let bridge = self.bridge;
        let size = parameters.len() as u8 + 3;
        let start = [bridge, function(1), 0, size, 0, index, function(number)];
        self.send(&[&start[..], parameters].concat())?;
        self.answer(|payload| match payload {
            // Bez włączonych słuchawek most odmawia albo zgłasza rozłączenie.
            [FAILURE, refused, ..] if *refused == bridge => Some(Err(Error::Unavailable)),
            [place, 0, _, 0, ..] if *place == bridge => Some(Err(Error::Unavailable)),
            [place, 0x10, _, _, 0, FAILURE, refused, ..]
                if *place == bridge && *refused == index =>
            {
                Some(Err(Error::UnexpectedReply))
            }
            [place, 0x10, _, _, 0, from, _, data @ ..] if *place == bridge && *from == index => {
                Some(Ok(data.to_vec()))
            }
            _ => None,
        })
    }

    /// Miejsce funkcji w słuchawkach. `None`, gdy jej nie mają.
    fn find(&mut self, id: u16) -> Result<Option<u8>, Error> {
        let index = *self
            .call(ROOT, 0, &id.to_be_bytes())?
            .first()
            .ok_or(Error::UnexpectedReply)?;
        Ok((index != 0).then_some(index))
    }

    fn get(&mut self, id: u16) -> Result<Option<Vec<u8>>, Error> {
        match self.find(id)? {
            Some(index) => self.call(index, 0, &[]).map(Some),
            None => Ok(None),
        }
    }

    fn set(&mut self, id: u16, parameters: &[u8]) -> Result<(), Error> {
        let index = self.find(id)?.ok_or(Error::Unavailable)?;
        self.call(index, 1, parameters).map(drop)
    }

    fn read(&mut self) -> Result<Settings, Error> {
        // HeadsetControl nie mówi, co przetrwa wyłączenie, więc nie obiecujemy.
        let mut settings = Settings::new(Storage::UntilReconnected, Origin::Device);
        self.battery(&mut settings)?;
        if matches!(self.model.pid, 0x0b2e | 0x0b35) {
            return settings
                .battery_percent
                .map(|_| settings)
                .ok_or(Error::UnexpectedReply);
        }
        if let Some(level) = self.sidetone()? {
            let loudest = self.model.loudest_sidetone;
            let unit = if loudest == 100 {
                Unit::Percent
            } else {
                Unit::Level
            };
            let input = Input::range(level.into(), 0..=loudest.into(), 1, unit);
            settings = settings.with(Setting::Sidetone, input);
        }
        if let Some(minutes) = self
            .get(feature::SLEEP)?
            .and_then(|data| data.first().copied())
        {
            let input = Input::choice(minutes.into(), &sleep_times());
            settings = settings.with(Setting::SleepTime, input);
        }
        if self.model.has_switches {
            for (id, setting) in [
                (feature::NOISE_REDUCTION, Setting::MicrophoneNoiseReduction),
                (feature::LIMITER, Setting::VolumeLimiter),
            ] {
                if let Some([on @ (0 | 1), ..]) = self.get(id)?.as_deref() {
                    settings = settings.with(setting, Input::Toggle(*on == 1));
                }
            }
        }
        Ok(settings)
    }

    fn battery(&mut self, settings: &mut Settings) -> Result<(), Error> {
        if let Some(battery) = self.get(feature::BATTERY)? {
            settings.battery_percent = battery.first().copied().filter(|level| *level <= 100);
            settings.charging = battery.get(2).map(|state| matches!(state, 1 | 2));
        }
        Ok(())
    }

    /// Poziom stoi za numerem mikrofonu i dwoma polami. Krótszej, starszej
    /// odpowiedzi żadne źródło nie opisuje, więc wtedy ustawienia nie ma.
    fn sidetone(&mut self) -> Result<Option<u8>, Error> {
        let data = self.get(feature::SIDETONE)?;
        Ok(data.and_then(|data| data.get(3).copied()))
    }

    fn write(&mut self, before: &Settings, after: &Settings) -> Result<Settings, Error> {
        if matches!(self.model.pid, 0x0b2e | 0x0b35) {
            return Err(Error::Unavailable);
        }
        for setting in after.changed_from(before) {
            let value = number(after, setting) as u8;
            match setting {
                Setting::Sidetone => {
                    self.set(feature::SIDETONE, &[self.model.microphone, 0xff, value])?;
                }
                Setting::SleepTime => self.set_sleep(value)?,
                Setting::MicrophoneNoiseReduction => {
                    let on = after.is_on(setting).unwrap_or_default();
                    self.set(feature::NOISE_REDUCTION, &[on.into()])?;
                }
                Setting::VolumeLimiter => {
                    let on = after.is_on(setting).unwrap_or_default();
                    self.set(feature::LIMITER, &[on.into()])?;
                }
                _ => {}
            }
        }
        self.read()?.confirm(before, after)
    }

    fn set_sleep(&mut self, minutes: u8) -> Result<(), Error> {
        if !self.model.has_light_timers {
            return self.set(feature::SLEEP, &[minutes]);
        }
        // Bez dwóch pozostałych czasów słuchawki odrzucają polecenie.
        let now = self.get(feature::SLEEP)?.ok_or(Error::Unavailable)?;
        let [_, dim, off, ..] = now[..] else {
            return Err(Error::UnexpectedReply);
        };
        self.set(feature::SLEEP, &[minutes, dim, off])
    }
}

struct HidPort(HidDevice);

impl Port for HidPort {
    fn send(&mut self, frame: &Frame) -> Result<(), Error> {
        hid::send(&self.0, frame, false).map_err(|_| Error::Unavailable)
    }

    fn receive(&mut self) -> Result<Option<Vec<u8>>, Error> {
        let started = Instant::now();
        let mut frame = [0; FRAME];
        while started.elapsed() < ANSWER {
            let count = self
                .0
                .read_timeout(&mut frame, 100)
                .map_err(|_| Error::Unavailable)?;
            if count > 0 {
                return Ok(Some(frame[..count].to_vec()));
            }
        }
        Ok(None)
    }
}

/// Jeden odbiornik ze słuchawkami, wskazany kluczem USB.
pub struct Headset {
    model: &'static Model,
    instance: String,
}

impl Headset {
    pub fn new(model: &'static Model, instance: String) -> Self {
        Self { model, instance }
    }

    fn talk<T>(
        &self,
        action: impl FnOnce(&mut Talk<HidPort>) -> Result<T, Error>,
    ) -> Result<T, Error> {
        // Pytanie i odpowiedź tworzą parę, także przy dwóch otwartych panelach.
        static BUS: Mutex<()> = Mutex::new(());
        let _turn = BUS.lock().unwrap_or_else(|poisoned| poisoned.into_inner());
        let collection = Collection {
            vid: VENDOR,
            pid: self.model.pid,
            interface: Some(if self.model.pid == 0x0b35 { 5 } else { 3 }),
            usage_page: 0xffa0,
            usage: 1,
        };
        let port = HidPort(collection.open(&self.instance)?);
        action(&mut Talk::open(self.model, port)?)
    }

    pub fn battery(&self) -> Result<Settings, Error> {
        self.talk(|talk| {
            let mut s = Settings::new(Storage::UntilReconnected, Origin::Device);
            talk.battery(&mut s)?;
            Ok(s)
        })
    }
}

impl Connection for Headset {
    fn read(&self) -> Result<Settings, Error> {
        self.talk(Talk::read)
    }

    fn write(&self, before: &Settings, after: &Settings) -> Result<Settings, Error> {
        self.talk(|talk| talk.write(before, after))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use ngine_core::device::Value;
    use std::collections::VecDeque;

    const BRIDGE: u8 = 7;
    const FEATURES: [u16; 5] = [
        feature::BATTERY,
        feature::SLEEP,
        feature::SIDETONE,
        feature::NOISE_REDUCTION,
        feature::LIMITER,
    ];

    /// Odbiornik ze słuchawkami, które pamiętają wartości funkcji.
    struct Dongle {
        model: &'static Model,
        values: Vec<Vec<u8>>,
        on: bool,
        replies: VecDeque<Vec<u8>>,
        writes: Vec<(u16, Vec<u8>)>,
    }

    impl Dongle {
        fn reply(&mut self, payload: &[u8]) {
            let frame = self.model.frame(payload);
            self.replies.push_back(frame.to_vec());
        }

        fn headset(&mut self, index: u8, called: u8, data: &[u8]) -> Vec<u8> {
            if index == ROOT {
                let id = u16::from_be_bytes([data[0], data[1]]);
                let place = FEATURES.iter().position(|known| *known == id);
                return vec![place.map_or(0, |n| n as u8 + 1), 0, 0];
            }
            let place = usize::from(index) - 1;
            if called >> 4 == 1 {
                self.writes.push((FEATURES[place], data.to_vec()));
                let value = &mut self.values[place];
                if FEATURES[place] == feature::SIDETONE {
                    value[3] = data[2];
                } else {
                    value[..data.len()].copy_from_slice(data);
                }
            }
            self.values[place].clone()
        }
    }

    impl Port for Dongle {
        fn send(&mut self, frame: &Frame) -> Result<(), Error> {
            let payload = self.model.payload(frame).unwrap().to_vec();
            // Przed każdą odpowiedzią przychodzi obce zdarzenie.
            self.reply(&[BRIDGE + 1, 0x20, 1]);
            match payload[..] {
                [ROOT, 1, 1, 4] if self.model.pid == 0x0b2e => self.reply(&[ROOT, 1, 6, 0, 0]),
                [6, 1] if self.model.pid == 0x0b2e => self.reply(&[6, 1, 80, 0, 2]),
                [ROOT, called, 0, 3] => self.reply(&[ROOT, called, BRIDGE, 0, 0]),
                [BRIDGE, 0x11, 0, size, 0, index, called, ref data @ ..] => {
                    assert_eq!(usize::from(size), data.len() + 3);
                    self.reply(&[BRIDGE, 0x11, 0, 0]);
                    if self.on {
                        let data = self.headset(index, called, data);
                        let start = [BRIDGE, 0x10, 0, 0, 0, index, called];
                        self.reply(&[&start[..], &data].concat());
                    } else {
                        self.reply(&[BRIDGE, 0, 0, 0]);
                    }
                }
                _ => panic!("{payload:02x?}"),
            }
            Ok(())
        }

        fn receive(&mut self) -> Result<Option<Vec<u8>>, Error> {
            Ok(self.replies.pop_front())
        }
    }

    fn talk(pid: u16) -> Talk<Dongle> {
        let model = Model::find(pid).unwrap();
        let dongle = Dongle {
            model,
            values: vec![
                vec![80, 0, 1],
                vec![30, 5, 10],
                vec![1, 0, 0, 4],
                vec![1],
                vec![0],
            ],
            on: true,
            replies: VecDeque::new(),
            writes: Vec::new(),
        };
        Talk::open(model, dongle).unwrap()
    }

    #[test]
    fn frames_start_with_the_prefix_of_the_model() {
        let old = Model::find(0x0af7).unwrap().frame(&[0, 1, 0, 3]);
        assert_eq!(old[..7], [0x51, 5, 0, 0, 1, 0, 3]);
        let model = Model::find(0x0b18).unwrap();
        let new = model.frame(&[0, 1, 0, 3]);
        assert_eq!(new[..8], [0x50, 0x23, 5, 0, 0, 1, 0, 3]);
        assert_eq!(model.payload(&new), Some(&[0, 1, 0, 3][..]));
        assert_eq!(model.payload(&old), None);
        assert_eq!(model.payload(&[0x50, 0x23, 60, 0, 1]), None);
    }

    #[test]
    fn astro_a20_uses_the_right_route_and_only_reads_battery() {
        for id in [0x0b2e, 0x0b35] {
            let mut link = talk(id);
            let state = link.read().unwrap();
            assert_eq!(state.battery_percent, Some(80));
            assert_eq!(state.charging, Some(true));
            assert_eq!(state.number(Setting::Sidetone), None);
            assert!(link.write(&state, &state).is_err());
            assert!(link.port.writes.is_empty());
        }
    }

    #[test]
    fn a_headset_shows_only_what_its_model_supports() {
        let settings = talk(0x0b18).read().unwrap();
        assert_eq!(settings.battery_percent, Some(80));
        assert_eq!(settings.number(Setting::Sidetone), Some(4));
        assert_eq!(settings.number(Setting::SleepTime), Some(30));
        assert_eq!(settings.is_on(Setting::VolumeLimiter), None);
        let settings = talk(0x0b21).read().unwrap();
        assert_eq!(
            settings.is_on(Setting::MicrophoneNoiseReduction),
            Some(true)
        );
        assert_eq!(settings.is_on(Setting::VolumeLimiter), Some(false));
    }

    #[test]
    fn a_new_sleep_time_keeps_the_light_timers() {
        for (pid, expected) in [(0x0b18, vec![5, 5, 10]), (0x0af7, vec![5])] {
            let mut talk = talk(pid);
            let before = talk.read().unwrap();
            let mut after = before.clone();
            assert!(after.set(Setting::SleepTime, Value::Number(5)));
            talk.write(&before, &after).unwrap();
            assert_eq!(talk.port.writes, [(feature::SLEEP, expected)]);
        }
    }

    #[test]
    fn sidetone_names_the_microphone_of_the_model() {
        for (pid, microphone) in [(0x0b18, 1), (0x0b21, 0)] {
            let mut talk = talk(pid);
            let before = talk.read().unwrap();
            let mut after = before.clone();
            assert!(after.set(Setting::Sidetone, Value::Number(9)));
            talk.write(&before, &after).unwrap();
            let sent = vec![microphone, 0xff, 9];
            assert_eq!(talk.port.writes, [(feature::SIDETONE, sent)]);
        }
    }

    #[test]
    fn a_switched_off_headset_is_unavailable() {
        let mut talk = talk(0x0b18);
        talk.port.on = false;
        assert_eq!(talk.read(), Err(Error::Unavailable));
    }
}
