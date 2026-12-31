//! Ustawienia GameSir Cyclone 2 i G7 Pro 8K PC: cztery profile po kilkaset
//! bajtów i osobny zapis świateł, czytane i zapisywane po adresie. Układ danych
//! pochodzi z gamesir-cyclone2-linux i deadband (oba MIT), opis:
//! docs/review-pads.md.
//!
//! Pad zapamiętuje każdy zapis od razu i przyjmuje go tylko do profilu,
//! z którego właśnie korzysta.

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

use super::memory::{self, Image, Memory, byte, number, toggle};

const OUT: u8 = 0x0f;
const ANSWER: u8 = 0x10;
const STATE: u8 = 0x12;

const WRITE: u8 = 3;
const READ: u8 = 4;
const READ_REPLY: u8 = 5;
const DONE: u8 = 6;
const SELECT: u8 = 7;
const CURRENT: u8 = 11;
const CURRENT_REPLY: u8 = 12;
const HEARTBEAT: u8 = 0xf2;

const TRIES: usize = 10;
const PATIENCE: Duration = Duration::from_millis(200);
/// Polecenia wysłane jedno za drugim pad gubi bez śladu.
const SPACING: Duration = Duration::from_millis(20);
const SETTLES: Duration = Duration::from_millis(200);
const READ_SIZE: usize = 56;
const WRITE_SIZE: usize = 48;

/// Ten numer profilu oznacza światła.
const LIGHTS_BANK: u8 = 0x20;
/// Kopia w programie: profil pod swoimi adresami, a za nim światła.
const LIGHTS: usize = 0x400;
const SIZE: usize = LIGHTS + 0x280;

const GRIPS: usize = 0x20;
const DIAGONALS: usize = 0x2b;
const RATE: usize = 0x2e;
const RESOLUTION: usize = 0x30;

const DISABLED: u8 = 0xff;
const LINEAR: [u8; 6] = [0x28, 0x29, 0x80, 0x80, 0xd7, 0xd6];
const SLOW: [u8; 6] = [0x5e, 0x17, 0xb0, 0x4f, 0xe8, 0xa1];
const S_SHAPE: [u8; 6] = [0x28, 0x4d, 0x80, 0x80, 0xd7, 0xb3];
const PRESETS: [[u8; 6]; 3] = [LINEAR, SLOW, S_SHAPE];
const CUSTOM: u8 = 3;
const HAIR_OFF: [u8; 3] = [0, 10, 90];
const HAIR_ON: [u8; 3] = [0x81, 1, 100];

const SLEEP: [(u32, &str); 4] = [(1, "1 min"), (5, "5 min"), (10, "10 min"), (20, "20 min")];

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Cyclone2,
    G7Pro8k,
}

/// Przycisk, miejsce jego przypisania i kod, którym oznacza go pad.
type Key = (Setting, usize, u8);

const fn key(button: Button, place: usize, code: u8) -> Key {
    (Setting::PadButton(button), place, code)
}

const fn extra(button: Extra, place: usize, code: u8) -> Key {
    (Setting::PadExtra(button), place, code)
}

const COMMON: [Key; 14] = [
    key(Button::Up, 0x42, 1),
    key(Button::Down, 0x49, 2),
    key(Button::Left, 0x50, 3),
    key(Button::Right, 0x57, 4),
    key(Button::LeftShoulder, 0x5e, 5),
    key(Button::RightShoulder, 0x65, 6),
    key(Button::LeftStick, 0x6c, 7),
    key(Button::RightStick, 0x73, 8),
    key(Button::South, 0x7a, 9),
    key(Button::East, 0x81, 10),
    key(Button::West, 0x88, 11),
    key(Button::North, 0x8f, 12),
    key(Button::Capture, 0xab, 16),
    extra(Extra::L4, 0xb2, 17),
];
const CYCLONE_KEYS: [Key; 5] = [
    key(Button::Select, 0x9d, 14),
    key(Button::Start, 0xa4, 15),
    extra(Extra::R4, 0x151, 18),
    key(Button::LeftTrigger, 0x1f5, 19),
    key(Button::RightTrigger, 0x211, 20),
];
const G7_KEYS: [Key; 3] = [
    extra(Extra::R4, 0x15b, 18),
    extra(Extra::L5, 0x204, 0x1f),
    extra(Extra::R5, 0x2ad, 0x20),
];
/// To, co gra rozumie, razem z przyciskiem Home.
const TARGETS: [(Button, u8); 18] = [
    (Button::South, 9),
    (Button::East, 10),
    (Button::West, 11),
    (Button::North, 12),
    (Button::Up, 1),
    (Button::Down, 2),
    (Button::Left, 3),
    (Button::Right, 4),
    (Button::LeftShoulder, 5),
    (Button::RightShoulder, 6),
    (Button::LeftTrigger, 19),
    (Button::RightTrigger, 20),
    (Button::LeftStick, 7),
    (Button::RightStick, 8),
    (Button::Select, 14),
    (Button::Start, 15),
    (Button::Home, 13),
    (Button::Capture, 16),
];

fn ask(
    port: &mut dyn Port,
    request: &[u8],
    accept: &dyn Fn(&[u8]) -> bool,
) -> Result<Vec<u8>, Error> {
    let mut report = [&[OUT], request].concat();
    report.resize(64, 0);
    for _ in 0..TRIES {
        port.send_output(&report)?;
        let reply = port.matching(ANSWER, PATIENCE, accept)?;
        port.pause(SPACING);
        match reply {
            // Jedynka znaczy „jestem zajęty, powtórz”.
            Some(reply) if reply[1..3] == [DONE, 1] => {}
            Some(reply) => return Ok(reply),
            None => {}
        }
    }
    Err(Error::Asleep)
}

fn confirmed(port: &mut dyn Port, request: &[u8]) -> Result<(), Error> {
    let is_done = |data: &[u8]| data.len() >= 3 && data[1] == DONE;
    ask(port, request, &is_done).map(|_| ())
}

