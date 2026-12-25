//! Krzywe osi. Liczy je sterownik Logitech `logi_joy_xlcore`, zanim raport
//! kierownicy trafi do gry, więc działają także bez G HUB.
//!
//! Opis kanału pochodzi z obserwacji G HUB i sterownika, nie z dokumentacji.
//! Sterownik sam sprawdza długość danych i granice wartości.

use std::fs::{File, OpenOptions};
use std::os::windows::io::AsRawHandle;

use anyhow::{Context, Result};
use lifengine_core::config::Axis;
use windows::Win32::Foundation::HANDLE;
use windows::Win32::System::IO::DeviceIoControl;
use windows_core::GUID;

use crate::interface;

const INTERFACE: GUID = GUID::from_u128(0x1abc05c0_c378_41b9_9cef_df1aba82b015);

const SET_CURVE: u32 = 0x22_2460;
const GET_PROPERTY: u32 = 0x22_2468;
const SET_PROPERTY: u32 = 0x22_246c;

const COMBINED_PEDALS: u32 = 5;
const RANGE: u32 = 0x15;

pub struct Axes {
    file: File,
    /// Numer modelu w sterowniku, z `Model::axes`.
    model: u32,
}

impl Axes {
    /// Bez G HUB na dysku tego sterownika nie ma.
    pub fn open(model: u32) -> Result<Self> {
        let paths = interface::paths(&INTERFACE);
        let path = paths
            .first()
            .context(ngine_core::t!("life.error.axes_missing"))?;
        let file = OpenOptions::new()
            .read(true)
            .write(true)
            .open(path)
            .context(ngine_core::t!("life.error.axes_open"))?;
        Ok(Self { file, model })
    }

    /// Czułość 0–100 działa od razu we wszystkich programach. Zostaje po
    /// zamknięciu programu, do odłączenia kierownicy.
    ///
    /// Sterownik liczy krzywą między końcami osi, które już widział, więc po
    /// podłączeniu każda oś musi raz dojść do obu końców.
    pub fn set_curve(&self, axis: Axis, sensitivity: u8) -> Result<()> {
        self.control(
            SET_CURVE,
            &curve_words(self.model, axis, sensitivity),
            &mut [],
        )
        .context(ngine_core::t!("life.error.axes_curve"))
    }

    /// Gaz i hamulec na jednej osi, dla starszych gier.
    pub fn combine_pedals(&self, on: bool) -> Result<()> {
        self.control(
            SET_PROPERTY,
            &[self.model, COMBINED_PEDALS, on.into()],
            &mut [],
        )
        .context(ngine_core::t!("life.error.axes_combine"))
    }

    pub fn combined_pedals(&self) -> Result<bool> {
        Ok(self.property(COMBINED_PEDALS)? != 0)
    }

    /// Zakres, jaki zna sterownik, w stopniach.
    pub fn range(&self) -> Result<u32> {
        self.property(RANGE)
    }

    fn property(&self, property: u32) -> Result<u32> {
        let question = [self.model, property, 0];
        let mut answer = question;
        self.control(GET_PROPERTY, &question, &mut answer)
            .context(ngine_core::t!("life.error.axes_timeout"))?;
        Ok(answer[2])
    }

    fn control(&self, code: u32, input: &[u32], output: &mut [u32]) -> Result<()> {
        let mut count = 0;
        unsafe {
            DeviceIoControl(
                HANDLE(self.file.as_raw_handle()),
                code,
                Some(input.as_ptr().cast()),
                size_of_val(input) as u32,
                (!output.is_empty()).then_some(output.as_mut_ptr().cast()),
                size_of_val(output) as u32,
                Some(&mut count),
                None,
            )?;
        }
        Ok(())
    }
}

/// Dziesięć liczb, które G HUB wysyła dla jednej osi.
fn curve_words(model: u32, axis: Axis, sensitivity: u8) -> [u32; 10] {
    let axis = match axis {
        Axis::Wheel => 0,
        Axis::Gas => 2,
        Axis::Brake => 3,
        Axis::Clutch => 4,
    };
    // Po czułości idą: największa wartość osi w procentach i strefa martwa.
    [
        model,
        0,
        axis,
        1,
        sensitivity.min(100).into(),
        100,
        0,
        0,
        3,
        0,
    ]
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn curve_matches_what_g_hub_sends() {
        assert_eq!(
            curve_words(0x3f, Axis::Brake, 70),
            [0x3f, 0, 3, 1, 70, 100, 0, 0, 3, 0]
        );
        assert_eq!(curve_words(0x3f, Axis::Wheel, 255)[4], 100);
    }
}
