//! Siła przez DirectInput, tą samą drogą, którą idą gry.

use std::ffi::c_void;
use std::thread::sleep;
use std::time::{Duration, Instant};

use anyhow::{Context, Result, ensure};
use lifengine_core::{ForceTest, Mode, Model, VENDOR};
use ngine_core::hid::{lent, usb_instance_for_hid};
use windows::Win32::Devices::HumanInterfaceDevice::*;
use windows::Win32::Foundation::HWND;
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DestroyWindow, WINDOW_EX_STYLE, WS_OVERLAPPEDWINDOW,
};
use windows_core::{BOOL, GUID, Interface, w};

/// Najwyższa siła, jakiej używa LogiNGine, w procentach możliwości kierownicy.
pub const MAX_FORCE: i32 = 35;
const LONGEST: Duration = Duration::from_secs(5);

/// Opis siły z jej własnymi parametrami, bez osi i czasu.
fn parameters<T>(specific: &mut T) -> DIEFFECT {
    DIEFFECT {
        dwSize: size_of::<DIEFFECT>() as u32,
        dwFlags: DIEFF_CARTESIAN | DIEFF_OBJECTOFFSETS,
        cbTypeSpecificParams: size_of::<T>() as u32,
        lpvTypeSpecificParams: (&raw mut *specific).cast(),
        ..Default::default()
    }
}

pub struct Force {
    input: IDirectInputDevice8W,
    window: HWND,
    // Po Stop, Unacquire i zwolnieniu interfejsu COM.
    _busy: lent::Busy,
}

fn with_driver<T>(instance: &str, start: impl FnOnce(lent::Busy) -> Result<T>) -> Result<T> {
    let busy = lent::enter(instance)?.context(ngine_core::t!("life.error.direct_missing"))?;
    start(busy)
}

impl Force {
    /// Przejmuje siłę na wyłączność. Nie uda się, gdy trzyma ją gra.
    pub fn open() -> Result<Self> {
        let (path, model) = crate::wheel::find().context(ngine_core::t!("life.error.no_wheel"))?;
        let instance =
            usb_instance_for_hid(&path).context(ngine_core::t!("life.error.direct_missing"))?;
        Self::for_instance(model, &instance)
    }

    /// Odczyt HID i siła DirectInput muszą dotyczyć tej samej kierownicy.
    pub fn for_wheel(wheel: &crate::wheel::Wheel) -> Result<Self> {
        Self::for_instance(wheel.model, &wheel.instance)
    }

    fn for_instance(model: &Model, instance: &str) -> Result<Self> {
        with_driver(instance, |busy| unsafe {
            // Wyliczanie urządzeń DirectInput może pytać także inne kontrolery.
            let _survey = lent::enter_any()?;
            let module = GetModuleHandleW(None)?.into();
            let mut raw = std::ptr::null_mut();
            DirectInput8Create(
                module,
                DIRECTINPUT_VERSION,
                &IDirectInput8W::IID,
                &mut raw,
                None,
            )?;
            let direct = IDirectInput8W::from_raw(raw);

            let mut found = Candidate::default();
            direct.EnumDevices(
                DI8DEVCLASS_GAMECTRL,
                Some(pick),
                (&raw mut found).cast(),
                DIEDFL_ATTACHEDONLY,
            )?;
            let found = found.select(model.native)?;
            let mut input = None;
            direct.CreateDevice(&found, &mut input, None)?;
            let input = input.context(ngine_core::t!("life.error.direct_open"))?;

            // DIPROP_GUIDANDPATH wskazuje rzeczywisty interfejs HID. Sam PID
            // nie wystarcza, bo podczas wykrywania można zamienić egzemplarze.
            let mut identity = DIPROPGUIDANDPATH {
                diph: DIPROPHEADER {
                    dwSize: size_of::<DIPROPGUIDANDPATH>() as u32,
                    dwHeaderSize: size_of::<DIPROPHEADER>() as u32,
                    dwObj: 0,
                    dwHow: DIPH_DEVICE,
                },
                ..Default::default()
            };
            input.GetProperty(std::ptr::without_provenance::<GUID>(12), &mut identity.diph)?;
            let length = identity
                .wszPath
                .iter()
                .position(|&w| w == 0)
                .context(ngine_core::t!("life.error.direct_missing"))?;
            let path = String::from_utf16(&identity.wszPath[..length])?;
            ensure!(
                usb_instance_for_hid(&path).as_deref() == Some(instance),
                ngine_core::t!("life.error.direct_mismatch")
            );

            // Wyłączność na siłę wymaga własnego okna. Zostaje niewidoczne.
            let window = CreateWindowExW(
                WINDOW_EX_STYLE::default(),
                w!("STATIC"),
                w!("LogiNGine"),
                WS_OVERLAPPEDWINDOW,
                0,
                0,
                0,
                0,
                None,
                None,
                Some(module),
                None,
            )?;
            let device = Self {
                input,
                window,
                _busy: busy,
            };
            device.prepare()?;
            Ok(device)
        })
    }

