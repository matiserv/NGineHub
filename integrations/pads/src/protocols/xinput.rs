//! Pady, które Windows udostępnia przez XInput: Xbox i zgodne z nimi. Stan,
//! wibracje i przybliżona bateria są takie same dla wszystkich marek.
//!
//! XInput numeruje pady od 0 do 3 i nie mówi, który numer to który egzemplarz.
//! Rozstrzyga numer modelu, a gdy pasuje więcej niż jeden pad, nic nie robimy.

use ngine_core::{
    adapters::{UsbInstance, bluetooth_battery},
    device::{Battery, Connection, Error, Origin, Settings, Storage},
    gamepad::{Button, Buttons, Gamepad, Live, Marks, Motor, State, Tilt},
    t,
};

/// Miejsce zajęte przez włączony pad.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Slot {
    index: u32,
    /// Zera, gdy Windows nie podał modelu.
    model: (u16, u16),
}

#[derive(Clone, Debug)]
pub struct Pad {
    pub model: (u16, u16),
    /// Tylko jedno podłączone urządzenie korzysta z XInput, więc jedyny
    /// zajęty numer należy do niego, nawet gdy model się nie zgadza.
    pub is_only: bool,
    /// Xbox One i nowsze mają osobne silniki w spustach.
    pub motors: &'static [Motor],
}

/// Sterownik Windows podaje czasem własny numer zamiast numeru pada.
fn choose(slots: &[Slot], model: (u16, u16), is_only: bool) -> Result<u32, Error> {
    let mut same = slots.iter().filter(|slot| slot.model == model);
    match (same.next(), same.next(), slots) {
        (_, _, []) => Err(Error::Asleep),
        (Some(slot), None, _) => Ok(slot.index),
        (None, None, [slot]) if is_only => Ok(slot.index),
        (None, None, _) if !is_only => Err(Error::Asleep),
        _ => Err(Error::Ambiguous),
    }
}

/// Cztery poziomy XInput w procentach. Dokładniejszych Windows nie podaje.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Level {
    Empty,
    Low,
    Medium,
    Full,
}

impl Level {
    pub fn new(number: u8) -> Option<Self> {
        [Self::Empty, Self::Low, Self::Medium, Self::Full]
            .get(usize::from(number))
            .copied()
    }

    pub fn percent(self) -> u8 {
        match self {
            Self::Empty => 5,
            Self::Low => 25,
            Self::Medium => 60,
            Self::Full => 100,
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::Empty => t!("pad.battery.empty"),
            Self::Low => t!("pad.battery.low"),
            Self::Medium => t!("pad.battery.medium"),
            Self::Full => t!("pad.battery.full"),
        }
    }
}

/// Bity `XINPUT_GAMEPAD.wButtons`. Przycisku Xbox wśród nich nie ma.
const BITS: [(Button, u16); 14] = [
    (Button::Up, 0x0001),
    (Button::Down, 0x0002),
    (Button::Left, 0x0004),
    (Button::Right, 0x0008),
    (Button::Start, 0x0010),
    (Button::Select, 0x0020),
    (Button::LeftStick, 0x0040),
    (Button::RightStick, 0x0080),
    (Button::LeftShoulder, 0x0100),
    (Button::RightShoulder, 0x0200),
    (Button::South, 0x1000),
    (Button::East, 0x2000),
    (Button::West, 0x4000),
    (Button::North, 0x8000),
];

/// Surowe pola `XINPUT_GAMEPAD`.
#[derive(Clone, Copy, Debug, Default)]
struct Raw {
    buttons: u16,
    triggers: [u8; 2],
    axes: [i16; 4],
}

impl Raw {
    fn state(self) -> State {
        const PRESSED: u8 = 30;
        let axis = |value: i16| (f32::from(value) / 32767.).max(-1.);
        let [left_x, left_y, right_x, right_y] = self.axes;
        let tilt = |x, y| {
            Some(Tilt {
                x: axis(x),
                y: -axis(y),
            })
        };
        let pressed: Buttons = BITS
            .into_iter()
            .filter(|(_, bit)| self.buttons & bit != 0)
            .map(|(button, _)| button)
            .collect();
        State {
            sticks: [tilt(left_x, left_y), tilt(right_x, right_y)],
            triggers: self.triggers.map(|value| Some(f32::from(value) / 255.)),
            buttons: pressed
                .with(Button::LeftTrigger, self.triggers[0] > PRESSED)
                .with(Button::RightTrigger, self.triggers[1] > PRESSED),
        }
    }
}

impl Pad {
    fn slot(&self) -> Result<u32, Error> {
        choose(&system::slots()?, self.model, self.is_only)
    }

