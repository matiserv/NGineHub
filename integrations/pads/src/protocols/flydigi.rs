//! Ustawienia Flydigi Apex 5 i Vader 5 Pro (oprogramowanie 7.1): profil
//! z przypisaniami, gałkami, spustami i wibracjami, osobny zapis diod i kilka
//! ustawień całego pada. Układ danych pochodzi z openflydigi (opis CC0, kod MIT)
//! i openvader (MIT), opis: docs/review-pads.md.
//!
//! Pytanie o inny profil od razu go włącza i kasuje niezapisane zmiany, dlatego
//! czytamy tylko ten, z którego pad właśnie korzysta.

use std::{ops::Range, time::Duration};

use ngine_core::{
    config::Rgb,
    device::{
        Choice, Error, Hand, Input, Origin, Profiles, Setting, Settings, StickPart, Storage,
        TravelPart, Unit, Value,
    },
    gamepad::{Button, Extra, Marks, Motor},
    protocols::reports::Port,
    t,
};

use super::memory::{self, Image, Memory, byte, from_percent, number, to_percent, toggle};

const INFO: u8 = 1;
const STATUS: u8 = 3;
const FEATURE: u8 = 19;
const PRECISION: u8 = 21;
const SLEEP: u8 = 23;
const SLOTS: u8 = 0xa1;
const SELECT: u8 = 0xa2;
const READ_PROFILE: u8 = 0xa3;
const WRITE_PROFILE: [u8; 2] = [0xa4, 0xa5];
const SAVE: u8 = 0xa6;
const READ_LIGHTS: u8 = 0xa7;
const WRITE_LIGHTS: [u8; 2] = [0xa8, 0xa9];

const TRIES: usize = 4;
const PATIENCE: Duration = Duration::from_millis(500);
const SAVING: Duration = Duration::from_secs(10);
const SETTLES: Duration = Duration::from_millis(200);
/// Tyle bajtów mieści jeden raport.
const PACKET: usize = 20;

/// Kopia w programie: osiem bajtów stanu, profil i diody.
const STATE: Range<usize> = 0..8;
const PROFILE: usize = 8;
const PROFILE_SIZE: usize = 840;
const LIGHTS: usize = PROFILE + PROFILE_SIZE;

/// Miejsca w stanie całego pada.
const SUPPORTED: usize = 0;
const ENABLED: usize = 1;
const SLEEP_TIME: usize = 4;
const RESOLUTION: usize = 6;
/// Pad sam poprawia środek gałek, gdy nikt ich nie dotyka.
const AUTO_CENTRE: u8 = 6;

/// Miejsca w profilu.
const KEYS: usize = 13;
const STICKS: usize = 109;
const TRIGGERS: usize = 123;
const GRIPS: usize = 145;
const TRIGGER_MOTORS: usize = 154;
const TAG: Range<usize> = PROFILE + 225..PROFILE + 227;
const CURVES: usize = 790;

/// Gałka przypisana do klawiszy albo myszy ma tu 127 zamiast martwej strefy.
const NOT_A_STICK: u8 = 100;
const OWN: u8 = 0xff;
const MACRO: u8 = 0x20;
const HOME: u8 = 27;

/// Numer przycisku w tablicy jest też numerem czynności.
const KEY_IDS: [(Setting, u8); 25] = {
    use Button::*;
    const fn key(button: Button, id: u8) -> (Setting, u8) {
        (Setting::PadButton(button), id)
    }
    const fn extra(button: Extra, id: u8) -> (Setting, u8) {
        (Setting::PadExtra(button), id)
    }
    [
        key(South, 4),
        key(East, 5),
        key(West, 7),
        key(North, 8),
        key(Up, 0),
        key(Down, 2),
        key(Left, 3),
        key(Right, 1),
        key(LeftShoulder, 10),
        key(RightShoulder, 11),
        key(LeftTrigger, 12),
        key(RightTrigger, 13),
        key(LeftStick, 14),
        key(RightStick, 15),
        key(Select, 6),
        key(Start, 9),
        key(Home, HOME),
        extra(Extra::C, 16),
        extra(Extra::Z, 17),
        extra(Extra::M1, 18),
        extra(Extra::M2, 19),
        extra(Extra::M3, 20),
        extra(Extra::M4, 21),
        extra(Extra::LM, 22),
        extra(Extra::RM, 23),
    ]
};

const FLOW: u8 = 1;
const BREATHING: u8 = 2;
const SPECTRUM: u8 = 3;
const STEADY: u8 = 5;
const DARK: u8 = 6;
const FACTORY: u8 = 7;
/// Czas jednej klatki dla kolejnych poziomów tempa. Mniejszy to szybciej.
const PACE: [u8; 10] = [50, 36, 26, 18, 13, 9, 6, 4, 2, 1];
const LIGHTS_HEAD: usize = 20;

/// Dwa środkowe punkty krzywej, każdy od 0 do 127.
const PRESETS: [[u8; 4]; 3] = [[63, 63, 127, 127], [64, 96, 127, 127], [64, 32, 127, 127]];
const CUSTOM: u8 = 3;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Apex5,
    Vader5,
}