fn current(port: &mut dyn Port) -> Result<u8, Error> {
    let is_reply = |data: &[u8]| data.len() >= 3 && data[1] == CURRENT_REPLY;
    match ask(port, &[CURRENT], &is_reply)?[2] {
        number @ 1..=4 => Ok(number),
        _ => Err(Error::UnexpectedReply),
    }
}

fn read(port: &mut dyn Port, bank: u8, places: Range<usize>, into: &mut [u8]) -> Result<(), Error> {
    for start in places.clone().step_by(READ_SIZE) {
        let length = READ_SIZE.min(places.end - start);
        let head = [bank, (start >> 8) as u8, start as u8, length as u8];
        let is_reply =
            |data: &[u8]| data.len() >= 6 + length && data[1] == READ_REPLY && data[2..6] == head;
        let reply = ask(port, &[&[READ], &head[..]].concat(), &is_reply)?;
        into[start..start + length].copy_from_slice(&reply[6..6 + length]);
    }
    Ok(())
}

fn write(port: &mut dyn Port, bank: u8, old: &[u8], new: &[u8]) -> Result<(), Error> {
    for run in memory::differences(old, new, 1) {
        for start in run.clone().step_by(WRITE_SIZE) {
            let part = &new[start..run.end.min(start + WRITE_SIZE)];
            let head = [
                WRITE,
                bank,
                (start >> 8) as u8,
                start as u8,
                part.len() as u8,
            ];
            confirmed(port, &[&head, part].concat())?;
        }
    }
    Ok(())
}

/// Poziom i ładowanie. Pad podaje je w raporcie stanu, a wysyła go dopiero
/// wtedy, gdy program się odezwie.
pub fn charge(port: &mut dyn Port, kind: Kind) -> Result<(u8, bool), Error> {
    let mut report = vec![OUT, HEARTBEAT];
    report.resize(64, 0);
    for _ in 0..3 {
        port.send_output(&report)?;
        let state = port.matching(STATE, PATIENCE * 2, &|data| {
            data.len() >= 37 && data[0] == STATE
        })?;
        if let Some(state) = state {
            // Część wydań G7 Pro zaznacza ładowanie tylko w drugim miejscu.
            let is_charging = state[35] & 1 != 0 || kind == Kind::G7Pro8k && state[30] & 0x10 != 0;
            return Ok((state[36], is_charging));
        }
    }
    Err(Error::Asleep)
}

/// Klatki animacji Cyclone 2. Pięć diod każdej leży w kolejności: lewy uchwyt,
/// prawy uchwyt, nieużywana, profil i Home.
mod frames {
    use super::Rgb;

    pub const SIZE: usize = 124;
    const HEAD: usize = 4;
    const LEDS: usize = 5;
    /// Tak pad oznacza animację złożoną z klatek.
    const KEYFRAMES: u8 = 5;

    pub const DARK: u8 = 0;
    pub const STEADY: u8 = 1;
    pub const RAINBOW: u8 = 2;
    pub const FLOW: u8 = 3;
    pub const PULSE: u8 = 4;
    /// Animacja ułożona w aplikacji GameSir.
    pub const OTHER: u8 = 99;

    const RED: u32 = 0xff_0000;
    const BLUE: u32 = 0x00_00ff;
    const GREEN: u32 = 0x00_ff00;
    const RAINBOW_COLOURS: [u32; 8] = [
        RED, 0xff_a500, 0xff_ff00, GREEN, 0x00_ffff, BLUE, 0xff_00ff, RED,
    ];
    const FLOW_FRAMES: [[u32; LEDS]; 5] = [
        [GREEN, 0xff_ff00, BLUE, RED, RED],
        [BLUE, 0x00_ff80, RED, 0xff_8000, 0xff_ff00],
        [0x80_0080, BLUE, 0xff_80ff, 0xff_ff00, GREEN],
        [RED, RED, 0x80_8000, 0x14_ff01, BLUE],
        [RED, 0x80_8000, 0x00_8000, 0x00_0fff, 0xff_0080],
    ];
    const PULSE_FRAMES: [[u32; LEDS]; 2] = [
        [0x80_00ff, 0x80_00ff, RED, 0xff_00c8, RED],
        [0x00_80ff, 0x00_80ff, 0, 0x00_80ff, 0],
    ];

    /// Klatki efektu i jego fabryczne tempo.
    fn drawing(effect: u8, colour: Rgb) -> Option<(Vec<[u32; LEDS]>, u8)> {
        let Rgb(red, green, blue) = colour;
        Some(match effect {
            DARK => (vec![[0; LEDS]], 10),
            STEADY => (vec![[u32::from_be_bytes([0, red, green, blue]); LEDS]], 10),
            RAINBOW => (RAINBOW_COLOURS.map(|colour| [colour; LEDS]).to_vec(), 10),
            FLOW => (FLOW_FRAMES.to_vec(), 17),
            PULSE => (PULSE_FRAMES.to_vec(), 5),
            _ => return None,
        })
    }

    fn bytes(frames: &[[u32; LEDS]]) -> Vec<u8> {
        let colours = frames.as_flattened().iter();
        colours
            .flat_map(|colour| colour.to_be_bytes()[1..].to_vec())
            .collect()
    }

    pub fn first(record: &[u8]) -> Rgb {
        Rgb(record[HEAD], record[HEAD + 1], record[HEAD + 2])
    }

    pub fn effect(record: &[u8]) -> u8 {
        let is = |effect: &u8| {
            let (frames, _) = drawing(*effect, first(record)).expect("znany efekt");
            let drawn = bytes(&frames);
            usize::from(record[0]) == frames.len() && record[HEAD..HEAD + drawn.len()] == drawn
        };
        let mut all = [DARK, STEADY, RAINBOW, FLOW, PULSE].into_iter();
        all.find(is).unwrap_or(OTHER)
    }

    pub fn draw(record: &mut [u8], effect: u8, colour: Rgb) {
        let Some((frames, speed)) = drawing(effect, colour) else {
            return;
        };
        record[0] = frames.len() as u8;
        record[1] = KEYFRAMES;
        record[2] = super::FASTEST - speed;
        record[HEAD..].fill(0);
        let drawn = bytes(&frames);
        record[HEAD..HEAD + drawn.len()].copy_from_slice(&drawn);
    }
}