    fn prepare(&self) -> Result<()> {
        let mut axis = DIOBJECTDATAFORMAT {
            pguid: &GUID_XAxis,
            dwType: DIDFT_AXIS | DIDFT_ANYINSTANCE,
            ..Default::default()
        };
        let mut format = DIDATAFORMAT {
            dwSize: size_of::<DIDATAFORMAT>() as u32,
            dwObjSize: size_of::<DIOBJECTDATAFORMAT>() as u32,
            dwFlags: DIDF_ABSAXIS,
            dwDataSize: 4,
            dwNumObjs: 1,
            rgodf: &mut axis,
        };
        let mut abilities = DIDEVCAPS {
            dwSize: size_of::<DIDEVCAPS>() as u32,
            ..Default::default()
        };
        let mut no_centering = DIPROPDWORD {
            diph: DIPROPHEADER {
                dwSize: size_of::<DIPROPDWORD>() as u32,
                dwHeaderSize: size_of::<DIPROPHEADER>() as u32,
                dwObj: 0,
                dwHow: DIPH_DEVICE,
            },
            dwData: 0,
        };
        unsafe {
            self.input.SetDataFormat(&mut format)?;
            self.input.GetCapabilities(&mut abilities)?;
            ensure!(
                abilities.dwFlags & DIDC_FORCEFEEDBACK != 0,
                ngine_core::t!("life.error.direct_feedback")
            );
            self.input
                .SetCooperativeLevel(self.window, DISCL_EXCLUSIVE | DISCL_BACKGROUND)?;
            // Nazwy właściwości DirectInput to małe liczby udające wskaźniki.
            let centering = std::ptr::without_provenance::<GUID>(9);
            self.input.SetProperty(centering, &mut no_centering.diph)?;
            self.input
                .Acquire()
                .context(ngine_core::t!("life.error.wheel_busy"))?;
        }
        Ok(())
    }

    fn effect<T>(
        &self,
        kind: &GUID,
        specific: &mut T,
        time: Duration,
    ) -> Result<IDirectInputEffect> {
        let mut axes = [0u32];
        let mut direction = [0i32];
        let mut description = DIEFFECT {
            dwDuration: time.as_micros() as u32,
            dwGain: 10_000,
            dwTriggerButton: DIEB_NOTRIGGER,
            cAxes: 1,
            rgdwAxes: axes.as_mut_ptr(),
            rglDirection: direction.as_mut_ptr(),
            ..parameters(specific)
        };
        let mut effect = None;
        unsafe {
            self.input
                .CreateEffect(kind, &mut description, &mut effect, None)?
        };
        effect.context(ngine_core::t!("life.error.direct_create"))
    }

    /// Siła stała, na początku zerowa. Czas ma koniec, żeby sama zgasła, gdyby
    /// program zawisł.
    pub fn constant(&self) -> Result<Constant<'_>> {
        let effect = self.effect(
            &GUID_ConstantForce,
            &mut DICONSTANTFORCE::default(),
            LONGEST,
        )?;
        unsafe { effect.Start(1, 0)? };
        Ok(Constant(effect, std::marker::PhantomData))
    }

    /// Próba siły o podanej mocy w procentach. Kończy się sama albo gdy
    /// `go_on` zwróci fałsz.
    pub fn play(&self, test: ForceTest, percent: u8, go_on: &dyn Fn() -> bool) -> Result<()> {
        let power = i32::from(percent).min(MAX_FORCE);
        let time = Duration::from_secs(4);
        // Dodatnia siła w DirectInput pcha kierownicę w lewo.
        let sign = match test {
            ForceTest::Left => 1,
            ForceTest::Right => -1,
            ForceTest::Spring | ForceTest::Damper => {
                let mut condition = condition(power);
                let spring = test == ForceTest::Spring;
                let kind = if spring { &GUID_Spring } else { &GUID_Damper };
                return self.hold(self.effect(kind, &mut condition, time)?, time, go_on);
            }
            ForceTest::Vibration => {
                let mut sine = DIPERIODIC {
                    dwMagnitude: power as u32 * 100,
                    dwPeriod: 40_000,
                    ..Default::default()
                };
                let time = Duration::from_secs(2);
                return self.hold(self.effect(&GUID_Sine, &mut sine, time)?, time, go_on);
            }
        };
        // Moc rośnie przez pół sekundy, żeby nie szarpnęła rękami.
        const STEPS: i32 = 25;
        let constant = self.constant()?;
        for step in 1..=STEPS * 3 {
            if !go_on() {
                break;
            }
            constant.set(sign * power * step.min(STEPS) / STEPS)?;
            sleep(Duration::from_millis(20));
        }
        Ok(())
    }

    fn hold(
        &self,
        effect: IDirectInputEffect,
        time: Duration,
        go_on: &dyn Fn() -> bool,
    ) -> Result<()> {
        if !go_on() {
            return Ok(());
        }
        let start = Instant::now();
        unsafe {
            effect.Start(1, 0)?;
            while start.elapsed() < time && go_on() {
                sleep(Duration::from_millis(20));
            }
            effect.Stop()?;
        }
        Ok(())
    }
}

