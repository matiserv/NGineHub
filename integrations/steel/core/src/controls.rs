//! Opis prostych ustawień: co widzi użytkownik i jaki pakiet to ustawia.
//! Tabele modeli składają się z tych opisów, więc nowy model to nowe wiersze.

use std::sync::Arc;

use ngine_core::device::{Choice, Input, Setting, Settings, Unit, Value};
use ngine_core::t;

use crate::settings::Values;

#[derive(Clone, Copy, Debug)]
pub enum Kind {
    Switch,
    Choice(fn() -> Arc<[Choice]>),
    Range {
        min: u32,
        max: u32,
        step: u32,
        unit: Unit,
    },
}

/// Jak wartość trafia do pakietu, zaraz za kodem polecenia.
#[derive(Clone, Copy, Debug)]
pub enum Shape {
    Byte,
    /// Bajt dla wyłączonego i włączonego, gdy nie są to 0 i 1.
    Switch {
        off: u8,
        on: u8,
    },
    /// Włącznik, przerwa i poziom.
    Level(&'static [u8]),
    /// Minuty wysłane jako sekundy, starszy bajt pierwszy.
    Seconds,
    /// Wielokrotność na dwóch bajtach, młodszy pierwszy.
    Times(u16),
    /// Sekundy wysłane jako 32-bitowe milisekundy.
    Milliseconds,
    /// Dziesiątki minut.
    Tens,
    /// Numer na liście wyboru.
    Index,
    /// Osobny kod dla każdej wartości.
    Codes(&'static [(u32, &'static [u8])]),
    /// Ta sama liczba dwa razy.
    Twice,
    /// Procent rozciągnięty na cały bajt.
    WholeByte,
}

#[derive(Clone, Copy, Debug)]
pub struct Control {
    pub setting: Setting,
    pub kind: Kind,
    /// Wartość w panelu, dopóki nie znamy prawdziwej.
    initial: u32,
    command: &'static [u8],
    shape: Shape,
    /// Kolejne polecenia z tą samą wartością, np. dla innych stref.
    repeated: &'static [&'static [u8]],
    /// Pakiety wymagane przed poleceniem i po nim.
    before: &'static [&'static [u8]],
    after: &'static [&'static [u8]],
}

pub const fn control(setting: Setting, command: &'static [u8], kind: Kind) -> Control {
    Control {
        setting,
        kind,
        initial: 0,
        command,
        shape: Shape::Byte,
        repeated: &[],
        before: &[],
        after: &[],
    }
}

pub const fn switch(setting: Setting, command: &'static [u8]) -> Control {
    control(setting, command, Kind::Switch)
}

pub const fn choice(
    setting: Setting,
    command: &'static [u8],
    options: fn() -> Arc<[Choice]>,
) -> Control {
    control(setting, command, Kind::Choice(options))
}

/// Kolejne liczby całkowite. Zaczyna od największej, bo tak jest fabrycznie
/// z jasnością i czułością mikrofonu.
pub const fn range(setting: Setting, command: &'static [u8], min: u32, max: u32) -> Control {
    let kind = Kind::Range {
        min,
        max,
        step: 1,
        unit: Unit::Level,
    };
    control(setting, command, kind).starting_at(max)
}

pub const fn percent(setting: Setting, command: &'static [u8]) -> Control {
    let kind = Kind::Range {
        min: 0,
        max: 100,
        step: 1,
        unit: Unit::Percent,
    };
    control(setting, command, kind).starting_at(100)
}

impl Control {
    pub const fn starting_at(mut self, initial: u32) -> Self {
        self.initial = initial;
        self
    }

    pub const fn shaped(mut self, shape: Shape) -> Self {
        self.shape = shape;
        self
    }