const FASTEST: u8 = 20;
const STANDBY: usize = LIGHTS + 627;

/// Światła G7 Pro 8K: pierścień z czterech ćwiartek, osobny dla każdego
/// profilu, i kilka ustawień wspólnych.
const RING: usize = 0x20;
const QUARTERS: usize = 12;
const RING_USED: usize = 0x1c;
const RING_SHARED: Range<usize> = 0xa0..0xa4;
const RING_SLEEP: usize = LIGHTS + 0xa1;

fn ring(slot: u8) -> usize {
    LIGHTS + RING * usize::from(slot - 1)
}

/// Pierścień zna tylko odcień w stopniach i nasycenie w procentach.
fn to_ring(Rgb(red, green, blue): Rgb) -> [u8; 3] {
    let [r, g, b] = [red, green, blue].map(f32::from);
    let (most, least) = (r.max(g).max(b), r.min(g).min(b));
    let span = most - least;
    let sixth = match span {
        0. => 0.,
        _ if most == r => ((g - b) / span).rem_euclid(6.),
        _ if most == g => (b - r) / span + 2.,
        _ => (r - g) / span + 4.,
    };
    let saturation = if most == 0. { 0. } else { 100. * span / most };
    let of = |hue: u16, saturation: u8| {
        let [high, low] = hue.to_be_bytes();
        [high, low, saturation]
    };
    let (hue, saturation) = ((sixth * 60.).round() as u16 % 360, saturation.round() as u8);
    let nearest = of(hue, saturation);
    // Kilka par daje ten sam kolor. Kolor odczytany z pada ma zostać ten sam.
    let close = saturation.saturating_sub(1)..=(saturation + 1).min(100);
    let all = close.flat_map(|saturation| (0..360).map(move |hue| of(hue, saturation)));
    [nearest]
        .into_iter()
        .chain(all)
        .find(|place| from_ring(place) == Rgb(red, green, blue))
        .unwrap_or(nearest)
}

fn from_ring(quarter: &[u8]) -> Rgb {
    let hue = u16::from_be_bytes([quarter[0], quarter[1]]);
    let saturation = f32::from(quarter[2].min(100)) / 100.;
    Rgb(255, 255, 255).mix(Rgb::hue(f32::from(hue) / 360.), saturation)
}

/// Miejsca gałek i spustów. Prawa strona leży zawsze o stały krok dalej.
struct Analog {
    /// Martwa strefa w dziesiątych procenta i dwóch bajtach.
    is_fine: bool,
    shape: usize,
    stick: Range<usize>,
    stick_step: usize,
    trigger: Range<usize>,
    trigger_step: usize,
    hair: usize,
}

impl Kind {
    fn analog(self) -> Analog {
        match self {
            Self::Cyclone2 => Analog {
                is_fine: false,
                shape: 0x227,
                stick: 0x229..0x22a,
                stick_step: 0x20,
                trigger: 0x1f1..0x1f2,
                trigger_step: 0x1c,
                hair: 0x1fa,
            },
            Self::G7Pro8k => Analog {
                is_fine: true,
                shape: 0x395,
                stick: 0x397..0x399,
                stick_step: 0x24,
                trigger: 0x357..0x359,
                trigger_step: 0x20,
                hair: 0x364,
            },
        }
    }