impl Kind {
    pub fn models(self) -> &'static [u8] {
        match self {
            Self::Apex5 => &[128, 129, 133, 134, 135, 136],
            Self::Vader5 => &[130, 144, 145],
        }
    }

    /// Numery raportów wysyłanego i odbieranego.
    fn reports(self) -> (u8, u8) {
        match self {
            Self::Apex5 => (3, 4),
            Self::Vader5 => (0, 0),
        }
    }

    /// Wersje układu profilu, dla których znamy miejsca wszystkich pól.
    fn layouts(self) -> &'static [[u8; 2]] {
        match self {
            Self::Apex5 => &[[1, 3], [2, 3]],
            Self::Vader5 => &[[2, 3]],
        }
    }

    fn has(self, setting: Setting) -> bool {
        self == Self::Vader5
            || !matches!(
                setting,
                Setting::PadExtra(Extra::C | Extra::Z)
                    | Setting::Motor(Motor::LeftTrigger | Motor::RightTrigger)
            )
    }
}

fn frame(id: u8, command: u8, payload: &[u8]) -> Vec<u8> {
    let mut frame = vec![id, 0x5a, 0xa5, command, payload.len() as u8 + 2];
    frame.extend(payload);
    let sum = frame[3..]
        .iter()
        .fold(0u8, |sum, byte| sum.wrapping_add(*byte));
    frame.push(sum);
    frame.resize(32, 0);
    frame
}

/// Odpowiedź bez numeru raportu, od `5A A5`.
type Reply = Vec<u8>;

struct Talk<'a> {
    port: &'a mut dyn Port,
    kind: Kind,
}

impl Talk<'_> {
    fn receive(&mut self, command: u8, patience: Duration) -> Result<Option<Reply>, Error> {
        let (_, id) = self.kind.reports();
        let skipped = usize::from(id != 0);
        let is_reply = |data: &[u8]| {
            let data = data.get(skipped..).unwrap_or_default();
            data.len() >= 31 && data[..3] == [0x5a, 0xa5, command]
        };
        let reply = self.port.matching(id, patience, &is_reply)?;
        Ok(reply.map(|reply| reply[skipped..].to_vec()))
    }

    /// Na złą sumę kontrolną pad nie odpowiada wcale, więc milczenie znaczy
    /// tylko tyle, że trzeba zapytać jeszcze raz.
    fn ask(&mut self, command: u8, payload: &[u8], patience: Duration) -> Result<Reply, Error> {
        let report = frame(self.kind.reports().0, command, payload);
        for _ in 0..TRIES {
            self.port.send_output(&report)?;
            if let Some(reply) = self.receive(command, patience)? {
                return Ok(reply);
            }
        }
        Err(Error::Asleep)
    }

    /// Profil 0-3. Wyższy numer należy do pamięci dla konsoli.
    fn active(&mut self) -> Result<u8, Error> {
        match self.ask(SLOTS, &[], PATIENCE)?[5] {
            slot @ 0..=3 => Ok(slot),
            _ => Err(Error::UnexpectedReply),
        }
    }

    fn read_blob(&mut self, command: u8, slot: u8) -> Result<Vec<u8>, Error> {
        for _ in 0..TRIES {
            let first = self.ask(command, &[slot, PACKET as u8], PATIENCE * 2)?;
            let total = usize::from(first[3]);
            let mut parts = vec![None; total];
            let mut next = Some(first);
            while let Some(reply) = next {
                if usize::from(reply[3]) != total || reply[5] != slot {
                    return Err(Error::ChangedMeanwhile);
                }
                if let Some(part) = parts.get_mut(usize::from(reply[4])) {
                    *part = Some(reply[6..6 + PACKET].to_vec());
                }
                if parts.iter().all(Option::is_some) {
                    return Ok(parts.into_iter().flatten().flatten().collect());
                }
                next = self.receive(command, PATIENCE)?;
            }
        }
        Err(Error::Asleep)
    }

    fn write_blob(&mut self, commands: [u8; 2], slot: u8, bytes: &[u8]) -> Result<(), Error> {
        let packets = bytes.chunks(PACKET);
        let head = [slot, 0, packets.len() as u8, PACKET as u8];
        self.ask(commands[0], &head, PATIENCE * 2)?;
        for (index, part) in packets.enumerate() {
            let payload = [&[index as u8], part].concat();
            self.ask(commands[1], &payload, PATIENCE * 2)?;
        }
        Ok(())
    }
}

/// Dziewięć punktów, z których pad naprawdę korzysta. Pozostałe pola gałki są
/// tylko ich opisem dla edytora.
fn bank(centre: u8, edge: u8, points: [u8; 4]) -> [u8; 9] {
    let (start, end) = (f64::from(centre), 100. - f64::from(edge));
    let span = end - start;
    let part = |value: u8| f64::from(value) * 100. / 127.;
    let mut nodes = vec![(start, 0.)];
    if span > 0. {
        nodes.push((start + span * part(points[0]) / 100., part(points[1])));
        nodes.push((start + span * part(points[2]) / 100., part(points[3])));
    }
    nodes.push((end, 100.));
    std::array::from_fn(|index| {
        let x = index as f64 * 12.5;
        let last = nodes.len() - 2;
        let pair = (0..=last)
            .find(|&n| x <= nodes[n + 1].0 || n == last)
            .map(|n| (nodes[n], nodes[n + 1]));
        let ((x0, y0), (x1, y1)) = pair.expect("dwa punkty");
        let y = match x1 == x0 {
            true if x < x0 => y0,
            true => y1,
            false => y0 + (y1 - y0) * (x - x0) / (x1 - x0),
        };
        // Pad fabryczny ucina ułamki, a nie zaokrągla.
        (y.clamp(-50., 100.) as i32 + 50) as u8
    })
}

/// Pola jednej gałki w obu miejscach profilu.
struct Stick {
    core: usize,
    extra: usize,
}

