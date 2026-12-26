//! Klawiatury na układzie EVision, przewodowe i za odbiornikiem. Polecenie ma
//! 64 bajty, a klawiatura powtarza w odpowiedzi jego numer i adres w pamięci.
//! Opis i źródła: docs/review-endorfy.md.

pub mod lights;

use std::{
    sync::{Mutex, MutexGuard, PoisonError},
    time::Duration,
};

use ngine_core::{
    adapters::UsbInstance,
    config::Rgb,
    device::{Battery, Connection, Error, Input, Origin, Setting, Settings, Storage},
    protocols::{
        effects::{self, Effect, Effects, Look, Names, Paint},
        mouse,
        reports::{Place, Port},
    },
    t,
};

pub const PLACE: Place = Place {
    interface: Some(1),
    usages: &[(0xff1c, Some(0x92))],
};

/// Wszystkie polecenia, jakie wysyła program. Klawiatura zna też przywracanie
/// ustawień, zapis makr i kolorów klawiszy oraz aktualizację. Celowo ich tu nie ma.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Command {
    Begin = 0x01,
    End = 0x02,
    Read = 0x05,
    Write = 0x06,
    /// Kolory na żywo, tylko do pamięci ulotnej.
    Colours = 0x12,
    ColoursEnd = 0x13,
    Battery = 0x1a,
}

const REPORT: u8 = 0x04;
const SIZE: usize = 64;
const HEADER: usize = 8;
type Packet = [u8; SIZE];

fn packet(command: Command, offset: u16, length: u8, data: &[u8]) -> Packet {
    let mut packet = [0; SIZE];
    packet[0] = REPORT;
    packet[3] = command as u8;
    packet[4] = length;
    packet[5..7].copy_from_slice(&offset.to_le_bytes());
    packet[HEADER..HEADER + data.len()].copy_from_slice(data);
    let sum: u16 = packet[3..].iter().map(|byte| u16::from(*byte)).sum();
    packet[1..3].copy_from_slice(&sum.to_le_bytes());
    packet
}

/// Pytanie i odpowiedź tworzą parę, także gdy obok panelu trwa animacja.
fn turn() -> MutexGuard<'static, ()> {
    static BUS: Mutex<()> = Mutex::new(());
    BUS.lock().unwrap_or_else(PoisonError::into_inner)
}

/// Zwraca dane z odpowiedzi.
fn exchange(
    port: &mut dyn Port,
    command: Command,
    offset: u16,
    length: u8,
    data: &[u8],
) -> Result<Vec<u8>, Error> {
    const REPLY_TIME: Duration = Duration::from_secs(1);
    const STRAY_REPORTS: usize = 16;
    let request = packet(command, offset, length, data);
    port.send_output(&request)?;
    for _ in 0..STRAY_REPORTS {
        // Odbiornik wyłączonej klawiatury milczy.
        let reply = port.input(REPORT, REPLY_TIME)?.ok_or(Error::Asleep)?;
        let Some((head, data)) = reply.split_first_chunk::<HEADER>() else {
            continue;
        };
        if head[0] != REPORT || head[3] != command as u8 || head[5..7] != request[5..7] {
            continue;
        }
        if head[7] != 0 {
            return Err(Error::NotConfirmed);
        }
        return Ok(data.to_vec());
    }
    Err(Error::UnexpectedReply)
}

/// Pierwszy bajt pamięci to numer profilu, a dalej leżą trzy profile.
const PROFILES: u8 = 3;
const FIRST_PROFILE: u16 = 1;
const PROFILE_STEP: u16 = 0x40;

/// Początek profilu. Mieści się w jednym raporcie także przez odbiornik.
const PROFILE: usize = 0x16;
type Profile = [u8; PROFILE];