    /// Części profilu, które program zna. Makr i czujnika ruchu nie rusza.
    fn parts(self) -> &'static [Range<usize>] {
        match self {
            Self::Cyclone2 => &[0x20..0xb8, 0x151..0x157, 0x1f0..0x267],
            Self::G7Pro8k => &[
                0x20..0xb8,
                0x15b..0x161,
                0x204..0x20a,
                0x2ad..0x2b3,
                0x356..0x3dc,
            ],
        }
    }

    fn light_parts(self, slot: u8) -> Vec<Range<usize>> {
        const WHOLE: Range<usize> = 0..635;
        match self {
            Self::Cyclone2 => vec![WHOLE],
            Self::G7Pro8k => {
                let own = ring(slot) - LIGHTS;
                vec![own..own + RING_USED, RING_SHARED]
            }
        }
    }

    fn keys(self) -> impl Iterator<Item = Key> {
        let rest: &[Key] = match self {
            Self::Cyclone2 => &CYCLONE_KEYS,
            Self::G7Pro8k => &G7_KEYS,
        };
        COMMON.into_iter().chain(rest.iter().copied())
    }

    fn rates(self) -> &'static [(u32, &'static str)] {
        const ALL: [(u32, &str); 6] = [
            (0, "250 Hz"),
            (1, "500 Hz"),
            (2, "1000 Hz"),
            (3, "2000 Hz"),
            (4, "4000 Hz"),
            (5, "8000 Hz"),
        ];
        match self {
            Self::Cyclone2 => &ALL[..3],
            Self::G7Pro8k => &ALL,
        }
    }

    fn sleep(self) -> usize {
        match self {
            Self::Cyclone2 => STANDBY,
            Self::G7Pro8k => RING_SLEEP,
        }
    }

    /// Początek i koniec zakresu gałki albo spustu.
    fn limits(self, setting: Setting) -> Option<Range<usize>> {
        let analog = self.analog();
        let (places, step, hand) = match setting {
            Setting::Stick(hand, _) => (analog.stick, analog.stick_step, hand),
            Setting::Travel(hand, _) => (analog.trigger, analog.trigger_step, hand),
            _ => return None,
        };
        let moved = if hand == Hand::Right { step } else { 0 };
        Some(places.start + moved..places.end + moved)
    }

    fn limit(self, bytes: &[u8], place: usize) -> u32 {
        match self.analog().is_fine {
            true => (u32::from(bytes[place]) * 256 + u32::from(bytes[place + 1]) + 5) / 10,
            false => bytes[place].into(),
        }
    }

    fn set_limit(self, bytes: &mut [u8], place: usize, percent: u32) {
        if self.analog().is_fine {
            let tenths = (percent * 10) as u16;
            bytes[place..place + 2].copy_from_slice(&tenths.to_be_bytes());
        } else {
            bytes[place] = percent as u8;
        }
    }

    /// Miejsca, które Cyclone 2 trzyma po stronie danej gałki.
    fn stick_place(self, hand: Hand, place: usize) -> usize {
        let analog = self.analog();
        let step = if hand == Hand::Right {
            analog.stick_step
        } else {
            0
        };
        place + step
    }

    fn hair(self, hand: Hand) -> usize {
        let analog = self.analog();
        let step = if hand == Hand::Right {
            analog.trigger_step
        } else {
            0
        };
        analog.hair + step
    }

    /// Nieznany układ rozpoznajemy po wartościach, których pad nigdy nie ma.
    fn is_known(self, image: &Image) -> bool {
        let bytes = &image.bytes;
        let ranges = Hand::ALL.into_iter().flat_map(|hand| {
            [
                Setting::Stick(hand, StickPart::Start),
                Setting::Travel(hand, TravelPart::Start),
            ]
        });
        let has_ranges = ranges
            .filter_map(|setting| self.limits(setting))
            .all(|places| {
                let (start, end) = (
                    self.limit(bytes, places.start),
                    self.limit(bytes, places.end),
                );
                start < end && end <= 100
            });
        let has_shapes = Hand::ALL
            .into_iter()
            .all(|hand| bytes[self.stick_place(hand, self.analog().shape)] <= 1);
        let has_lights = match self {
            Self::Cyclone2 => {
                bytes[LIGHTS] <= 4 && {
                    let record = &bytes[animation(bytes)];
                    (1..=8).contains(&record[0]) && record[2] <= FASTEST && record[3] <= 100
                }
            }
            Self::G7Pro8k => bytes[ring(image.slot) + 1] <= 100,
        };
        let has_rate = usize::from(bytes[RATE]) < self.rates().len();
        has_ranges && has_shapes && has_lights && has_rate
    }

    fn targets(self, setting: Setting, own: u8) -> Vec<Choice> {
        let mut all: Vec<_> = TARGETS
            .iter()
            .map(|&(button, code)| Choice {
                value: code.into(),
                label: button.label(Marks::Letters),
            })
            .collect();
        // Dodatkowy przycisk bez zmiany nic nie znaczy dla gry.
        let is_extra = matches!(setting, Setting::PadExtra(_));
        let nothing = if is_extra { own } else { DISABLED };
        all.push(Choice {
            value: nothing.into(),
            label: t!("device.key.disabled"),
        });
        all
    }
}

/// Miejsce animacji, którą pad teraz odtwarza.
fn animation(bytes: &[u8]) -> Range<usize> {
    let start = LIGHTS + 1 + frames::SIZE * usize::from(bytes[LIGHTS].min(4));
    start..start + frames::SIZE
}

const CURVE: usize = 0x22e;
const INVERT_X: usize = 0x23b;
/// Kod, którego nie ma żaden przycisk: skrót z kilku klawiszy albo nieznana
/// czynność. Pokazujemy ją jako „Inne”.
const UNKNOWN: u32 = 0x100;

impl Memory for Kind {
    fn load(&self, port: &mut dyn Port) -> Result<Image, Error> {
        let slot = current(port)?;
        let mut bytes = vec![0; SIZE];
        for part in self.parts() {
            read(port, slot, part.clone(), &mut bytes)?;
        }
        for part in self.light_parts(slot) {
            read(port, LIGHTS_BANK, part, &mut bytes[LIGHTS..])?;
        }
        if current(port)? != slot {
            return Err(Error::ChangedMeanwhile);
        }
        let image = Image { slot, bytes };
        match self.is_known(&image) {
            true => Ok(image),
            false => Err(Error::OtherModel),
        }
    }

