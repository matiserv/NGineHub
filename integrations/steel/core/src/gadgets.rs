//! Urządzenia, które mają tylko ustawienia ze wspólnego panelu: mikrofony,
//! głośniki i myszy z częściowo poznanym protokołem.
//!
//! Polecenia według projektu steelmc (licencja MIT).

use std::sync::Arc;

use ngine_core::device::{Choice, Setting, Unit};
use ngine_core::t;

use crate::boards::rate;
use crate::controls::{
    Control, Kind as Range, RATES, Shape, choice, control, percent, range, switch,
};
use crate::family::{COMMON, Family, Field, Query};
use crate::onboard_eq::Scale;
use crate::settings::{Adjustable, Port};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Mouse,
    Microphone,
    Speakers,
}

#[derive(Debug)]
pub struct Model {
    pub pid: u16,
    pub name: &'static str,
    pub kind: Kind,
    family: &'static Family,
}

const fn model(pid: u16, name: &'static str, kind: Kind, family: &'static Family) -> Model {
    Model {
        pid,
        name,
        kind,
        family,
    }
}

pub static MODELS: [Model; 12] = [
    model(0x137c, "Sensei Wireless", Kind::Mouse, &SENSEI_WIRELESS),
    model(0x137e, "Sensei Wireless", Kind::Mouse, &SENSEI_WIRELESS),
    model(0x1709, "Rival 50 MSI", Kind::Mouse, &RIVAL_50),
    model(0x1386, "The Sims 4", Kind::Mouse, &RIVAL_50),
    model(0x1800, "Sensei [RAW] Optical RGB", Kind::Mouse, &SENSEI_RAW),
    model(0x1826, "Sensei [RAW] Optical v2", Kind::Mouse, &SENSEI_RAW),
    model(
        0x1890,
        "Aerox 3 Wireless Gen 2",
        Kind::Mouse,
        &AEROX_3_DONGLE,
    ),
    model(
        0x1892,
        "Aerox 3 Wireless Gen 2",
        Kind::Mouse,
        &AEROX_3_CABLE,
    ),
    model(0x1b04, "Alias", Kind::Microphone, &ALIAS),
    model(0x1b06, "Alias Pro", Kind::Microphone, &ALIAS_PRO),
    model(0x1a00, "Arena 7", Kind::Speakers, &ARENA_7),
    model(0x1a05, "Arena 9", Kind::Speakers, &ARENA_9),
];

pub fn find(pid: u16) -> Option<&'static Model> {
    MODELS.iter().find(|model| model.pid == pid)
}

pub fn adjustable(pid: u16) -> Option<(Port, &'static dyn Adjustable)> {
    let family = find(pid)?.family;
    Some((family.port, family))
}

// --- Myszy --------------------------------------------------------------------

const OLD_MOUSE: Family = Family {
    length: 32,
    port: Port {
        interface: 0,
        page: 0xffc0,
    },
    ..COMMON
};

static SENSEI_WIRELESS: Family = Family {
    controls: &[range(Setting::LiftOff, &[0x0b, 0], 0, 4).starting_at(0)],
    save: None,
    ..OLD_MOUSE
};

static RIVAL_50: Family = Family {
    controls: &[rate(&[0x04, 0])],
    save: Some(&[0x09, 0]),
    ..OLD_MOUSE
};

static SENSEI_RAW: Family = Family {
    length: 64,
    controls: &[rate(&[0x54, 0])],
    save: None,
    ..OLD_MOUSE
};

/// Częstotliwość przez radio i na kablu. Kabel kończy się na 1000 Hz.
const RADIO_RATES: Shape = Shape::Codes(&[
    (4000, &[0, 2]),
    (2000, &[1, 2]),
    (1000, &[2, 2]),
    (500, &[3, 3]),
    (250, &[4, 4]),
    (125, &[5, 5]),
]);

const fn radio_rate(command: &'static [u8]) -> Control {
    choice(Setting::PollingRate, command, || Choice::list(&RATES))
        .starting_at(1000)
        .shaped(RADIO_RATES)
}

static AEROX_3_CABLE: Family = Family {
    controls: &[radio_rate(&[0x2b])],
    queries: &[Query {
        command: &[0x92],
        tagged: true,
        fields: &[(2, Field::Percent)],
    }],
    save: Some(&[0x11, 0]),
    ..COMMON
};

/// Źródło nie rozstrzyga, jakim kodem odbiornik zapisuje ustawienia i podaje
/// baterię, więc przez radio zmieniamy samą częstotliwość.
static AEROX_3_DONGLE: Family = Family {
    controls: &[radio_rate(&[0x6b])],
    save: None,
    ..COMMON
};