    /// `None`, gdy pad ma kabel albo Windows nie zna poziomu.
    pub fn level(&self) -> Result<Option<Level>, Error> {
        let slot = self.slot()?;
        Ok(system::battery(slot).and_then(Level::new))
    }
}

impl Gamepad for Pad {
    fn marks(&self) -> Marks {
        Marks::Letters
    }

    fn buttons(&self) -> Buttons {
        let digital = BITS.into_iter().map(|(button, _)| button);
        digital
            .chain([Button::LeftTrigger, Button::RightTrigger])
            .collect()
    }

    fn watch(&self) -> Result<Box<dyn Live>, Error> {
        Ok(Box::new(Watch(self.slot()?)))
    }

    fn motors(&self) -> &'static [Motor] {
        self.motors
    }

    /// Cztery silniki mają tylko pady od Xbox One wzwyż. Ich kalibracja idzie
    /// kanałem, który Windows udostępnia samej aplikacji Microsoftu.
    fn tuning_blocked(&self) -> Option<&'static str> {
        (self.motors.len() == 4).then(|| t!("pad.tune.xbox"))
    }

    fn pulse(&self, motor: Motor) -> Result<(), Error> {
        match motor {
            Motor::Strong => system::vibrate(self.slot()?, [u16::MAX, 0]),
            Motor::Weak => system::vibrate(self.slot()?, [0, u16::MAX]),
            Motor::LeftTrigger | Motor::RightTrigger => {
                system::vibrate_trigger(self.model, motor == Motor::LeftTrigger)
            }
        }
    }
}

struct Watch(u32);

impl Live for Watch {
    fn state(&mut self) -> Result<Option<State>, Error> {
        system::state(self.0).map(|raw| Some(raw.state()))
    }
}

/// Pad Xbox bez własnego protokołu: wszystko podaje Windows.
pub struct Xbox {
    pub pad: Pad,
    pub usb: UsbInstance,
    pub is_bluetooth: bool,
}

impl Xbox {
    /// Dokładny procent ma tylko Bluetooth LE. Reszta zna cztery poziomy.
    fn power(&self) -> Result<(Option<Battery>, Option<Level>), Error> {
        if self.is_bluetooth
            && let Some(percent) = bluetooth_battery(&self.usb)
        {
            let charging = None;
            return Ok((Some(Battery { percent, charging }), None));
        }
        let level = self.pad.level()?;
        let battery = level.map(|level| Battery {
            percent: level.percent(),
            charging: None,
        });
        Ok((battery, level))
    }
}

impl Connection for Xbox {
    fn gamepad(&self) -> Option<&dyn Gamepad> {
        Some(&self.pad)
    }

    fn read(&self) -> Result<Settings, Error> {
        let (battery, level) = self.power()?;
        let mut settings = Settings::new(Storage::UntilReconnected, Origin::Device);
        settings.battery_percent = battery.map(|battery| battery.percent);
        if let Some(level) = level {
            let row = (t!("pad.battery").into(), level.label().into());
            settings.details.push(row);
        }
        Ok(settings)
    }

    fn battery(&self) -> Result<Option<Battery>, Error> {
        Ok(self.power()?.0)
    }

    fn write(&self, _: &Settings, _: &Settings) -> Result<Settings, Error> {
        Err(Error::Unavailable)
    }
}

#[cfg(windows)]
mod system {
    use std::{
        sync::OnceLock,
        thread::sleep,
        time::{Duration, Instant},
    };

    use ngine_core::device::Error;
    use windows::{
        Gaming::Input::{Gamepad, GamepadVibration, IGameController, RawGameController},
        Win32::{
            Foundation::ERROR_SUCCESS,
            System::LibraryLoader::{GetProcAddress, LOAD_LIBRARY_SEARCH_SYSTEM32, LoadLibraryExW},
            UI::Input::XboxController::{
                BATTERY_DEVTYPE_GAMEPAD, BATTERY_TYPE_ALKALINE, BATTERY_TYPE_NIMH,
                XINPUT_BATTERY_INFORMATION, XINPUT_CAPABILITIES, XINPUT_STATE, XINPUT_VIBRATION,
                XInputGetBatteryInformation, XInputGetState, XInputSetState,
            },
        },
        core::{Interface, PCSTR, w},
    };

    use super::{Raw, Slot};

    const PULSE: Duration = Duration::from_millis(500);

    /// Rozszerzone dane pada z wywołania bez nazwy, numer 108. Układ z SDL (zlib).
    #[repr(C)]
    #[derive(Default)]
    struct Extended {
        plain: XINPUT_CAPABILITIES,
        vendor: u16,
        product: u16,
        version: u16,
        unknown: u16,
        reserved: u32,
    }