impl Stick {
    fn of(hand: Hand) -> Self {
        let side = usize::from(hand == Hand::Right);
        Self {
            core: PROFILE + STICKS + 7 * side,
            extra: PROFILE + CURVES + 12 * side,
        }
    }

    fn edge(&self) -> usize {
        self.extra + 11
    }

    fn compile(&self, bytes: &mut [u8]) {
        let points = std::array::from_fn(|n| bytes[self.core + 2 + n]);
        let curve = bank(bytes[self.core + 1], bytes[self.edge()], points);
        bytes[self.extra + 1..self.extra + 10].copy_from_slice(&curve);
    }
}

fn motor(motor: Motor) -> usize {
    PROFILE
        + match motor {
            Motor::Strong => GRIPS + 1,
            Motor::Weak => GRIPS + 5,
            Motor::LeftTrigger => TRIGGER_MOTORS + 1,
            Motor::RightTrigger => TRIGGER_MOTORS + 15,
        }
}

/// Animacja diod: pad tylko odtwarza klatki, więc efekt trzeba narysować.
struct Frames<'a>(&'a mut [u8]);

impl Frames<'_> {
    fn leds(&self) -> usize {
        self.0[7].into()
    }

    fn count(&self) -> usize {
        (self.0.len() - LIGHTS_HEAD) / (3 * self.leds())
    }

    fn colour(&self, frame: usize, led: usize) -> Rgb {
        let place = LIGHTS_HEAD + (frame * self.leds() + led) * 3;
        Rgb(self.0[place], self.0[place + 1], self.0[place + 2])
    }

    /// Kolor jednobarwnego efektu. Pierwsza klatka bywa ciemna.
    fn main(&self) -> Rgb {
        let mut all = (0..self.count()).map(|frame| self.colour(frame, 0));
        all.find(|colour| *colour != Rgb(0, 0, 0))
            .unwrap_or(Rgb(0, 120, 255))
    }

    fn draw(&mut self, effect: u8, colour: Rgb) {
        let (count, leds) = (self.count(), self.leds());
        // Ten znacznik zatrzymuje obraz na jednej klatce.
        self.0[2] = 0;
        self.0[3] = 0;
        self.0[4] = match effect {
            BREATHING => 1,
            FLOW | SPECTRUM => count as u8 - 1,
            _ => 0,
        };
        self.0[8] = effect;
        self.0[LIGHTS_HEAD..].fill(0);
        for frame in 0..count {
            for led in 0..leds {
                let turn = frame as f32 / count as f32;
                let Rgb(red, green, blue) = match (effect, frame) {
                    (STEADY | BREATHING, 0) => colour,
                    (SPECTRUM, _) => Rgb::hue(turn),
                    (FLOW, _) => Rgb::hue((led as f32 / leds as f32 + turn).fract()),
                    _ => continue,
                };
                let place = LIGHTS_HEAD + (frame * leds + led) * 3;
                self.0[place..place + 3].copy_from_slice(&[red, green, blue]);
            }
        }
    }
}

fn pace(level: u8) -> u8 {
    PACE[usize::from(level.clamp(1, 10)) - 1]
}

/// Poziom tempa najbliższy zapisanemu czasowi klatki.
fn level(time: u8) -> u32 {
    let distance = |known: u8| (f32::from(known) / f32::from(time.max(1))).ln().abs();
    let nearest = (0..PACE.len()).min_by(|&a, &b| {
        let (a, b) = (distance(PACE[a]), distance(PACE[b]));
        a.total_cmp(&b)
    });
    nearest.unwrap_or_default() as u32 + 1
}

impl Kind {
    fn talk<'a>(self, port: &'a mut dyn Port) -> Talk<'a> {
        Talk { port, kind: self }
    }

    /// Nazwy czynności. Przycisk bez własnej czynności w grach tylko milczy.
    fn targets(self, setting: Setting, id: u8) -> Vec<Choice> {
        let mut all: Vec<_> = KEY_IDS
            .iter()
            .filter_map(|&(target, value)| match target {
                Setting::PadButton(button) => Some(Choice {
                    value: if value == id { OWN } else { value }.into(),
                    label: button.label(Marks::Letters),
                }),
                _ => None,
            })
            .collect();
        if matches!(setting, Setting::PadExtra(_)) {
            all.push(Choice {
                value: OWN.into(),
                label: t!("device.key.disabled"),
            });
        }
        all
    }

    fn lights(self, bytes: &[u8], mut settings: Settings) -> Settings {
        let mut bytes = bytes.to_vec();
        let frames = Frames(&mut bytes);
        let effect = frames.0[8];
        let mut names = vec![
            (DARK.into(), t!("device.light.off")),
            (STEADY.into(), t!("device.light.static")),
            (BREATHING.into(), t!("device.light.breathing")),
            (SPECTRUM.into(), t!("device.light.spectrum")),
            (FLOW.into(), t!("pad.light.rainbow")),
        ];
        // Tej animacji program nie umie narysować, tylko ją zostawia.
        if effect == FACTORY {
            names.push((FACTORY.into(), t!("pad.light.factory")));
        }
        let effects = Input::choice(effect.into(), &Choice::list(&names));
        settings = settings.with(Setting::Effect, effects);
        if effect != DARK {
            let brightness = memory::percent(frames.0[6].into());
            settings = settings.with(Setting::Brightness, brightness);
        }
        if ![DARK, STEADY].contains(&effect) {
            let speed = Input::range(level(frames.0[5]), 1..=10, 1, Unit::Level);
            settings = settings.with(Setting::Speed, speed);
        }
        if [STEADY, BREATHING].contains(&effect) {
            let colour = Input::Colour(frames.main());
            settings = settings.with(Setting::Colour(1), colour);
        }
        settings
    }

    fn set_key(bytes: &mut [u8], id: u8, target: u8) {
        let place = PROFILE + KEYS + 3 * usize::from(id);
        let is_turbo = bytes[place + 1] != 0;
        // Szybkie powtarzanie wymaga numeru przycisku zamiast znaku „bez zmian”.
        bytes[place] = match target {
            OWN if is_turbo => id,
            target => target,
        };
    }
}