// Jednostką DirectInput jest jedna dziesięciotysięczna pełnej siły.
// Część urządzeń ignoruje nasycenie, więc ograniczamy też współczynniki.
fn condition(percent: i32) -> DICONDITION {
    let magnitude = percent.clamp(0, MAX_FORCE) * 100;
    DICONDITION {
        lPositiveCoefficient: magnitude,
        lNegativeCoefficient: magnitude,
        dwPositiveSaturation: magnitude as u32,
        dwNegativeSaturation: magnitude as u32,
        ..Default::default()
    }
}

/// Działająca siła stała. Znika razem z tym obiektem.
pub struct Constant<'a>(IDirectInputEffect, std::marker::PhantomData<&'a Force>);

impl Constant<'_> {
    /// Moc w procentach, dodatnia w lewo.
    pub fn set(&self, percent: i32) -> Result<()> {
        let mut force = DICONSTANTFORCE {
            lMagnitude: percent.clamp(-MAX_FORCE, MAX_FORCE) * 100,
        };
        let mut change = parameters(&mut force);
        unsafe { self.0.SetParameters(&mut change, DIEP_TYPESPECIFICPARAMS)? };
        Ok(())
    }
}

impl Drop for Constant<'_> {
    fn drop(&mut self) {
        let _ = unsafe { self.0.Stop() };
    }
}

impl Drop for Force {
    fn drop(&mut self) {
        unsafe {
            let _ = self.input.SendForceFeedbackCommand(DISFFC_STOPALL);
            let _ = self.input.Unacquire();
            let _ = DestroyWindow(self.window);
        }
    }
}

#[derive(Default)]
struct Candidate {
    first: Option<(u16, GUID)>,
    ambiguous: bool,
}

impl Candidate {
    fn consider(&mut self, product: u32, instance: GUID) {
        let pid = (product >> 16) as u16;
        if product as u16 == VENDOR && matches!(Model::of(pid), Some((_, Mode::Native))) {
            self.ambiguous = self.first.is_some();
            self.first = Some((pid, instance));
        }
    }

    fn select(self, expected: u16) -> Result<GUID> {
        ensure!(!self.ambiguous, ngine_core::t!("life.error.multiple"));
        let (pid, instance) = self
            .first
            .context(ngine_core::t!("life.error.direct_missing"))?;
        ensure!(
            pid == expected,
            ngine_core::t!("life.error.direct_mismatch")
        );
        Ok(instance)
    }
}

/// Numery producenta i produktu są w pierwszych bajtach GUID.
unsafe extern "system" fn pick(device: *mut DIDEVICEINSTANCEW, found: *mut c_void) -> BOOL {
    let (device, found) = unsafe { (&*device, &mut *found.cast::<Candidate>()) };
    found.consider(device.guidProduct.data1, device.guidInstance);
    (!found.ambiguous).into()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lending_waits_for_driver_startup_and_shutdown() {
        let key = format!("{:024x}{:08x}", 0xff1, std::process::id());
        let never = |_| -> Result<()> { panic!("driver started without permission") };
        assert!(with_driver("", never).is_err());
        std::thread::scope(|scope| {
            let (busy, lending) = with_driver(&key, |busy| {
                let lending = scope.spawn(|| lent::lend(&key).unwrap());
                let end = Instant::now() + Duration::from_secs(5);
                while !lent::is_lent(&key) {
                    assert!(Instant::now() < end);
                    sleep(Duration::from_millis(5));
                }
                assert!(!lending.is_finished());
                Ok((busy, lending))
            })
            .unwrap();
            // Symulowane Stop i Unacquire zajmują dłużej niż czas odświeżania.
            sleep(Duration::from_millis(250));
            assert!(!lending.is_finished());
            drop(busy);
            let _lent = lending.join().unwrap();
            assert!(with_driver(&key, never).is_err());
        });
    }

    #[test]
    fn force_output_must_match_the_single_observed_wheel() {
        let g29 = GUID::from_u128(1);
        let other = GUID::from_u128(2);
        let mut found = Candidate::default();
        found.consider(0xc24f_1234, other);
        found.consider(0xc260_046d, other);
        found.consider(0xc24f_046d, g29);
        assert_eq!(found.select(0xc24f).unwrap(), g29);
        let mut found = Candidate::default();
        found.consider(0xc29b_046d, other);
        assert!(found.select(0xc24f).is_err());
        let mut found = Candidate::default();
        found.consider(0xc24f_046d, g29);
        found.consider(0xc24f_046d, other);
        assert!(found.select(0xc24f).is_err());
    }

    #[test]
    fn spring_and_damper_use_the_same_limit_as_constant_force() {
        for (request, magnitude) in [(0, 0), (12, 1200), (35, 3500), (255, 3500)] {
            let effect = condition(request);
            assert_eq!(effect.lPositiveCoefficient, magnitude);
            assert_eq!(effect.lNegativeCoefficient, magnitude);
            assert_eq!(effect.dwPositiveSaturation, magnitude as u32);
            assert_eq!(effect.dwNegativeSaturation, magnitude as u32);
        }
    }
}
