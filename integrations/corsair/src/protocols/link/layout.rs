//! Numery kanałów są stałe także wtedy, gdy jeden z portów jest pusty.
//! Numer seryjny zajmuje miejsce w odpowiedzi, ale nie jest potrzebny do RGB.

use ngine_core::{config::Rgb, device::Error, lights::argb, live::Frame, t};

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(super) enum Problem {
    Io(Error),
    Truncated,
    Unsupported { kind: u8, variant: u8, slot: u8 },
    NoLights,
}

impl Problem {
    pub fn message(self) -> String {
        match self {
            Self::Unsupported {
                kind,
                variant,
                slot,
            } => {
                t!("corsair.link.unknown", kind, variant, slot)
            }
            Self::NoLights => t!("corsair.link.empty").into(),
            _ => Error::from(self).message().into(),
        }
    }
}

impl From<Error> for Problem {
    fn from(error: Error) -> Self {
        Self::Io(error)
    }
}

impl From<Problem> for Error {
    fn from(problem: Problem) -> Self {
        match problem {
            Problem::Io(error) => error,
            Problem::Truncated => Self::UnexpectedReply,
            Problem::Unsupported { .. } => Self::OtherModel,
            Problem::NoLights => Self::LightingUnavailable,
        }
    }
}

#[derive(Clone, Copy, Debug, Default)]
pub(super) struct Firmware(u8, u8, u16);

impl Firmware {
    pub fn parse(data: &[u8]) -> Result<Self, Error> {
        let [_, _, _, _, major @ 1..=254, minor, low, high, ..] = *data else {
            return Err(Error::UnexpectedReply);
        };
        Ok(Self(major, minor, u16::from_le_bytes([low, high])))
    }

    fn slots(self) -> u8 {
        if (self.0, self.1) >= (2, 4) { 12 } else { 7 }
    }
}

#[derive(Clone, Debug)]
pub(super) struct Module {
    pub slot: u8,
    pub port: u8,
    pub name: &'static str,
    pub visible: usize,
    physical: usize,
    aio: bool,
}

impl Module {
    pub fn label(&self) -> String {
        t!("corsair.link.port", self.port, self.slot, self.name)
    }

    fn find(slot: u8, port: u8, kind: u8, variant: u8) -> Result<Self, Problem> {
        let (name, physical) = match (kind, variant) {
            (0x01, 0) => ("QX RGB", 34),
            (0x02, 0) => ("LX RGB", 18),
            (0x03, 0) => ("RX RGB MAX", 8),
            (0x04, 0) => ("RX MAX", 0),
            (0x0f, 0) => ("RX RGB", 8),
            (0x13, 0) => ("RX", 0),
            (0x10, 0) => ("VRM", 0),
            (0x06, 0) => ("Pump LCD", 24),
            (0x07, 0 | 4) => ("H100i", 20),
            (0x07, 1) => ("H115i", 20),
            (0x07, 2 | 5) => ("H150i", 20),
            (0x07, 3) => ("H170i", 20),
            (0x11, 0 | 4) => ("TITAN 240", 20),
            (0x11, 1) => ("TITAN 280", 20),
            (0x11, 2 | 5) => ("TITAN 360", 20),
            (0x11, 3) => ("TITAN 420", 20),
            (0x05, 1) => ("9000D RGB AIRFLOW", 22),
            (0x05, 2) => ("5000T RGB", 160),
            (0x09, 0 | 1) => ("XC7 ELITE", 24),
            (0x0a, 0) => ("XG3 HYBRID", 0),
            (0x0c, 0) => ("XD5 ELITE", 22),
            (0x0d, 0) => ("XG7 RGB", 16),
            (0x0e, 0) => ("XD5 ELITE LCD", 0), // ten sam pierścień co w 0C
            (0x19, 0) => ("XD6 ELITE", 22),
            (0x14, 0) => ("ORIGIN OA", 0),
            // Adapter może mieć własną długość. Pominięcie nieznanego
            // modułu przesunęłoby wszystkie następne pozycje w strumieniu.
            _ => {
                return Err(Problem::Unsupported {
                    kind,
                    variant,
                    slot,
                });
            }
        };
        Ok(Self {
            slot,
            port,
            name,
            physical,
            visible: physical,
            aio: matches!(kind, 7 | 0x11),
        })
    }
}