    type GetExtended = unsafe extern "system" fn(u32, u32, u32, *mut Extended) -> u32;

    fn extended() -> Option<GetExtended> {
        static FOUND: OnceLock<Option<GetExtended>> = OnceLock::new();
        *FOUND.get_or_init(|| {
            // SAFETY: biblioteka pochodzi z folderu systemowego i zostaje w pamięci
            // do końca programu, a podpis funkcji jest taki jak w SDL.
            unsafe {
                let library =
                    LoadLibraryExW(w!("xinput1_4.dll"), None, LOAD_LIBRARY_SEARCH_SYSTEM32).ok()?;
                let found = GetProcAddress(library, PCSTR(108 as *const u8))?;
                Some(std::mem::transmute::<
                    unsafe extern "system" fn() -> isize,
                    GetExtended,
                >(found))
            }
        })
    }

    fn model(index: u32) -> (u16, u16) {
        let mut data = Extended::default();
        // SAFETY: struktura ma pełny rozmiar, a pierwszy argument musi być jedynką.
        let is_known =
            extended().is_some_and(|get| unsafe { get(1, index, 0, &mut data) } == ERROR_SUCCESS.0);
        match is_known {
            true => (data.vendor, data.product),
            false => (0, 0),
        }
    }

    pub fn slots() -> Result<Vec<Slot>, Error> {
        let is_taken = |index: &u32| state(*index).is_ok();
        let taken = (0..4).filter(is_taken);
        Ok(taken
            .map(|index| Slot {
                index,
                model: model(index),
            })
            .collect())
    }

    pub fn state(index: u32) -> Result<Raw, Error> {
        let mut state = XINPUT_STATE::default();
        // SAFETY: funkcja wypełnia tylko podaną strukturę.
        if unsafe { XInputGetState(index, &mut state) } != ERROR_SUCCESS.0 {
            return Err(Error::Asleep);
        }
        let pad = state.Gamepad;
        Ok(Raw {
            buttons: pad.wButtons.0,
            triggers: [pad.bLeftTrigger, pad.bRightTrigger],
            axes: [pad.sThumbLX, pad.sThumbLY, pad.sThumbRX, pad.sThumbRY],
        })
    }

    pub fn battery(index: u32) -> Option<u8> {
        let mut data = XINPUT_BATTERY_INFORMATION::default();
        // SAFETY: funkcja wypełnia tylko podaną strukturę.
        let result =
            unsafe { XInputGetBatteryInformation(index, BATTERY_DEVTYPE_GAMEPAD, &mut data) };
        let has_battery = [BATTERY_TYPE_ALKALINE, BATTERY_TYPE_NIMH].contains(&data.BatteryType);
        (result == ERROR_SUCCESS.0 && has_battery).then_some(data.BatteryLevel.0)
    }

    pub fn vibrate(index: u32, [strong, weak]: [u16; 2]) -> Result<(), Error> {
        let set = |strong, weak| {
            let vibration = XINPUT_VIBRATION {
                wLeftMotorSpeed: strong,
                wRightMotorSpeed: weak,
            };
            // SAFETY: funkcja tylko czyta podaną strukturę.
            match unsafe { XInputSetState(index, &vibration) } == ERROR_SUCCESS.0 {
                true => Ok(()),
                false => Err(Error::Asleep),
            }
        };
        set(strong, weak)?;
        sleep(PULSE);
        set(0, 0)
    }

    /// Silników w spustach XInput nie zna, a drugie API Windows nie zna numerów
    /// XInput. Znów rozstrzyga więc numer modelu.
    pub fn vibrate_trigger(model: (u16, u16), is_left: bool) -> Result<(), Error> {
        let pad = modern(model).map_err(|_| Error::Unavailable)??;
        let level = |wanted| if is_left == wanted { 1. } else { 0. };
        let vibration = GamepadVibration {
            LeftTrigger: level(true),
            RightTrigger: level(false),
            ..GamepadVibration::default()
        };
        let unavailable = |_| Error::Unavailable;
        pad.SetVibration(vibration).map_err(unavailable)?;
        sleep(PULSE);
        pad.SetVibration(GamepadVibration::default())
            .map_err(unavailable)
    }