    pub const fn repeated(mut self, commands: &'static [&'static [u8]]) -> Self {
        self.repeated = commands;
        self
    }

    pub const fn wrapped(
        mut self,
        before: &'static [&'static [u8]],
        after: &'static [&'static [u8]],
    ) -> Self {
        self.before = before;
        self.after = after;
        self
    }

    pub fn input(&self, known: Option<Value>) -> Input {
        let number = match known {
            Some(Value::Number(number)) => number,
            _ => self.initial,
        };
        match self.kind {
            Kind::Switch => Input::Toggle(match known {
                Some(Value::Toggle(on)) => on,
                _ => self.initial != 0,
            }),
            Kind::Choice(options) => Input::choice(number, &options()),
            Kind::Range {
                min,
                max,
                step,
                unit,
            } => Input::range(number, min..=max, step, unit),
        }
    }

    /// Czy urządzenie zna tę wartość. Panel wysyła tylko takie, ale polecenie
    /// przychodzi z innego procesu.
    pub fn accepts(&self, value: Value) -> bool {
        match (self.kind, value) {
            (Kind::Switch, Value::Toggle(_)) => true,
            (Kind::Choice(options), Value::Number(n)) => options().iter().any(|o| o.value == n),
            (Kind::Range { min, max, step, .. }, Value::Number(n)) => {
                (min..=max).contains(&n) && (n - min).is_multiple_of(step)
            }
            _ => false,
        }
    }

    /// Pakiety bez numeru raportu, w kolejności wysyłania.
    pub fn packets(&self, value: Value) -> Vec<Vec<u8>> {
        if !self.accepts(value) {
            return Vec::new();
        }
        let payload = self.payload(value);
        let commands = std::iter::once(&self.command).chain(self.repeated);
        let set = commands.map(|command| [command, &payload[..]].concat());
        let whole = |list: &'static [&'static [u8]]| list.iter().map(|bytes| bytes.to_vec());
        whole(self.before)
            .chain(set)
            .chain(whole(self.after))
            .collect()
    }

    fn payload(&self, value: Value) -> Vec<u8> {
        let number = match value {
            Value::Toggle(on) => on as u32,
            Value::Number(number) => number,
            Value::Colour(_) => return Vec::new(),
        };
        let byte = number as u8;
        match self.shape {
            Shape::Byte => vec![byte],
            Shape::Switch { off, on } => vec![if number != 0 { on } else { off }],
            Shape::Level(gap) => [&[(number > 0) as u8], gap, &[byte]].concat(),
            Shape::Seconds => (number as u16 * 60).to_be_bytes().to_vec(),
            Shape::Times(factor) => (number as u16 * factor).to_le_bytes().to_vec(),
            Shape::Milliseconds => (number * 1000).to_le_bytes().to_vec(),
            Shape::Tens => vec![byte / 10],
            Shape::Index => vec![self.position(number).unwrap_or(0) as u8],
            Shape::Codes(codes) => {
                let known = codes.iter().find(|(value, _)| *value == number);
                known.map_or(Vec::new(), |(_, code)| code.to_vec())
            }
            Shape::Twice => vec![byte; 2],
            Shape::WholeByte => vec![whole_byte(number)],
        }
    }

    fn position(&self, number: u32) -> Option<usize> {
        let Kind::Choice(options) = self.kind else {
            return None;
        };
        options().iter().position(|option| option.value == number)
    }

    /// Bajt z odpowiedzi jako wartość ustawienia.
    pub fn read(&self, raw: u8) -> Option<Value> {
        if let Kind::Switch = self.kind {
            let (off, on) = match self.shape {
                Shape::Switch { off, on } => (off, on),
                _ => (0, 1),
            };
            return (raw == off || raw == on).then_some(Value::Toggle(raw == on));
        }
        let number = match (self.shape, self.kind) {
            (Shape::Index, Kind::Choice(options)) => options().get(raw as usize)?.value,
            (Shape::Tens, _) => raw as u32 * 10,
            _ => raw as u32,
        };
        let known = match self.kind {
            Kind::Range { min, max, .. } => (min..=max).contains(&number),
            // Nieznana pozycja listy zostaje widoczna jako „Inne”.
            _ => true,
        };
        known.then_some(Value::Number(number))
    }
}

/// Procent na 0–255, zaokrąglony tak samo jak w tabelach steelmc.
pub fn whole_byte(percent: u32) -> u8 {
    ((percent.min(100) * 255 + 50) / 100) as u8
}