#[derive(Clone, Debug, Default)]
pub(super) struct Layout {
    firmware: Firmware,
    pub modules: Vec<Module>,
    pub brightness: u8,
}

impl Layout {
    pub fn parse(firmware: Firmware, data: &[u8]) -> Result<Self, Problem> {
        let [_, _, _, 0, 0x21, 0, count, mut_tail @ ..] = data else {
            return Err(Error::UnexpectedReply.into());
        };
        let slots = firmware.slots();
        if *count > 2 * slots {
            return Err(Error::UnexpectedReply.into());
        }
        let mut tail = mut_tail;
        let mut modules = Vec::new();
        let mut caps = [false; 2];
        let mut occupied = [0usize; 2];
        let mut leds = [0usize; 2];
        for slot in 1..=*count {
            let [_, _, kind, variant, _, _, _, length, more @ ..] = tail else {
                return Err(Problem::Truncated);
            };
            tail = more.get(usize::from(*length)..).ok_or(Problem::Truncated)?;
            if *length == 0 {
                continue;
            }
            let index = usize::from((slot - 1) / slots);
            let module = Module::find(slot, index as u8 + 1, *kind, *variant)?;
            caps[index] |= *kind == 6;
            occupied[index] += 1;
            leds[index] += module.physical;
            modules.push(module);
        }
        if leds == [0, 0] {
            return Err(Problem::NoLights);
        }
        for module in &mut modules {
            if module.aio && caps[usize::from(module.port - 1)] {
                module.visible = 16;
            }
        }
        // Dla obu kanałów stosujemy ten sam limit. Przy modułach o dużej
        // liczbie diod pilnujemy także progu odpowiadającego siedmiu QX.
        let limit = occupied
            .into_iter()
            .chain(leds.map(|n| n.div_ceil(34)))
            .max()
            .unwrap_or(0);
        let brightness =
            (100 - 10 * limit.saturating_sub(7).min(9) as u8).min(led_limit(leds[0].max(leds[1])));
        Ok(Self {
            firmware,
            modules,
            brightness,
        })
    }

    pub fn len(&self) -> usize {
        self.modules.iter().map(|module| module.visible).sum()
    }

    pub fn summary(&self) -> String {
        let Firmware(major, minor, build) = self.firmware;
        let version = format!("{major}.{minor}.{build}");
        t!("corsair.link.summary", version, self.len(), self.brightness)
    }

    pub fn hidden(&self) -> bool {
        self.modules
            .iter()
            .any(|module| module.visible != module.physical)
    }

    pub fn ports(&self) -> Vec<argb::Port> {
        self.modules
            .iter()
            .filter(|module| module.visible != 0)
            .map(|module| {
                let count = module.visible;
                let id = format!("output/link/{}/{}", module.port, module.slot);
                argb::Port::new(id, module.label(), count, count, count).limits(1, usize::MAX)
            })
            .collect()
    }

    pub fn frame(&self, frame: &Frame) -> Result<Vec<u8>, Error> {
        if frame.zones.len() != self.len() {
            return Err(Error::LightingUnavailable);
        }
        let mut payload = vec![0, 0, 0, 0, 0x12, 0];
        let scale = |v: u8| (u16::from(v) * u16::from(self.brightness) / 100) as u8;
        let mut colors = frame.zones.iter();
        for module in &self.modules {
            for &Rgb(r, g, b) in colors.by_ref().take(module.visible) {
                payload.extend([scale(r), scale(g), scale(b)]);
            }
            // Zachowaj cztery miejsca pod ekranem, by nie zmienić adresów
            // pierścienia i kolejnych wentylatorów.
            payload.resize(payload.len() + 3 * (module.physical - module.visible), 0);
        }
        let length = u16::try_from(payload.len() - 4).map_err(|_| Error::LightingUnavailable)?;
        payload[..2].copy_from_slice(&length.to_le_bytes());
        Ok(payload)
    }
}
fn led_limit(count: usize) -> u8 {
    match count {
        0..=238 => 100,
        239..=340 => 66,
        341..=442 => 33,
        _ => 10,
    }
}
#[test]
fn power_thresholds() {
    assert_eq!(
        [238, 272, 340, 374, 442, 443].map(led_limit),
        [100, 66, 66, 33, 33, 10]
    );
}