mod field {
    pub const EFFECT: usize = 0x00;
    pub const BRIGHTNESS: usize = 0x01;
    pub const SPEED: usize = 0x02;
    pub const DIRECTION: usize = 0x03;
    pub const OWN_COLOURS: usize = 0x04;
    pub const COLOUR: usize = 0x05;
    pub const WINDOWS_LOCK: usize = 0x14;
    pub const RATE: usize = 0x15;
}

/// Tempo zero jest najszybsze.
const SLOWEST: u8 = 4;
const FASTEST_LEVEL: u8 = 5;
const YES: u8 = 0xff;

const SIDEWAYS: Names = &[
    (0, || t!("device.direction.right")),
    (1, || t!("device.direction.left")),
];
const UPRIGHT: Names = &[
    (0, || t!("device.direction.down")),
    (1, || t!("device.direction.up")),
];

#[rustfmt::skip]
const COMMON: [Effect; 18] = [
    Effect::moving(0x01, || t!("device.light.waves")).directed(SIDEWAYS).painted(Paint::ChosenOrOwn),
    Effect::moving(0x02, || t!("device.light.flow")).directed(SIDEWAYS).painted(Paint::ChosenOrOwn),
    Effect::moving(0x03, || t!("device.light.windmill")).directed(SIDEWAYS).painted(Paint::ChosenOrOwn),
    Effect::moving(0x04, || t!("device.light.spectrum")),
    Effect::moving(0x05, || t!("device.light.breathing")).painted(Paint::ChosenOrOwn),
    Effect::still(0x06, || t!("device.light.static")).painted(Paint::ChosenOrOwn),
    Effect::moving(0x07, || t!("device.light.trigger")).painted(Paint::ChosenOrOwn),
    Effect::moving(0x08, || t!("device.light.ripples")).painted(Paint::ChosenOrOwn),
    Effect::moving(0x09, || t!("device.light.press_line")).painted(Paint::ChosenOrOwn),
    Effect::moving(0x0a, || t!("device.light.stars")).painted(Paint::ChosenOrOwn),
    Effect::moving(0x0b, || t!("device.light.flowers")),
    Effect::moving(0x0c, || t!("device.light.vertical")).directed(UPRIGHT),
    Effect::moving(0x0d, || t!("device.light.tornado")).painted(Paint::ChosenOrOwn),
    Effect::moving(0x0e, || t!("device.light.sequence")).painted(Paint::ChosenOrOwn),
    Effect::moving(0x0f, || t!("device.light.rain")).painted(Paint::ChosenOrOwn),
    Effect::moving(0x10, || t!("device.light.sweep")).painted(Paint::ChosenOrOwn),
    // Ten efekt bierze jedną z czterech barw z osobnego bajtu. Zostaje bez zmian.
    Effect::still(0x11, || t!("device.light.mountains")),
    Effect::still(0x12, || t!("device.light.rainbow")).directed(SIDEWAYS),
];

/// Efekty wspólne, a za nimi własne danej serii.
const fn with_own<const N: usize>(own: &[Effect]) -> [Effect; N] {
    let mut all = [own[0]; N];
    let mut index = 0;
    while index < N {
        all[index] = if index < COMMON.len() {
            COMMON[index]
        } else {
            own[index - COMMON.len()]
        };
        index += 1;
    }
    all
}

static FIRST_SERIES: [Effect; 19] = with_own(&[Effect::still(0x14, || t!("device.light.per_key"))]);
static THOCK_V2: [Effect; 20] = with_own(&[
    Effect::still(0x13, || t!("device.light.per_key")),
    Effect::off(0x14, || t!("device.light.off")),
]);

/// Różnice między seriami, które mają ten sam układ pamięci.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Series {
    /// SPC Gear i Omnis. Znaczenia bajtu odpytywania nikt nie potwierdził.
    First,
    /// TKL `3299:0054` liczy odpytywanie od najszybszego.
    Tkl,
    ThockV2,
}

impl Series {
    const fn effects(self) -> Effects {
        Effects {
            list: match self {
                Self::First | Self::Tkl => &FIRST_SERIES,
                Self::ThockV2 => &THOCK_V2,
            },
            brightness: 0..=4,
            speed: 1..=FASTEST_LEVEL as u32,
        }
    }