    fn modern(model: (u16, u16)) -> windows::core::Result<Result<Gamepad, Error>> {
        /// Lista wypełnia się w tle dopiero po pierwszym pytaniu.
        const FILLING: Duration = Duration::from_secs(1);
        let deadline = Instant::now() + FILLING;
        loop {
            let pads: Vec<Gamepad> = Gamepad::Gamepads()?.into_iter().collect();
            let is_same = |pad: &&Gamepad| {
                let raw = pad
                    .cast::<IGameController>()
                    .and_then(|pad| RawGameController::FromGameController(&pad));
                raw.is_ok_and(|raw| {
                    let found = (raw.HardwareVendorId(), raw.HardwareProductId());
                    matches!(found, (Ok(vid), Ok(pid)) if (vid, pid) == model)
                })
            };
            let mut same = pads.iter().filter(is_same);
            match (same.next(), same.next(), pads.as_slice()) {
                (Some(pad), None, _) | (None, None, [pad]) => return Ok(Ok(pad.clone())),
                (Some(_), Some(_), _) => return Ok(Err(Error::Ambiguous)),
                _ if Instant::now() >= deadline => return Ok(Err(Error::Asleep)),
                _ => sleep(Duration::from_millis(50)),
            }
        }
    }
}

/// XInput istnieje tylko w Windows.
#[cfg(not(windows))]
mod system {
    use super::{Raw, Slot};
    use ngine_core::device::Error;

    pub fn slots() -> Result<Vec<Slot>, Error> {
        Err(Error::Unavailable)
    }
    pub fn state(_: u32) -> Result<Raw, Error> {
        Err(Error::Unavailable)
    }
    pub fn battery(_: u32) -> Option<u8> {
        None
    }
    pub fn vibrate(_: u32, _: [u16; 2]) -> Result<(), Error> {
        Err(Error::Unavailable)
    }
    pub fn vibrate_trigger(_: (u16, u16), _: bool) -> Result<(), Error> {
        Err(Error::Unavailable)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const ELITE: (u16, u16) = (0x045e, 0x0b22);
    const SERIES: (u16, u16) = (0x045e, 0x0b13);

    fn slot(index: u32, model: (u16, u16)) -> Slot {
        Slot { index, model }
    }

    #[test]
    fn a_pad_is_matched_by_its_model_and_never_guessed() {
        let both = [slot(0, SERIES), slot(2, ELITE)];
        assert_eq!(choose(&both, ELITE, false), Ok(2));
        assert_eq!(choose(&both, SERIES, false), Ok(0));
        assert_eq!(choose(&[], ELITE, true), Err(Error::Asleep));
        // Dwa takie same pady: nie wiadomo, który jest który.
        let twins = [slot(0, ELITE), slot(1, ELITE)];
        assert_eq!(choose(&twins, ELITE, false), Err(Error::Ambiguous));
        // Sterownik podał własny numer, ale innego pada nie ma.
        let renamed = [slot(1, (0x045e, 0x02ff))];
        assert_eq!(choose(&renamed, ELITE, true), Ok(1));
        assert_eq!(choose(&renamed, ELITE, false), Err(Error::Asleep));
        let strangers = [slot(0, (0, 0)), slot(1, (0, 0))];
        assert_eq!(choose(&strangers, ELITE, true), Err(Error::Ambiguous));
    }

    #[test]
    fn raw_values_become_one_shared_state() {
        let raw = Raw {
            buttons: 0x1000 | 0x0001 | 0x0200,
            triggers: [255, 10],
            axes: [i16::MIN, i16::MAX, 0, i16::MIN],
        };
        let state = raw.state();
        let (left, right) = (state.sticks[0].unwrap(), state.sticks[1].unwrap());
        // Góra w XInput jest dodatnia, a na ekranie ujemna.
        assert_eq!((left.x, left.y), (-1., -1.));
        assert_eq!((right.x, right.y), (0., 1.));
        assert_eq!(state.triggers[0], Some(1.));
        let expected = [
            Button::South,
            Button::Up,
            Button::RightShoulder,
            Button::LeftTrigger,
        ];
        assert_eq!(state.buttons, expected.into_iter().collect());
        assert_eq!(Raw::default().state().buttons, Buttons::default());
    }

    #[test]
    fn only_four_battery_levels_exist() {
        let levels: Vec<_> = (0..4).map(|n| Level::new(n).unwrap().percent()).collect();
        assert!(levels.is_sorted());
        assert_eq!(levels, [5, 25, 60, 100]);
        assert_eq!(Level::new(4), None);
    }

    #[test]
    #[ignore = "Odczyt podłączonych padów z Windows, bez wibracji"]
    fn connected_pads_are_listed() {
        for slot in system::slots().unwrap() {
            let battery = system::battery(slot.index);
            eprintln!("{slot:04x?} bateria {battery:?}");
        }
    }
}