pub fn describe(controls: &[Control], known: &Values, settings: Settings) -> Settings {
    controls.iter().fold(settings, |settings, control| {
        let value = known.get(control.setting);
        settings.with(control.setting, control.input(value))
    })
}

/// Pakiety dla zmienionych ustawień, w kolejności z tabeli.
pub fn changes(controls: &[Control], wanted: &Values, changed: &[Setting]) -> Vec<Vec<u8>> {
    controls
        .iter()
        .filter(|control| changed.contains(&control.setting))
        .filter_map(|control| Some(control.packets(wanted.get(control.setting)?)))
        .flatten()
        .collect()
}

/// Pozycje listy czasów. Zero wyłącza funkcję.
pub fn minutes(times: &[u8]) -> Arc<[Choice]> {
    let label = |minutes: u8| match minutes {
        0 => t!("device.off"),
        1 => "1 min",
        5 => "5 min",
        10 => "10 min",
        15 => "15 min",
        20 => "20 min",
        30 => "30 min",
        45 => "45 min",
        60 => "60 min",
        90 => "90 min",
        120 => "120 min",
        _ => "?",
    };
    let choice = |&minutes: &u8| (minutes as u32, label(minutes));
    Choice::list(&times.iter().map(choice).collect::<Vec<_>>())
}

/// Częstotliwości odpytywania i ich nazwy, wspólne dla myszy i klawiatur.
pub const RATES: [(u32, &str); 6] = [
    (125, "125 Hz"),
    (250, "250 Hz"),
    (500, "500 Hz"),
    (1000, "1000 Hz"),
    (2000, "2000 Hz"),
    (4000, "4000 Hz"),
];

#[cfg(test)]
mod tests {
    use super::*;

    fn times() -> Arc<[Choice]> {
        minutes(&[0, 1, 5, 10])
    }

    #[test]
    fn values_are_encoded_and_read_back_the_same_way() {
        let timeout = choice(Setting::SleepTime, &[0xc1], times).shaped(Shape::Index);
        assert_eq!(timeout.packets(Value::Number(5)), [vec![0xc1, 2]]);
        assert_eq!(timeout.read(2), Some(Value::Number(5)));
        assert_eq!(timeout.read(9), None);
        let gain = switch(Setting::HighGain, &[0x27]).shaped(Shape::Switch { off: 1, on: 2 });
        assert_eq!(gain.packets(Value::Toggle(true)), [vec![0x27, 2]]);
        assert_eq!(gain.read(1), Some(Value::Toggle(false)));
        assert_eq!(gain.read(0), None);
        let volume = range(Setting::MicrophoneVolume, &[0x37], 1, 10);
        assert_eq!(volume.read(11), None);
    }

    #[test]
    fn values_the_device_does_not_know_are_never_sent() {
        let volume = range(Setting::MicrophoneVolume, &[0x37], 1, 10);
        for value in [Value::Number(0), Value::Number(11), Value::Toggle(true)] {
            assert!(volume.packets(value).is_empty());
        }
        let timeout = choice(Setting::SleepTime, &[0xa3], times);
        assert!(timeout.packets(Value::Number(7)).is_empty());
    }

    #[test]
    fn a_command_can_need_packets_around_it_and_one_for_each_zone() {
        let sidetone = percent(Setting::Sidetone, &[1]).wrapped(&[&[7]], &[&[8]]);
        assert_eq!(
            sidetone.packets(Value::Number(9)),
            [vec![7], vec![1, 9], vec![8]]
        );
        let brightness = range(Setting::Brightness, &[5, 1], 1, 8).repeated(&[&[5, 2]]);
        assert_eq!(
            brightness.packets(Value::Number(3)),
            [vec![5, 1, 3], vec![5, 2, 3]]
        );
    }

    #[test]
    fn percent_matches_the_published_table() {
        for (percent, byte) in [(0, 0), (1, 3), (10, 26), (41, 105), (47, 120), (100, 255)] {
            assert_eq!(whole_byte(percent), byte, "{percent}");
        }
    }
}