    const fn rates(self) -> &'static [(u32, u8)] {
        match self {
            Self::First => &[],
            Self::Tkl => &[(1000, 0), (500, 1), (250, 2), (125, 3)],
            Self::ThockV2 => &[(125, 0), (250, 1), (500, 2), (1000, 3)],
        }
    }

    /// Kierunek i blokada klawisza Windows: źródła zapisują różne jedynki.
    const fn yes(self) -> u8 {
        match self {
            Self::First | Self::Tkl => 1,
            Self::ThockV2 => YES,
        }
    }

    /// Długość podawana przy otwarciu i zamknięciu pamięci.
    const fn session_length(self) -> u8 {
        match self {
            Self::First | Self::Tkl => 0,
            Self::ThockV2 => 24,
        }
    }
}

pub struct Keyboard {
    pub series: Series,
    pub wireless: bool,
    pub usb: UsbInstance,
}

impl Keyboard {
    fn talk<T>(&self, action: impl FnOnce(&mut dyn Port) -> Result<T, Error>) -> Result<T, Error> {
        let _turn = turn();
        action(&mut PLACE.open(&self.usb)?)
    }

    fn settings(&self, port: &mut dyn Port) -> Result<Settings, Error> {
        let battery = self.wireless.then(|| battery(port)).transpose()?;
        let (_, profile) = session(self.series, port, read_profile)?;
        let mut settings = describe(self.series, &profile);
        settings.battery_percent = battery.map(|battery| battery.percent);
        settings.charging = battery.and_then(|battery| battery.charging);
        Ok(settings)
    }

    fn save(
        &self,
        port: &mut dyn Port,
        before: &Settings,
        after: &Settings,
    ) -> Result<Settings, Error> {
        session(self.series, port, |port| {
            let (place, old) = read_profile(port)?;
            let mut new = old;
            apply(self.series, &mut new, before, after)?;
            if new != old {
                exchange(port, Command::Write, place, PROFILE as u8, &new)?;
            }
            Ok(())
        })?;
        self.settings(port)?.confirm(before, after)
    }
}

impl Connection for Keyboard {
    fn read(&self) -> Result<Settings, Error> {
        self.talk(|port| self.settings(port))
    }

    fn battery(&self) -> Result<Option<Battery>, Error> {
        if !self.wireless {
            return Ok(None);
        }
        self.talk(battery).map(Some)
    }

    fn write(&self, before: &Settings, after: &Settings) -> Result<Settings, Error> {
        self.talk(|port| self.save(port, before, after))
    }

    fn reshape(&self, changed: Setting, draft: Settings) -> Settings {
        self.series.effects().reshape(changed, draft)
    }
}

fn battery(port: &mut dyn Port) -> Result<Battery, Error> {
    let reply = exchange(port, Command::Battery, 0, 6, &[])?;
    match *reply.as_slice() {
        // Odbiornik podaje zero, dopóki klawiatura się nie odezwie.
        [0, ..] => Err(Error::Asleep),
        [percent @ ..=100, power, ..] => Ok(Battery {
            percent,
            charging: Some(power != 0),
        }),
        _ => Err(Error::UnexpectedReply),
    }
}

/// Pamięć trzeba zamknąć także po błędzie.
fn session<T>(
    series: Series,
    port: &mut dyn Port,
    action: impl FnOnce(&mut dyn Port) -> Result<T, Error>,
) -> Result<T, Error> {
    let length = series.session_length();
    exchange(port, Command::Begin, 0, length, &[])?;
    let done = action(port);
    let closed = exchange(port, Command::End, 0, length, &[]);
    let value = done?;
    closed?;
    Ok(value)
}