impl Memory for Kind {
    fn load(&self, port: &mut dyn Port) -> Result<Image, Error> {
        let mut talk = self.talk(port);
        let info = talk.ask(INFO, &[], PATIENCE)?;
        // Od wersji 7.2 Vader mówi innym protokołem, którego nikt nie sprawdził.
        let is_known = *self != Self::Vader5 || info[15] == 0x71;
        if !self.models().contains(&info[5]) || !is_known {
            return Err(Error::OtherModel);
        }
        let status = talk.ask(STATUS, &[], PATIENCE)?;
        let mut bytes = status[5..5 + STATE.len()].to_vec();
        let slot = talk.active()?;
        let profile = talk.read_blob(READ_PROFILE, slot)?;
        let is_layout = profile
            .first_chunk()
            .is_some_and(|own| self.layouts().contains(own));
        if profile.len() != PROFILE_SIZE || !is_layout {
            return Err(Error::OtherModel);
        }
        bytes.extend(profile);
        let lights = talk.read_blob(READ_LIGHTS, slot)?;
        let is_lights = lights.len() > LIGHTS_HEAD
            && lights[0] == 0
            && [2, 3].contains(&lights[1])
            && lights[7] > 0
            && lights.len() >= LIGHTS_HEAD + 3 * usize::from(lights[7]);
        if !is_lights {
            return Err(Error::OtherModel);
        }
        // Diody kończą się przed końcem ostatniego raportu.
        let frame = 3 * usize::from(lights[7]);
        let length = LIGHTS_HEAD + (lights.len() - LIGHTS_HEAD) / frame * frame;
        bytes.extend(&lights[..length]);
        if talk.active()? != slot {
            return Err(Error::ChangedMeanwhile);
        }
        Ok(Image { slot, bytes })
    }

    fn describe(&self, image: &Image) -> Settings {
        let bytes = &image.bytes;
        let mut settings = Settings::new(Storage::Device, Origin::Device);
        settings.profiles = Some(Profiles {
            active: image.slot + 1,
            count: 4,
        });
        if bytes[SUPPORTED] & (1 << (AUTO_CENTRE - 1)) != 0 {
            let is_on = bytes[ENABLED] & (1 << (AUTO_CENTRE - 1)) != 0;
            settings = settings.with(Setting::AutoCalibration, Input::Toggle(is_on));
        }
        let sleep = Choice::list(&[
            (1, "1 min"),
            (5, "5 min"),
            (15, "15 min"),
            (30, "30 min"),
            (60, "60 min"),
            (0, t!("device.off")),
        ]);
        let sleep = Input::choice(bytes[SLEEP_TIME].into(), &sleep);
        settings = settings.with(Setting::SleepTime, sleep);
        if bytes[RESOLUTION] != 0 {
            let bits = [
                (1, "8 bit"),
                (4, "9 bit"),
                (2, "10 bit"),
                (5, "11 bit"),
                (3, "12 bit"),
            ];
            let bits = Input::choice(bytes[RESOLUTION].into(), &Choice::list(&bits));
            settings = settings.with(Setting::StickResolution, bits);
        }
        for hand in Hand::ALL {
            let stick = Stick::of(hand);
            let part = |part| Setting::Stick(hand, part);
            if bytes[stick.core + 1] <= NOT_A_STICK {
                let mut curves = vec![
                    (0, t!("pad.curve.linear")),
                    (1, t!("pad.curve.fast")),
                    (2, t!("pad.curve.slow")),
                ];
                if bytes[stick.core] == CUSTOM {
                    curves.push((CUSTOM.into(), t!("pad.curve.own")));
                }
                let shapes = [(1, t!("pad.shape.round")), (0, t!("pad.shape.raw"))];
                let curve = Input::choice(bytes[stick.core].into(), &Choice::list(&curves));
                let shape = bytes[stick.extra + 10].into();
                let edge = bytes[stick.edge()];
                // Większa wartość to wzmocnienie, a nie strefa przy krawędzi.
                let edge = if edge <= 100 { edge } else { 0 };
                settings = settings
                    .with(
                        part(StickPart::Start),
                        memory::start(bytes[stick.core + 1].into()),
                    )
                    .with(part(StickPart::End), memory::end(100 - u32::from(edge)))
                    .with(part(StickPart::Curve), curve)
                    .with(
                        part(StickPart::Shape),
                        Input::choice(shape, &Choice::list(&shapes)),
                    );
            }
            let travel = PROFILE + TRIGGERS + 7 * usize::from(hand == Hand::Right);
            let share = |place: usize| to_percent(bytes[travel + place].into(), 255);
            settings = settings
                .with(
                    Setting::Travel(hand, TravelPart::Start),
                    memory::start(share(1)),
                )
                .with(
                    Setting::Travel(hand, TravelPart::End),
                    memory::end(share(6)),
                );
        }
        for own in [Motor::Strong, Motor::Weak] {
            let place = motor(own);
            // Oba wyłączniki działają odwrotnie: zero oznacza, że silnik działa.
            let is_on = bytes[PROFILE + GRIPS] == 0 && bytes[place] == 0;
            let part = if is_on {
                to_percent(bytes[place + 2].into(), 255)
            } else {
                0
            };
            settings = settings.with(Setting::Motor(own), memory::percent(part));
        }
        if self.has(Setting::Motor(Motor::LeftTrigger)) && bytes[PROFILE + TRIGGER_MOTORS] == 0 {
            for own in [Motor::LeftTrigger, Motor::RightTrigger] {
                let part = Input::range(bytes[motor(own) + 5].into(), 1..=100, 1, Unit::Percent);
                settings = settings.with(Setting::Motor(own), part);
            }
        }
        settings = self.lights(&bytes[LIGHTS..], settings);
        for (setting, id) in KEY_IDS {
            let target = bytes[PROFILE + KEYS + 3 * usize::from(id)];
            // Makro zostałoby w pamięci i dalej działało obok nowej czynności.
            if !self.has(setting) || target == MACRO {
                continue;
            }
            let target = if target == id { OWN } else { target };
            let targets = self.targets(setting, id).into();
            settings = settings.with(setting, Input::choice(target.into(), &targets));
        }
        settings
    }