    fn describe(&self, image: &Image) -> Settings {
        let bytes = &image.bytes;
        let mut settings = Settings::new(Storage::Device, Origin::Device);
        settings.profiles = Some(Profiles {
            active: image.slot,
            count: 4,
        });
        if self.leaves() {
            settings.notice = Some(t!("pad.notice.reconnects"));
        }
        let of = |place: usize, options: &[(u32, &'static str)]| {
            Input::choice(bytes[place].into(), &Choice::list(options))
        };
        let sleep: Vec<_> = SLEEP.into_iter().chain([(0, t!("device.off"))]).collect();
        settings = settings
            .with(Setting::PollingRate, of(RATE, self.rates()))
            .with(Setting::SleepTime, of(self.sleep(), &sleep))
            .with(
                Setting::Motor(Motor::Strong),
                memory::percent(bytes[GRIPS].into()),
            )
            .with(
                Setting::Motor(Motor::Weak),
                memory::percent(bytes[GRIPS + 1].into()),
            );
        match self {
            Self::Cyclone2 => {
                let is_locked = Input::Toggle(bytes[DIAGONALS] & 1 != 0);
                settings = settings.with(Setting::NoDiagonals, is_locked);
            }
            Self::G7Pro8k => {
                let bits = [
                    (0, "12 bit"),
                    (1, "11 bit"),
                    (2, "10 bit"),
                    (3, "9 bit"),
                    (4, "8 bit"),
                ];
                settings = settings.with(Setting::StickResolution, of(RESOLUTION, &bits));
            }
        }
        for hand in Hand::ALL {
            let stick = |part| Setting::Stick(hand, part);
            let travel = |part| Setting::Travel(hand, part);
            let shapes = [(0, t!("pad.shape.round")), (1, t!("pad.shape.raw"))];
            let shape = self.stick_place(hand, self.analog().shape);
            settings = settings
                .with(stick(StickPart::Shape), of(shape, &shapes))
                .with(
                    travel(TravelPart::Hair),
                    Input::Toggle(bytes[self.hair(hand)] & 0x80 != 0),
                );
            for (start, end) in [
                (stick(StickPart::Start), stick(StickPart::End)),
                (travel(TravelPart::Start), travel(TravelPart::End)),
            ] {
                let places = self.limits(start).expect("gałka albo spust");
                settings = settings
                    .with(start, memory::start(self.limit(bytes, places.start)))
                    .with(end, memory::end(self.limit(bytes, places.end)));
            }
            if *self == Self::Cyclone2 {
                let curve = self.stick_place(hand, CURVE);
                let mut curves = vec![
                    (0, t!("pad.curve.linear")),
                    (1, t!("pad.curve.slow")),
                    (2, t!("pad.curve.s")),
                ];
                if bytes[curve] == CUSTOM {
                    curves.push((CUSTOM.into(), t!("pad.curve.own")));
                }
                let invert = self.stick_place(hand, INVERT_X);
                settings = settings
                    .with(stick(StickPart::Curve), of(curve, &curves))
                    .with(
                        stick(StickPart::InvertX),
                        Input::Toggle(bytes[invert] & 1 != 0),
                    )
                    .with(
                        stick(StickPart::InvertY),
                        Input::Toggle(bytes[invert + 1] & 1 != 0),
                    );
            }
        }
        for (setting, place, own) in self.keys() {
            let is_extra = matches!(setting, Setting::PadExtra(_));
            // Makro przycisku działałoby dalej obok nowej czynności.
            if is_extra && bytes[place + 5] & 1 != 0 {
                continue;
            }
            let record: [u8; 4] = std::array::from_fn(|n| bytes[place + n]);
            let target = match record {
                [on, ..] if on & 1 == 0 => own.into(),
                [_, DISABLED, 0, 0] if is_extra => own.into(),
                [_, code, 0, 0] => code.into(),
                [_, code, ..] => UNKNOWN + u32::from(code),
            };
            let targets = self.targets(setting, own).into();
            settings = settings.with(setting, Input::choice(target, &targets));
        }
        match self {
            Self::Cyclone2 => self.describe_frames(&bytes[animation(bytes)], settings),
            Self::G7Pro8k => {
                let place = ring(image.slot);
                self.describe_ring(&bytes[place..place + RING_USED], settings)
            }
        }
    }

    fn change(&self, image: &mut Image, setting: Setting, value: Value) -> Result<(), Error> {
        let slot = image.slot;
        let bytes = &mut image.bytes;
        if let Some((_, place, own)) = self.keys().find(|(known, ..)| *known == setting) {
            let code = byte(value)?;
            let is_paddle = *self == Self::G7Pro8k && matches!(setting, Setting::PadExtra(_));
            // Fabryczny G7 Pro ma w tylnych przyciskach ich własny kod.
            let record = match code == own && !is_paddle {
                true => [0; 4],
                false => [1, code, 0, 0],
            };
            bytes[place..place + 4].copy_from_slice(&record);
            return Ok(());
        }
        match (setting, value) {
            (Setting::PollingRate, value) => bytes[RATE] = byte(value)?,
            (Setting::StickResolution, value) => bytes[RESOLUTION] = byte(value)?,
            (Setting::SleepTime, value) => bytes[self.sleep()] = byte(value)?,
            (Setting::NoDiagonals, value) => bytes[DIAGONALS] = toggle(value)?.into(),
            (Setting::Motor(Motor::Strong), value) => bytes[GRIPS] = byte(value)?,
            (Setting::Motor(Motor::Weak), value) => bytes[GRIPS + 1] = byte(value)?,
            (Setting::Travel(hand, TravelPart::Hair), value) => {
                let block = if toggle(value)? { HAIR_ON } else { HAIR_OFF };
                let place = self.hair(hand);
                bytes[place..place + 3].copy_from_slice(&block);
            }
            (
                Setting::Stick(_, StickPart::Start | StickPart::End)
                | Setting::Travel(_, TravelPart::Start | TravelPart::End),
                value,
            ) => {
                let places = self.limits(setting).expect("gałka albo spust");
                let is_start = matches!(
                    setting,
                    Setting::Stick(_, StickPart::Start) | Setting::Travel(_, TravelPart::Start)
                );
                let place = if is_start { places.start } else { places.end };
                self.set_limit(bytes, place, number(value)?);
                if *self == Self::Cyclone2 {
                    // Bez tej jedynki pad nie bierze martwej strefy pod uwagę.
                    bytes[places.start - 1] = 1;
                }
            }
            (Setting::Stick(hand, StickPart::Shape), value) => {
                bytes[self.stick_place(hand, self.analog().shape)] = byte(value)?;
            }
            (Setting::Stick(hand, StickPart::Curve), value) if *self == Self::Cyclone2 => {
                let place = self.stick_place(hand, CURVE);
                let curve = byte(value)?;
                if let Some(points) = PRESETS.get(usize::from(curve)) {
                    bytes[place - 1..place + 4].copy_from_slice(&[1, curve, 100, 0, 0]);
                    bytes[place + 4..place + 10].copy_from_slice(points);
                }
            }
            (Setting::Stick(hand, part @ (StickPart::InvertX | StickPart::InvertY)), value)
                if *self == Self::Cyclone2 =>
            {
                let place = self.stick_place(hand, INVERT_X);
                bytes[place - 1] = 1;
                bytes[place + usize::from(part == StickPart::InvertY)] = toggle(value)?.into();
            }
            _ => return self.change_lights(slot, bytes, setting, value),
        }
        Ok(())
    }

    fn store(&self, port: &mut dyn Port, now: &Image, wanted: &Image) -> Result<(), Error> {
        if current(port)? != now.slot {
            return Err(Error::ChangedMeanwhile);
        }
        let (old, new) = (&now.bytes, &wanted.bytes);
        write(port, LIGHTS_BANK, &old[LIGHTS..], &new[LIGHTS..])?;
        // Nowa częstotliwość rozłącza pada, więc idzie na końcu.
        let mut last = new[..LIGHTS].to_vec();
        last[RATE] = old[RATE];
        write(port, now.slot, &old[..LIGHTS], &last)?;
        write(port, now.slot, &last, &new[..LIGHTS])
    }

    fn select(&self, port: &mut dyn Port, number: u8) -> Result<(), Error> {
        if !(1..=4).contains(&number) {
            return Err(Error::Unavailable);
        }
        confirmed(port, &[SELECT, number])?;
        for _ in 0..TRIES {
            if current(port)? == number {
                port.pause(SETTLES);
                return Ok(());
            }
            port.pause(PATIENCE);
        }
        Err(Error::NotConfirmed)
    }

    fn reconnects(&self, now: &Image, wanted: &Image) -> bool {
        self.leaves() && now.bytes[RATE] != wanted.bytes[RATE]
    }

    fn leaves(&self) -> bool {
        *self == Self::G7Pro8k
    }
}

impl Kind {
    fn describe_frames(self, record: &[u8], mut settings: Settings) -> Settings {
        let effect = frames::effect(record);
        let names = [
            (frames::DARK.into(), t!("device.light.off")),
            (frames::STEADY.into(), t!("device.light.static")),
            (frames::RAINBOW.into(), t!("pad.light.rainbow")),
            (frames::FLOW.into(), t!("device.light.flow")),
            (frames::PULSE.into(), t!("pad.light.pulse")),
        ];
        let effects = Input::choice(effect.into(), &Choice::list(&names));
        settings = settings.with(Setting::Effect, effects);
        if effect != frames::DARK {
            settings = settings.with(Setting::Brightness, memory::percent(record[3].into()));
        }
        if effect == frames::STEADY {
            let colour = Input::Colour(frames::first(record));
            return settings.with(Setting::Colour(1), colour);
        }
        if effect != frames::DARK {
            let speed = u32::from(FASTEST - record[2]);
            let speed = Input::range(speed, 0..=FASTEST.into(), 1, Unit::Level);
            settings = settings.with(Setting::Speed, speed);
        }
        settings
    }