// --- Mikrofony ------------------------------------------------------------------

fn ring_light() -> Arc<[Choice]> {
    Choice::list(&[(0, t!("device.off")), (1, t!("steel.controls.steady"))])
}

const RING_LIGHT: Control = choice(Setting::Effect, &[0xad], ring_light).starting_at(1);
const SIDETONE: Control = range(Setting::Sidetone, &[0x33], 0, 10).starting_at(0);
const MUTE: Control = switch(Setting::MicrophoneMute, &[0x23]);

static ALIAS: Family = Family {
    controls: &[
        SIDETONE,
        MUTE,
        range(Setting::MicrophoneLight, &[0xab], 1, 10),
        RING_LIGHT,
    ],
    ..COMMON
};

/// Zasilanie 48 V pomijamy: włączone omyłkowo może uszkodzić mikrofon,
/// a panel nie pyta o potwierdzenie pojedynczego ustawienia.
static ALIAS_PRO: Family = Family {
    controls: &[
        SIDETONE,
        MUTE,
        percent(Setting::Volume, &[0x35]),
        RING_LIGHT,
    ],
    ..COMMON
};

// --- Głośniki -------------------------------------------------------------------

const fn minutes_up_to_an_hour(setting: Setting, command: &'static [u8]) -> Control {
    let kind = Range::Range {
        min: 0,
        max: 60,
        step: 1,
        unit: Unit::MinutesOrOff,
    };
    control(setting, command, kind)
}

const SLEEP: Control = minutes_up_to_an_hour(Setting::SleepTime, &[0x8f]).shaped(Shape::Times(60));

static ARENA_7: Family = Family {
    id: 6,
    length: 63,
    controls: &[SLEEP],
    equaliser: Some(Scale::Plain(20)),
    ..COMMON
};

static ARENA_9: Family = Family {
    id: 6,
    length: 63,
    controls: &[
        SLEEP,
        switch(Setting::Surround, &[0x51]),
        percent(Setting::ScreenBrightness, &[0x85]),
        minutes_up_to_an_hour(Setting::ScreenTimeout, &[0x83]),
    ],
    equaliser: Some(Scale::Plain(20)),
    ..COMMON
};

#[cfg(test)]
mod tests {
    use super::*;
    use crate::settings::fake::Recorder;
    use crate::settings::{Action, perform};
    use ngine_core::device::Value;

    fn sent(pid: u16, setting: Setting, value: u32) -> Vec<Vec<u8>> {
        let mut wire = Recorder::answering(&[(&[0x92], &[0x92, 0, 55])]);
        let action = Action::Write {
            wanted: vec![(setting, Value::Number(value))].into(),
            changed: vec![setting],
            shown_profile: None,
        };
        let (_, model) = adjustable(pid).unwrap();
        perform(model, &mut wire, &action).unwrap();
        wire.sent.retain(|packet| packet.bytes[0] != 0x92);
        wire.sent.iter().map(|packet| packet.raw()).collect()
    }

    #[test]
    fn commands_match_the_documentation() {
        let cable = sent(0x1892, Setting::PollingRate, 4000);
        assert_eq!(cable[0][..4], [0, 0x2b, 0, 2]);
        assert_eq!(cable[1][..3], [0, 0x11, 0]);
        let dongle = sent(0x1890, Setting::PollingRate, 125);
        assert_eq!(dongle[0][..4], [0, 0x6b, 5, 5]);
        assert_eq!(dongle.len(), 1);
        assert_eq!(sent(0x137c, Setting::LiftOff, 4)[0][..4], [0, 0x0b, 0, 4]);
        let sleep = sent(0x1a00, Setting::SleepTime, 10);
        assert_eq!(sleep[0][..4], [6, 0x8f, 0x58, 0x02]);
        assert_eq!(sleep[1][..2], [6, 9]);
        assert_eq!(sent(0x1b04, Setting::Effect, 0)[0][..3], [0, 0xad, 0]);
    }

    #[test]
    fn phantom_power_is_never_offered() {
        for control in ALIAS_PRO.controls {
            let packets = control.packets(Value::Number(1));
            assert!(packets.iter().all(|bytes| bytes[0] != 0x3b));
        }
    }

    #[test]
    fn aerox_reports_its_battery() {
        let mut wire = Recorder::answering(&[(&[0x92], &[0x92, 0, 55])]);
        let (_, model) = adjustable(0x1892).unwrap();
        let reading = perform(model, &mut wire, &Action::Read).unwrap();
        assert_eq!(reading.battery, Some(55));
    }
}