    fn change(&self, image: &mut Image, setting: Setting, value: Value) -> Result<(), Error> {
        let bytes = &mut image.bytes;
        if let Some((_, id)) = KEY_IDS.iter().find(|(own, _)| *own == setting) {
            Self::set_key(bytes, *id, byte(value)?);
            return Ok(());
        }
        match (setting, value) {
            (Setting::AutoCalibration, value) => {
                let bit = 1 << (AUTO_CENTRE - 1);
                bytes[ENABLED] = match toggle(value)? {
                    true => bytes[ENABLED] | bit,
                    false => bytes[ENABLED] & !bit,
                };
            }
            (Setting::SleepTime, value) => bytes[SLEEP_TIME] = byte(value)?,
            (Setting::StickResolution, value) => bytes[RESOLUTION] = byte(value)?,
            (Setting::Stick(hand, part), value) => {
                let stick = Stick::of(hand);
                let value = byte(value)?;
                match part {
                    StickPart::Start => bytes[stick.core + 1] = value,
                    StickPart::End => bytes[stick.edge()] = 100 - value.min(100),
                    StickPart::Curve => {
                        bytes[stick.core] = value;
                        bytes[stick.extra] = value;
                        if let Some(points) = PRESETS.get(usize::from(value)) {
                            bytes[stick.core + 2..stick.core + 6].copy_from_slice(points);
                        }
                    }
                    StickPart::Shape => bytes[stick.extra + 10] = value,
                    StickPart::InvertX | StickPart::InvertY => return Err(Error::UnexpectedReply),
                }
                if part != StickPart::Shape {
                    stick.compile(bytes);
                }
            }
            (Setting::Travel(hand, part @ (TravelPart::Start | TravelPart::End)), value) => {
                let place = PROFILE + TRIGGERS + 7 * usize::from(hand == Hand::Right);
                let raw = from_percent(number(value)?, 255) as u8;
                // Punkty krzywej leżą zawsze na końcach zakresu.
                let places = if part == TravelPart::Start {
                    1..4
                } else {
                    4..7
                };
                bytes[place + places.start..place + places.end].fill(raw);
            }
            (Setting::Motor(own @ (Motor::Strong | Motor::Weak)), value) => {
                let place = motor(own);
                let raw = from_percent(number(value)?, 255) as u8;
                if bytes[PROFILE + GRIPS] != 0 {
                    // Wspólny wyłącznik trzymał też drugi silnik.
                    bytes[motor(Motor::Strong)] = 0xff;
                    bytes[motor(Motor::Weak)] = 0xff;
                    bytes[PROFILE + GRIPS] = 0;
                }
                bytes[place] = if raw == 0 { 0xff } else { 0 };
                if raw != 0 {
                    bytes[place + 2] = raw;
                    bytes[place + 1] = bytes[place + 1].min(raw);
                }
            }
            (Setting::Motor(own), value) => bytes[motor(own) + 5] = byte(value)?,
            (Setting::Effect, value) => {
                let mut frames = Frames(&mut bytes[LIGHTS..]);
                let (effect, colour) = (byte(value)?, frames.main());
                if frames.0[8] != effect {
                    frames.draw(effect, colour);
                }
            }
            (Setting::Brightness, value) => bytes[LIGHTS + 6] = byte(value)?,
            (Setting::Speed, value) => {
                let wanted = byte(value)?;
                // Nieznany czas klatki zostaje, dopóki jego poziom się nie zmieni.
                if level(bytes[LIGHTS + 5]) != u32::from(wanted) {
                    bytes[LIGHTS + 5] = pace(wanted);
                }
            }
            (Setting::Colour(1), Value::Colour(colour)) => {
                let mut frames = Frames(&mut bytes[LIGHTS..]);
                if frames.main() != colour {
                    let effect = frames.0[8];
                    frames.draw(effect, colour);
                }
            }
            _ => return Err(Error::UnexpectedReply),
        }
        Ok(())
    }