    fn describe_ring(self, record: &[u8], mut settings: Settings) -> Settings {
        const STEADY: u8 = 1;
        let names = [
            (0, t!("device.light.off")),
            (STEADY.into(), t!("device.light.static")),
            (4, t!("device.light.spectrum")),
            (3, t!("pad.light.rainbow")),
        ];
        let effects = Input::choice(record[0].into(), &Choice::list(&names));
        settings = settings.with(Setting::Effect, effects);
        if record[0] != 0 {
            settings = settings.with(Setting::Brightness, memory::percent(record[1].into()));
        }
        if record[0] == STEADY {
            for (number, quarter) in (1..).zip(record[QUARTERS..].as_chunks::<4>().0) {
                let colour = Input::Colour(from_ring(quarter));
                settings = settings.with(Setting::Colour(number), colour);
            }
        }
        settings
    }

    fn change_lights(
        self,
        slot: u8,
        bytes: &mut [u8],
        setting: Setting,
        value: Value,
    ) -> Result<(), Error> {
        let places = match self {
            Self::Cyclone2 => animation(bytes),
            Self::G7Pro8k => ring(slot)..ring(slot) + RING_USED,
        };
        let record = &mut bytes[places];
        match (self, setting, value) {
            (Self::Cyclone2, Setting::Effect, value) => {
                let effect = byte(value)?;
                if frames::effect(record) != effect {
                    let colour = match frames::first(record) {
                        Rgb(0, 0, 0) => Rgb(0, 128, 255),
                        colour => colour,
                    };
                    frames::draw(record, effect, colour);
                }
            }
            (Self::Cyclone2, Setting::Colour(1), Value::Colour(colour)) => {
                // Same czarne klatki to już wyłączone światła.
                let colour = match colour {
                    Rgb(0, 0, 0) => Rgb(1, 1, 1),
                    colour => colour,
                };
                if frames::first(record) != colour {
                    let speed = record[2];
                    frames::draw(record, frames::STEADY, colour);
                    record[2] = speed;
                }
            }
            (Self::Cyclone2, Setting::Brightness, value) => record[3] = byte(value)?,
            (Self::Cyclone2, Setting::Speed, value) => {
                record[2] = FASTEST - byte(value)?.min(FASTEST);
            }
            (Self::G7Pro8k, Setting::Effect, value) => record[0] = byte(value)?,
            (Self::G7Pro8k, Setting::Brightness, value) => record[1] = byte(value)?,
            (Self::G7Pro8k, Setting::Colour(number @ 1..=4), Value::Colour(colour)) => {
                let place = QUARTERS + 4 * usize::from(number - 1);
                if from_ring(&record[place..]) != colour {
                    record[place..place + 3].copy_from_slice(&to_ring(colour));
                }
            }
            _ => return Err(Error::UnexpectedReply),
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use std::cell::RefCell;

    use super::*;
    use crate::protocols::memory::tests::{
        FakePort, Pad, change, every_control_is_saved_alone, read,
    };

    struct Fake {
        kind: Kind,
        active: u8,
        profiles: Vec<Vec<u8>>,
        lights: Vec<u8>,
        /// Tyle następnych poleceń dostanie odpowiedź „zajęty”.
        busy: usize,
        /// Pad potwierdza zapis pod tym adresem, ale go nie wykonuje.
        loses: Option<usize>,
        writes: Vec<(u8, usize, Vec<u8>)>,
    }

    impl Fake {
        fn new(kind: Kind) -> RefCell<Self> {
            let mut profile = vec![0; LIGHTS];
            let mut put = |place: usize, bytes: &[u8]| {
                profile[place..place + bytes.len()].copy_from_slice(bytes);
            };
            put(GRIPS, &[75, 75, 75, 75]);
            put(RATE, &[2]);
            let mut lights = vec![0; 0x280];
            match kind {
                // Fabryczny profil, taki jak wysyła go aplikacja GameSir.
                Kind::Cyclone2 => {
                    let curve = [
                        1, 0, 100, 0, 0, 0x2b, 0x40, 0x71, 0x80, 0xb8, 0xbf, 255, 255,
                    ];
                    for side in 0..2 {
                        put(
                            0x1f0 + 0x1c * side,
                            &[1, 5, 95, 0, 100, 0, 0, 0, 0, 0, 0, 10, 90],
                        );
                        put(0x1fd + 0x1c * side, &curve);
                        put(0x226 + 0x20 * side, &[1, 0, 1, 10, 100, 0, 100]);
                        put(0x22d + 0x20 * side, &curve);
                        put(0x23a + 0x20 * side, &[1, 0, 0, 50, 50, 1]);
                    }
                    for record in lights[1..621].as_chunks_mut::<{ frames::SIZE }>().0 {
                        record[3] = 100;
                        frames::draw(record, frames::FLOW, Rgb(0, 0, 0));
                    }
                    lights[627] = 10;
                }
                Kind::G7Pro8k => {
                    for (place, code) in [(0xb2, 0x11), (0x15b, 0x12), (0x204, 0x1f), (0x2ad, 0x20)]
                    {
                        put(place, &[1, code]);
                    }
                    for side in 0..2 {
                        put(0x356 + 0x20 * side, &[1, 0, 50, 3, 0xb6, 0, 0, 3, 0xe8]);
                        put(0x364 + 0x20 * side, &[0, 10, 90, 1, 0, 100]);
                        put(0x395 + 0x24 * side, &[0, 1, 0, 50, 3, 0xe8]);
                    }
                    for record in lights[..0x80].as_chunks_mut::<RING>().0 {
                        record[..2].copy_from_slice(&[1, 75]);
                        record[QUARTERS..RING_USED].copy_from_slice(&[0, 0x3c, 100, 100].repeat(4));
                    }
                    lights[0xa0..0xa4].copy_from_slice(&[1, 10, 0, 50]);
                }
            }
            RefCell::new(Self {
                kind,
                active: 1,
                profiles: vec![profile; 4],
                lights,
                busy: 0,
                loses: None,
                writes: Vec::new(),
            })
        }
    }

    impl Pad for Fake {
        fn answer(&mut self, report: &[u8]) -> Vec<Vec<u8>> {
            assert_eq!((report.len(), report[0]), (64, OUT));
            let reply = |start: &[u8]| {
                let mut reply = start.to_vec();
                reply.resize(64, 0);
                reply
            };
            if self.busy > 0 {
                self.busy -= 1;
                return vec![reply(&[ANSWER, DONE, 1])];
            }
            let place = usize::from(u16::from_be_bytes([report[3], report[4]]));
            let length = usize::from(report[5]);
            let answer = match report[1] {
                CURRENT => reply(&[ANSWER, CURRENT_REPLY, self.active]),
                SELECT => {
                    self.active = report[2];
                    reply(&[ANSWER, DONE, 0])
                }
                READ => {
                    let bank = match report[2] {
                        LIGHTS_BANK => &self.lights,
                        bank => &self.profiles[usize::from(bank) - 1],
                    };
                    let data = &bank[place..place + length];
                    reply(&[&[ANSWER, READ_REPLY], &report[2..6], data].concat())
                }
                WRITE => {
                    assert!((1..=WRITE_SIZE).contains(&length));
                    let data = report[6..6 + length].to_vec();
                    if self.loses != Some(place) {
                        let bank = match report[2] {
                            LIGHTS_BANK => &mut self.lights,
                            bank => {
                                assert_eq!(bank, self.active);
                                &mut self.profiles[usize::from(bank) - 1]
                            }
                        };
                        bank[place..place + length].copy_from_slice(&data);
                    }
                    self.writes.push((report[2], place, data));
                    reply(&[ANSWER, DONE, 0])
                }
                HEARTBEAT => {
                    let mut state = reply(&[STATE]);
                    (state[30], state[35], state[36]) = (0x1b, 0, 64);
                    state
                }
                other => panic!("polecenie {other:#x}"),
            };
            // Spóźniona odpowiedź na wcześniejsze pytanie nie może pasować.
            vec![reply(&[ANSWER, READ_REPLY, 9, 9, 9, 9]), answer]
        }
    }

    #[test]
    fn every_control_is_stored_on_both_pads() {
        for kind in [Kind::Cyclone2, Kind::G7Pro8k] {
            let pad = Fake::new(kind);
            every_control_is_saved_alone(&kind, &pad);
            // Pozostałe profile nie zmieniły się ani o bajt.
            let fresh = Fake::new(kind).into_inner();
            assert_eq!(pad.borrow().profiles[1..], fresh.profiles[1..]);
        }
    }

    #[test]
    fn only_the_changed_bytes_are_written() {
        let pad = Fake::new(Kind::Cyclone2);
        pad.borrow_mut().busy = 3;
        let lower = (Setting::PadExtra(Extra::R4), Value::Number(9));
        let start = Setting::Stick(Hand::Right, StickPart::Start);
        change(&Kind::Cyclone2, &pad, &[lower, (start, Value::Number(4))]).unwrap();
        let expected = [(1, 0x151, vec![1, 9]), (1, 0x249, vec![4])];
        assert_eq!(pad.borrow().writes, expected);

        let pad = Fake::new(Kind::G7Pro8k);
        let end = Setting::Travel(Hand::Left, TravelPart::End);
        change(&Kind::G7Pro8k, &pad, &[(end, Value::Number(80))]).unwrap();
        // 80,0 % to 800, czyli 0x320.
        assert_eq!(pad.borrow().writes, [(1, 0x35a, vec![0x20])]);
        let end = Setting::Travel(Hand::Right, TravelPart::End);
        change(&Kind::G7Pro8k, &pad, &[(end, Value::Number(20))]).unwrap();
        assert_eq!(pad.borrow().writes[1], (1, 0x379, vec![0, 200]));
    }

    #[test]
    fn a_paddle_goes_back_to_what_the_factory_stored() {
        let paddle = Setting::PadExtra(Extra::L5);
        let pad = Fake::new(Kind::G7Pro8k);
        let own = read(&Kind::G7Pro8k, &pad).number(paddle).unwrap();
        for value in [9, own] {
            change(&Kind::G7Pro8k, &pad, &[(paddle, Value::Number(value))]).unwrap();
        }
        assert_eq!(pad.borrow().profiles[0][0x204..0x208], [1, 0x1f, 0, 0]);
    }

    #[test]
    fn shortcuts_and_macros_from_the_app_stay() {
        let pad = Fake::new(Kind::Cyclone2);
        {
            let profile = &mut pad.borrow_mut().profiles[0];
            // Ctrl + Shift + strzałka w dół z aplikacji GameSir.
            profile[0x7a..0x7e].copy_from_slice(&[1, 0x74, 0x68, 0x81]);
            profile[0xb7] = 1;
        }
        let settings = read(&Kind::Cyclone2, &pad);
        let south = Setting::PadButton(Button::South);
        assert_eq!(settings.number(south), Some(UNKNOWN + 0x74));
        assert_eq!(settings.value(Setting::PadExtra(Extra::L4)), None);
        let lock = (Setting::NoDiagonals, Value::Toggle(true));
        change(&Kind::Cyclone2, &pad, &[lock]).unwrap();
        assert_eq!(pad.borrow().writes, [(1, DIAGONALS, vec![1])]);
        change(&Kind::Cyclone2, &pad, &[(south, Value::Number(10))]).unwrap();
        // Po dawnym skrócie nie zostają dodatkowe klawisze.
        assert_eq!(pad.borrow().profiles[0][0x7a..0x7e], [1, 10, 0, 0]);
    }

    #[test]
    fn effects_are_the_ones_the_app_draws() {
        let pad = Fake::new(Kind::Cyclone2);
        let of = |effect: u8| (Setting::Effect, Value::Number(effect.into()));
        // Początek fabrycznego rekordu z aplikacji GameSir.
        let flow = [
            5, 5, 3, 100, 0, 255, 0, 255, 255, 0, 0, 0, 255, 255, 0, 0, 255, 0, 0,
        ];
        assert_eq!(pad.borrow().lights[1..20], flow);
        let colour = Value::Colour(Rgb(1, 2, 3));
        let still = [of(frames::STEADY), (Setting::Colour(1), colour)];
        change(&Kind::Cyclone2, &pad, &still).unwrap();
        let record = pad.borrow().lights[1..125].to_vec();
        assert_eq!(record[..2], [1, 5]);
        assert_eq!(record[4..19], [1, 2, 3].repeat(5));
        assert!(record[19..].iter().all(|byte| *byte == 0));
        // Pozostałe zapisane animacje zostają.
        assert_eq!(pad.borrow().lights[125..144], flow);
        change(&Kind::Cyclone2, &pad, &[of(frames::DARK)]).unwrap();
        let settings = read(&Kind::Cyclone2, &pad);
        assert_eq!(settings.number(Setting::Effect), Some(frames::DARK.into()));
        assert_eq!(settings.value(Setting::Speed), None);
        // Animacja z aplikacji nie znika, dopóki użytkownik nie wybierze innej.
        pad.borrow_mut().lights[5] = 9;
        let settings = read(&Kind::Cyclone2, &pad);
        assert_eq!(settings.number(Setting::Effect), Some(frames::OTHER.into()));
    }

    #[test]
    fn ring_colours_do_not_drift() {
        for hue in 0..360u16 {
            for saturation in 0..=100 {
                let [high, low] = hue.to_be_bytes();
                let shown = from_ring(&[high, low, saturation]);
                assert_eq!(from_ring(&to_ring(shown)), shown, "{hue} {saturation}");
            }
        }
        assert_eq!(to_ring(Rgb(255, 255, 0)), [0, 60, 100]);
        assert_eq!(to_ring(Rgb(255, 0, 4)), [1, 103, 100]);
    }

    #[test]
    fn a_write_the_pad_ignored_is_taken_back() {
        let pad = Fake::new(Kind::Cyclone2);
        let before = read(&Kind::Cyclone2, &pad);
        pad.borrow_mut().loses = Some(GRIPS + 1);
        let changes = [
            (Setting::Motor(Motor::Weak), Value::Number(10)),
            (Setting::NoDiagonals, Value::Toggle(true)),
        ];
        let result = change(&Kind::Cyclone2, &pad, &changes);
        assert_eq!(result, Err(Error::NotConfirmed));
        assert_eq!(read(&Kind::Cyclone2, &pad), before);
    }

    #[test]
    fn a_new_rate_is_written_last_because_the_pad_leaves() {
        let pad = Fake::new(Kind::G7Pro8k);
        let changes = [
            (Setting::PollingRate, Value::Number(5)),
            (
                Setting::Travel(Hand::Left, TravelPart::Hair),
                Value::Toggle(true),
            ),
        ];
        change(&Kind::G7Pro8k, &pad, &changes).unwrap();
        let writes = &pad.borrow().writes;
        assert_eq!(writes.last().unwrap(), &(1, RATE, vec![5]));
        assert_eq!(writes[0], (1, 0x364, HAIR_ON.to_vec()));
    }

    #[test]
    fn profiles_battery_and_foreign_memory() {
        let pad = Fake::new(Kind::Cyclone2);
        Kind::Cyclone2.select(&mut FakePort::new(&pad), 4).unwrap();
        assert_eq!(read(&Kind::Cyclone2, &pad).profiles.unwrap().active, 4);
        let result = Kind::Cyclone2.select(&mut FakePort::new(&pad), 5);
        assert_eq!(result, Err(Error::Unavailable));
        let of = |kind| charge(&mut FakePort::new(&pad), kind);
        assert_eq!(of(Kind::Cyclone2), Ok((64, false)));
        assert_eq!(of(Kind::G7Pro8k), Ok((64, true)));
        assert_eq!(pad.borrow().kind, Kind::Cyclone2);
        // Pamięć drugiego modelu ma w tych miejscach coś innego.
        for (kind, other) in [
            (Kind::Cyclone2, Kind::G7Pro8k),
            (Kind::G7Pro8k, Kind::Cyclone2),
        ] {
            let pad = Fake::new(other);
            let found = kind.load(&mut FakePort::new(&pad));
            assert_eq!(found.err(), Some(Error::OtherModel));
        }
    }
}