/// Bieżący profil i jego miejsce w pamięci.
fn read_profile(port: &mut dyn Port) -> Result<(u16, Profile), Error> {
    let number = exchange(port, Command::Read, 0, 1, &[])?;
    let number = number.first().copied().ok_or(Error::UnexpectedReply)?;
    // Program producenta także uznaje wtedy pierwszy profil.
    let number = if number < PROFILES { number } else { 0 };
    let place = FIRST_PROFILE + PROFILE_STEP * u16::from(number);
    let data = exchange(port, Command::Read, place, PROFILE as u8, &[])?;
    let profile = data.first_chunk().ok_or(Error::UnexpectedReply)?;
    Ok((place, *profile))
}

fn look(series: Series, profile: &Profile) -> Look {
    let mut look = series.effects().usual(profile[field::EFFECT]);
    look.brightness = profile[field::BRIGHTNESS].into();
    // Źródła różnią się najwolniejszym tempem: 4 albo 5.
    look.speed = u32::from(FASTEST_LEVEL - profile[field::SPEED].min(SLOWEST));
    look.direction = (profile[field::DIRECTION] != 0).into();
    look.own_colours = profile[field::OWN_COLOURS] != 0;
    let at = field::COLOUR;
    look.colours[0] = Rgb(profile[at], profile[at + 1], profile[at + 2]);
    look
}

fn describe(series: Series, profile: &Profile) -> Settings {
    let empty = Settings::new(Storage::Device, Origin::Device);
    let mut settings = series.effects().describe(empty, &look(series, profile));
    if let Some(hertz) = mouse::rate_from_code(series.rates(), profile[field::RATE]) {
        let rate = mouse::polling_rate(hertz, 1000);
        settings = settings.with(Setting::PollingRate, rate);
    }
    // Blokadę opisują te same źródła co odpytywanie.
    if series != Series::First {
        let locked = profile[field::WINDOWS_LOCK] != 0;
        settings = settings.with(Setting::LockWindowsKey, Input::Toggle(locked));
    }
    settings
}