    fn store(&self, port: &mut dyn Port, now: &Image, wanted: &Image) -> Result<(), Error> {
        let mut talk = self.talk(port);
        let (old, new) = (&now.bytes, &wanted.bytes);
        let bit = 1 << (AUTO_CENTRE - 1);
        if (old[ENABLED] ^ new[ENABLED]) & bit != 0 {
            let is_on = new[ENABLED] & bit != 0;
            talk.ask(FEATURE, &[AUTO_CENTRE, is_on.into()], PATIENCE)?;
        }
        for (command, place) in [(PRECISION, RESOLUTION), (SLEEP, SLEEP_TIME)] {
            if old[place] != new[place] {
                talk.ask(command, &[new[place]], PATIENCE)?;
            }
        }
        let has_profile = old[PROFILE..LIGHTS] != new[PROFILE..LIGHTS];
        let has_lights = old[LIGHTS..] != new[LIGHTS..];
        if !has_profile && !has_lights {
            return Ok(());
        }
        // Zapis trafia do profilu, z którego pad teraz korzysta.
        if talk.active()? != now.slot {
            return Err(Error::ChangedMeanwhile);
        }
        let mut profile = new[PROFILE..LIGHTS].to_vec();
        let place = TAG.start - PROFILE..TAG.end - PROFILE;
        let mut tag = u16::from_le_bytes([old[TAG.start], old[TAG.start + 1]]);
        if has_profile {
            // Nowy znacznik mówi aplikacji Flydigi, że jej kopia jest nieaktualna.
            tag = match tag.wrapping_add(1) {
                0 | u16::MAX => 1,
                tag => tag,
            };
            profile[place].copy_from_slice(&tag.to_le_bytes());
            talk.write_blob(WRITE_PROFILE, now.slot, &profile)?;
        }
        if has_lights {
            talk.write_blob(WRITE_LIGHTS, now.slot, &new[LIGHTS..])?;
        }
        talk.ask(SAVE, &tag.to_le_bytes(), SAVING)?;
        talk.port.pause(SETTLES);
        Ok(())
    }

    fn select(&self, port: &mut dyn Port, number: u8) -> Result<(), Error> {
        let slot = number.checked_sub(1).filter(|slot| *slot < 4);
        let slot = slot.ok_or(Error::Unavailable)?;
        let mut talk = self.talk(port);
        for _ in 0..TRIES {
            talk.ask(SELECT, &[slot], PATIENCE)?;
            talk.port.pause(SETTLES);
            if talk.active()? == slot {
                return Ok(());
            }
        }
        Err(Error::NotConfirmed)
    }

    fn is_same(&self, found: &Image, wanted: &Image) -> bool {
        let rest = |image: &Image| {
            let bytes = &image.bytes;
            (
                image.slot,
                bytes[..TAG.start].to_vec(),
                bytes[TAG.end..].to_vec(),
            )
        };
        rest(found) == rest(wanted)
    }
}

#[cfg(test)]
mod tests {
    use std::cell::RefCell;

    use super::*;
    use crate::protocols::memory::tests::{
        FakePort, Pad, change, every_control_is_saved_alone, read,
    };

    /// Fabryczny profil Apex 5, odczytany z pada przez autorów openflydigi.
    fn factory(layout: [u8; 2]) -> Vec<u8> {
        let mut blob = vec![0xff; PROFILE_SIZE];
        let parts: [(usize, &[u8]); 9] = [
            (0, &layout),
            (2, &[77]),
            (
                STICKS,
                &[0, 0, 63, 63, 127, 127, 127, 0, 0, 63, 63, 127, 127, 127],
            ),
            (
                TRIGGERS,
                &[0, 0, 0, 0, 255, 255, 255, 0, 0, 0, 0, 255, 255, 255],
            ),
            (137, &[0, 12, 0, 4, 25, 20, 0, 0]),
            (GRIPS, &[0, 0, 60, 255, 50, 0, 80, 255, 50]),
            (TRIGGER_MOTORS, &[0, 1, 30, 80, 5, 1, 50, 0]),
            (TRIGGER_MOTORS + 15, &[1, 30, 80, 5, 1, 50, 0]),
            (230, &[0]),
        ];
        for (place, bytes) in parts {
            blob[place..place + bytes.len()].copy_from_slice(bytes);
        }
        for side in 0..2 {
            let extra = [0, 50, 62, 75, 87, 100, 112, 125, 137, 150, 0, 0];
            blob[CURVES + 12 * side..][..12].copy_from_slice(&extra);
        }
        blob
    }

    struct Fake {
        kind: Kind,
        model: u8,
        firmware: u8,
        state: Vec<u8>,
        active: u8,
        profiles: Vec<Vec<u8>>,
        lights: Vec<Vec<u8>>,
        /// To, co zostanie po uśpieniu pada.
        flash: Vec<(Vec<u8>, Vec<u8>)>,
        /// Tyle następnych pytań pad przemilczy.
        silent: usize,
        /// Pad potwierdza zapis przypisań, ale go nie wykonuje.
        loses: bool,
        writes: Vec<u8>,
    }

    impl Fake {
        fn new(kind: Kind) -> RefCell<Self> {
            let (layout, leds, model, firmware) = match kind {
                Kind::Apex5 => ([1, 3], 12, 128, 0x70),
                Kind::Vader5 => ([2, 3], 10, 130, 0x71),
            };
            let mut lights = vec![0, 3, 0, 0, 9, 9, 80, leds, FACTORY, 1];
            lights.resize(LIGHTS_HEAD, 0xff);
            lights.extend((0..usize::from(leds) * 30).map(|n| n as u8));
            RefCell::new(Self {
                kind,
                model,
                firmware,
                state: vec![0xfb, 0x7b, 1, 0, 15, 0, 2, 17],
                active: 0,
                profiles: vec![factory(layout); 4],
                lights: vec![lights.clone(); 4],
                flash: vec![(factory(layout), lights); 4],
                silent: 0,
                loses: false,
                writes: Vec::new(),
            })
        }

        fn reply(&self, command: u8, head: [u8; 2], payload: &[u8]) -> Vec<u8> {
            let mut frame = vec![0x5a, 0xa5, command, head[0], head[1]];
            frame.extend(payload);
            frame.resize(32, 0);
            match self.kind.reports().1 {
                0 => frame,
                id => [&[id], &frame[..]].concat(),
            }
        }

        fn stream(&self, command: u8, slot: u8, blob: &[u8]) -> Vec<Vec<u8>> {
            let parts: Vec<_> = blob.chunks(PACKET).collect();
            let total = parts.len() as u8;
            let send = |(index, part): (usize, &&[u8])| {
                self.reply(command, [total, index as u8], &[&[slot], *part].concat())
            };
            // Radio miesza kolejność.
            parts.iter().enumerate().rev().map(send).collect()
        }
    }

    impl Pad for Fake {
        fn answer(&mut self, report: &[u8]) -> Vec<Vec<u8>> {
            assert_eq!(report.len(), 32);
            assert_eq!(report[..3], [self.kind.reports().0, 0x5a, 0xa5]);
            let (command, length) = (report[3], usize::from(report[4]));
            let sum = report[3..3 + length]
                .iter()
                .fold(0u8, |sum, b| sum.wrapping_add(*b));
            assert_eq!(report[3 + length], sum);
            let payload = report[5..3 + length].to_vec();
            if self.silent > 0 {
                self.silent -= 1;
                return Vec::new();
            }
            let slot = usize::from(self.active);
            match command {
                INFO => {
                    let mut info = vec![0; 20];
                    (info[0], info[6], info[10]) = (self.model, 5, self.firmware);
                    return vec![self.reply(INFO, [1, 0], &info)];
                }
                STATUS => return vec![self.reply(STATUS, [1, 0], &self.state)],
                SLOTS => return vec![self.reply(SLOTS, [1, 0], &[self.active])],
                READ_PROFILE | READ_LIGHTS => {
                    assert_eq!(payload[1], PACKET as u8);
                    // Pytanie o inny profil włączyłoby go w padzie.
                    assert_eq!(payload[0], self.active);
                    let all = if command == READ_PROFILE {
                        &self.profiles
                    } else {
                        &self.lights
                    };
                    return self.stream(command, self.active, &all[slot]);
                }
                SELECT => {
                    self.active = payload[0];
                    let next = usize::from(self.active);
                    (self.profiles[next], self.lights[next]) = self.flash[next].clone();
                }
                FEATURE => {
                    let bit = 1 << (payload[0] - 1);
                    self.state[ENABLED] &= !bit;
                    self.state[ENABLED] |= bit * payload[1];
                }
                PRECISION => self.state[RESOLUTION] = payload[0],
                SLEEP => self.state[SLEEP_TIME] = payload[0],
                0xa4 | 0xa8 => {
                    let size = if command == 0xa4 {
                        42
                    } else {
                        self.lights[slot].len().div_ceil(20)
                    };
                    assert_eq!(payload, [self.active, 0, size as u8, 20]);
                }
                0xa5 | 0xa9 => {
                    let place = usize::from(payload[0]) * PACKET;
                    let blob = match command {
                        0xa5 if self.loses => {
                            return vec![self.reply(command, [1, 0], &payload[..1])];
                        }
                        0xa5 => &mut self.profiles[slot],
                        _ => &mut self.lights[slot],
                    };
                    blob[place..place + payload.len() - 1].copy_from_slice(&payload[1..]);
                    self.writes.push(command);
                }
                SAVE => {
                    self.flash[slot] = (self.profiles[slot].clone(), self.lights[slot].clone());
                    self.writes.push(command);
                }
                other => panic!("polecenie {other:#x}"),
            }
            vec![self.reply(command, [1, 0], &payload[..1])]
        }
    }

    #[test]
    fn the_curve_is_the_one_the_pad_ships_with() {
        let straight = [50, 62, 75, 87, 100, 112, 125, 137, 150];
        assert_eq!(bank(0, 0, PRESETS[0]), straight);
        // Martwa strefa większa od pierwszego punktu nie może odwrócić krzywej.
        let deep = bank(60, 0, PRESETS[0]);
        assert!(deep.is_sorted() && deep[4] < 50 && deep[8] == 150);
        let short = bank(0, 25, PRESETS[0]);
        assert_eq!(short[6], 150);
    }

    #[test]
    fn frames_match_the_captured_request() {
        assert_eq!(frame(3, INFO, &[])[..6], [3, 0x5a, 0xa5, 1, 2, 3]);
        let read = frame(3, READ_PROFILE, &[2, 20]);
        assert_eq!(read[3..8], [0xa3, 4, 2, 20, 0xbd]);
    }

    #[test]
    fn every_control_survives_a_sleep_on_both_pads() {
        for kind in [Kind::Apex5, Kind::Vader5] {
            let pad = Fake::new(kind);
            // Fabrycznej animacji nie da się narysować od nowa.
            let effect = Value::Number(BREATHING.into());
            change(&kind, &pad, &[(Setting::Effect, effect)]).unwrap();
            every_control_is_saved_alone(&kind, &pad);
            let pad = pad.borrow();
            assert_eq!(
                pad.flash[0],
                (pad.profiles[0].clone(), pad.lights[0].clone())
            );
        }
    }