fn apply(
    series: Series,
    profile: &mut Profile,
    before: &Settings,
    after: &Settings,
) -> Result<(), Error> {
    let flag = |on: bool| if on { series.yes() } else { 0 };
    let changes = after.changed_from(before);
    for setting in &changes {
        match setting {
            Setting::PollingRate => {
                let hertz = after.number(*setting).unwrap_or_default();
                let code = mouse::rate_code(series.rates(), hertz);
                profile[field::RATE] = code.ok_or(Error::UnexpectedReply)?;
            }
            Setting::LockWindowsKey => {
                profile[field::WINDOWS_LOCK] = flag(after.is_on(*setting) == Some(true));
            }
            _ => {}
        }
    }
    if !effects::is_changed(&changes) {
        return Ok(());
    }
    let effects = series.effects();
    let look = effects.look(after);
    let effect = effects.find(look.effect).ok_or(Error::UnexpectedReply)?;
    profile[field::EFFECT] = effect.code;
    // Bajty, których efekt nie używa, zostają takie, jakie były.
    if effect.brightness {
        profile[field::BRIGHTNESS] = look.brightness as u8;
    }
    if effect.speed {
        profile[field::SPEED] = FASTEST_LEVEL - look.speed as u8;
    }
    if !effect.directions.is_empty() {
        profile[field::DIRECTION] = flag(look.direction != 0);
    }
    if matches!(effect.paint, Paint::ChosenOrOwn) {
        profile[field::OWN_COLOURS] = if look.own_colours { YES } else { 0 };
        if !look.own_colours {
            let Rgb(red, green, blue) = look.colours[0];
            profile[field::COLOUR..][..3].copy_from_slice(&[red, green, blue]);
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use ngine_core::device::Value;
    use std::collections::VecDeque;

    pub struct FakeKeyboard {
        pub memory: [u8; 0xc1],
        pub battery: [u8; 2],
        pub sent: Vec<Packet>,
        replies: VecDeque<Vec<u8>>,
        open: bool,
        refuses_writes: bool,
        silent: bool,
    }

    impl FakeKeyboard {
        pub fn new() -> Self {
            let mut memory = [0xee; 0xc1];
            memory[0] = 1;
            memory[0x41..][..PROFILE].copy_from_slice(&[
                0x05, 3, 1, 0, 0, 10, 20, 30, 0xa1, 0xa2, 0xa3, 0xa4, 0xa5, 0xa6, 0xa7, 0xa8, 0xa9,
                2, 0, 1, 0, 3,
            ]);
            Self {
                memory,
                battery: [91, 1],
                sent: Vec::new(),
                replies: VecDeque::new(),
                open: false,
                refuses_writes: false,
                silent: false,
            }
        }
    }

    impl Port for FakeKeyboard {
        fn send_output(&mut self, report: &[u8]) -> Result<(), Error> {
            let packet: Packet = report.try_into().unwrap();
            let sum: u16 = packet[3..].iter().map(|byte| u16::from(*byte)).sum();
            assert_eq!(packet[1..3], sum.to_le_bytes());
            self.sent.push(packet);
            if self.silent {
                return Ok(());
            }
            let length = usize::from(packet[4]);
            let offset = usize::from(u16::from_le_bytes([packet[5], packet[6]]));
            let mut reply = packet;
            match packet[3] {
                0x01 => self.open = true,
                0x02 => self.open = false,
                0x05 => {
                    assert!(self.open);
                    reply[HEADER..][..length].copy_from_slice(&self.memory[offset..][..length]);
                }
                0x06 if self.refuses_writes => reply[7] = 1,
                0x06 => {
                    assert!(self.open);
                    self.memory[offset..][..length].copy_from_slice(&packet[HEADER..][..length]);
                }
                0x1a => reply[HEADER..][..2].copy_from_slice(&self.battery),
                0x12 | 0x13 => return Ok(()),
                other => panic!("niedozwolone polecenie {other:02x}"),
            }
            // Obok odpowiedzi przychodzą też inne raporty.
            self.replies.push_back(vec![REPORT, 0, 0, 0x33]);
            self.replies.push_back(reply.to_vec());
            Ok(())
        }

        fn input(&mut self, id: u8, _: Duration) -> Result<Option<Vec<u8>>, Error> {
            assert_eq!(id, REPORT);
            Ok(self.replies.pop_front())
        }

        fn send_feature(&mut self, _: &[u8]) -> Result<(), Error> {
            unreachable!()
        }

        fn feature(&mut self, _: u8, _: usize) -> Result<Vec<u8>, Error> {
            unreachable!()
        }

        fn pause(&mut self, _: Duration) {}
    }

    fn keyboard(series: Series, wireless: bool) -> Keyboard {
        let usb = UsbInstance {
            vid: 0,
            pid: 0,
            id: String::new(),
        };
        Keyboard {
            series,
            wireless,
            usb,
        }
    }

    fn change(
        keyboard: &Keyboard,
        port: &mut FakeKeyboard,
        changes: &[(Setting, Value)],
    ) -> Result<Settings, Error> {
        let before = keyboard.settings(port)?;
        let mut after = before.clone();
        for &(setting, value) in changes {
            assert!(after.set(setting, value), "{setting:?}");
            after = keyboard.reshape(setting, after);
        }
        keyboard.save(port, &before, &after)
    }

    #[test]
    fn a_packet_is_summed_from_the_command_on() {
        let packet = packet(Command::Write, 0x0141, 3, &[0xff, 0xff, 1]);
        assert_eq!(
            packet[..11],
            [4, 0x4a, 0x02, 6, 3, 0x41, 1, 0, 0xff, 0xff, 1]
        );
    }

    #[test]
    fn the_active_profile_and_the_battery_are_read() {
        let mut port = FakeKeyboard::new();
        let settings = keyboard(Series::ThockV2, true).settings(&mut port).unwrap();
        assert_eq!(settings.battery_percent, Some(91));
        assert_eq!(settings.charging, Some(true));
        assert_eq!(settings.number(Setting::Effect), Some(0x05));
        assert_eq!(settings.number(Setting::Brightness), Some(3));
        assert_eq!(settings.number(Setting::Speed), Some(4));
        assert_eq!(settings.colour(Setting::Colour(1)), Some(Rgb(10, 20, 30)));
        assert_eq!(settings.number(Setting::PollingRate), Some(1000));
        assert_eq!(settings.is_on(Setting::LockWindowsKey), Some(false));
        assert!(!port.open);
    }

    #[test]
    fn the_same_rate_byte_means_different_things_and_is_hidden_when_unknown() {
        let rate = |series| {
            let settings = keyboard(series, false).settings(&mut FakeKeyboard::new());
            settings.unwrap().number(Setting::PollingRate)
        };
        assert_eq!(rate(Series::Tkl), Some(125));
        assert_eq!(rate(Series::ThockV2), Some(1000));
        assert_eq!(rate(Series::First), None);
    }

    #[test]
    fn a_change_keeps_unknown_bytes_and_other_profiles() {
        let mut port = FakeKeyboard::new();
        let old = port.memory;
        let changes = [
            (Setting::Effect, Value::Number(0x01)),
            (Setting::Direction, Value::Number(1)),
            (Setting::RandomColour, Value::Toggle(true)),
            (Setting::PollingRate, Value::Number(500)),
            (Setting::LockWindowsKey, Value::Toggle(true)),
        ];
        change(&keyboard(Series::ThockV2, false), &mut port, &changes).unwrap();
        let profile = &port.memory[0x41..][..PROFILE];
        assert_eq!(profile[..8], [0x01, 3, 1, 0xff, 0xff, 10, 20, 30]);
        assert_eq!(profile[8..0x14], old[0x49..0x55]);
        assert_eq!(profile[0x14..], [0xff, 2]);
        assert_eq!(port.memory[..0x41], old[..0x41]);
        assert_eq!(port.memory[0x57..], old[0x57..]);
        let writes = port.sent.iter().filter(|packet| packet[3] == 0x06);
        assert_eq!(writes.count(), 1);
    }

    #[test]
    fn a_refused_write_closes_the_memory() {
        let mut port = FakeKeyboard::new();
        port.refuses_writes = true;
        let changes = [(Setting::Brightness, Value::Number(0))];
        let refused = change(&keyboard(Series::First, false), &mut port, &changes);
        assert_eq!(refused.unwrap_err(), Error::NotConfirmed);
        assert!(!port.open);
    }

    #[test]
    fn a_keyboard_that_is_off_is_asleep() {
        let thock = keyboard(Series::ThockV2, true);
        let mut port = FakeKeyboard::new();
        port.battery = [0, 0];
        assert_eq!(thock.settings(&mut port).unwrap_err(), Error::Asleep);
        port.silent = true;
        assert_eq!(thock.settings(&mut port).unwrap_err(), Error::Asleep);
    }

    #[test]
    fn every_effect_has_its_own_code() {
        for series in [Series::First, Series::ThockV2] {
            let list = series.effects().list;
            for (index, effect) in list.iter().enumerate() {
                assert!(list[..index].iter().all(|other| other.code != effect.code));
            }
        }
    }

    /// Lista dozwolonych poleceń. Nowe wymusi jej uzupełnienie.
    #[test]
    fn dangerous_commands_do_not_exist() {
        use Command::*;
        // Przywracanie ustawień, zapis makr i kolorów w pamięci Flash.
        const FORBIDDEN: [u8; 5] = [0x0d, 0x0b, 0x09, 0x15, 0x27];
        for command in [Begin, End, Read, Write, Colours, ColoursEnd, Battery] {
            match command {
                Begin | End | Read | Write | Colours | ColoursEnd | Battery => {}
            }
            assert!(!FORBIDDEN.contains(&(command as u8)));
        }
    }
}