    #[test]
    fn a_dead_zone_is_compiled_into_the_points_the_pad_plays() {
        let pad = Fake::new(Kind::Apex5);
        let start = Setting::Stick(Hand::Right, StickPart::Start);
        change(&Kind::Apex5, &pad, &[(start, Value::Number(20))]).unwrap();
        let pad = pad.borrow();
        let blob = &pad.profiles[0];
        assert_eq!(blob[STICKS + 8], 20);
        assert_eq!(blob[CURVES + 13..CURVES + 22], bank(20, 0, PRESETS[0]));
        // Lewa gałka i pozostałe profile zostają bez zmian.
        assert_eq!(
            blob[CURVES..CURVES + 12],
            factory([1, 3])[CURVES..CURVES + 12]
        );
        assert_eq!(pad.profiles[1], factory([1, 3]));
        // Znacznik profilu jest nowy i nigdy nie udaje fabrycznego.
        assert_eq!(blob[225..227], [1, 0]);
    }

    #[test]
    fn a_light_change_leaves_the_profile_alone() {
        let pad = Fake::new(Kind::Vader5);
        let colour = Value::Colour(Rgb(255, 0, 0));
        let changes = [
            (Setting::Effect, Value::Number(STEADY.into())),
            (Setting::Colour(1), colour),
        ];
        let settings = change(&Kind::Vader5, &pad, &changes).unwrap();
        assert_eq!(settings.value(Setting::Colour(1)), Some(colour));
        let pad = pad.borrow();
        assert!(!pad.writes.contains(&0xa5) && pad.writes.contains(&SAVE));
        let lights = &pad.lights[0];
        assert_eq!(lights[2..5], [0, 0, 0]);
        assert_eq!(lights[20..23], [255, 0, 0]);
        assert_eq!(lights[47..50], [255, 0, 0]);
        assert!(lights[50..].iter().all(|byte| *byte == 0));
    }

    #[test]
    fn macros_and_turbo_stay_as_they_were() {
        let pad = Fake::new(Kind::Apex5);
        let place = |id: usize| KEYS + 3 * id;
        pad.borrow_mut().profiles[0][place(18)] = MACRO;
        pad.borrow_mut().profiles[0][place(5)..place(6)].copy_from_slice(&[5, 1, 15]);
        let settings = read(&Kind::Apex5, &pad);
        assert_eq!(settings.value(Setting::PadExtra(Extra::M1)), None);
        let east = Setting::PadButton(Button::East);
        assert_eq!(settings.number(east), Some(OWN.into()));
        change(&Kind::Apex5, &pad, &[(east, Value::Number(7))]).unwrap();
        assert_eq!(pad.borrow().profiles[0][place(5)..place(6)], [7, 1, 15]);
        change(&Kind::Apex5, &pad, &[(east, Value::Number(OWN.into()))]).unwrap();
        assert_eq!(pad.borrow().profiles[0][place(5)..place(6)], [5, 1, 15]);
    }

    #[test]
    fn a_muted_motor_does_not_wake_the_other_one() {
        let pad = Fake::new(Kind::Apex5);
        pad.borrow_mut().profiles[0][GRIPS] = 0xff;
        let of = |settings: &Settings, own| settings.number(Setting::Motor(own));
        let settings = read(&Kind::Apex5, &pad);
        assert_eq!(of(&settings, Motor::Strong), Some(0));
        let weak = (Setting::Motor(Motor::Weak), Value::Number(20));
        let settings = change(&Kind::Apex5, &pad, &[weak]).unwrap();
        assert_eq!(of(&settings, Motor::Weak), Some(20));
        assert_eq!(of(&settings, Motor::Strong), Some(0));
        // Dolna granica ustępuje górnej.
        assert_eq!(pad.borrow().profiles[0][GRIPS + 5..GRIPS + 8], [0, 51, 51]);
    }

    #[test]
    fn another_profile_is_shown_only_when_the_pad_switched() {
        let pad = Fake::new(Kind::Vader5);
        Kind::Vader5.select(&mut FakePort::new(&pad), 3).unwrap();
        let settings = read(&Kind::Vader5, &pad);
        assert_eq!(settings.profiles.unwrap().active, 3);
        assert_eq!(
            Kind::Vader5.select(&mut FakePort::new(&pad), 5),
            Err(Error::Unavailable)
        );
    }

    #[test]
    fn lost_packets_are_asked_for_again() {
        let pad = Fake::new(Kind::Apex5);
        pad.borrow_mut().silent = 2;
        read(&Kind::Apex5, &pad);
        pad.borrow_mut().loses = true;
        let before = read(&Kind::Apex5, &pad);
        let paddle = (Setting::PadExtra(Extra::M2), Value::Number(4));
        let result = change(&Kind::Apex5, &pad, &[paddle]);
        assert_eq!(result, Err(Error::NotConfirmed));
        assert_eq!(read(&Kind::Apex5, &pad), before);
    }

    #[test]
    fn unknown_models_firmware_and_layouts_are_left_alone() {
        let load = |edit: &dyn Fn(&mut Fake)| {
            let pad = Fake::new(Kind::Vader5);
            edit(&mut pad.borrow_mut());
            let found = Kind::Vader5.load(&mut FakePort::new(&pad));
            assert!(pad.borrow().writes.is_empty());
            found.err()
        };
        assert_eq!(load(&|_| {}), None);
        assert_eq!(load(&|pad| pad.model = 128), Some(Error::OtherModel));
        assert_eq!(load(&|pad| pad.firmware = 0x72), Some(Error::OtherModel));
        assert_eq!(load(&|pad| pad.profiles[0][0] = 3), Some(Error::OtherModel));
        assert_eq!(load(&|pad| pad.lights[0][7] = 0), Some(Error::OtherModel));
        assert_eq!(load(&|pad| pad.active = 4), Some(Error::UnexpectedReply));
    }
}
