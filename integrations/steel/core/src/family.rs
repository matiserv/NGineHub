//! Urządzenie opisane samą tabelą: co można ustawić, jak odczytać stan
//! i jak go zapisać. Tak działa większość słuchawek, mikrofony, głośniki
//! i starsze klawiatury.

use std::time::Duration;

use ngine_core::device::{Error, Origin, Setting, Settings, Storage};
use serde::{Deserialize, Serialize};

use crate::controls::{self, Control};
use crate::onboard_eq::{self, Scale};
use crate::packet::Packet;
use crate::settings::{self, Adjustable, Port, Reading, Values, Wire};

/// Co znaczy bajt odpowiedzi.
#[derive(Clone, Copy, Debug)]
pub enum Field {
    /// Procent baterii. Przy dwóch polach liczy się słabsza.
    Percent,
    /// Cztery kreski.
    Bars,
    /// Zakres baterii od – do.
    Between(u8, u8),
    /// Połączone, gdy bajt jest równy.
    Online(u8),
    /// Wyłączone, gdy bajt jest równy.
    Offline(u8),
    Charging(u8),
    Game,
    Chat,
    Muted(u8),
    /// Bieżąca wartość ustawienia.
    Value(Setting),
}

#[derive(Clone, Copy, Debug)]
pub struct Query {
    pub command: &'static [u8],
    /// Odpowiedź zaczyna się kodem polecenia.
    pub tagged: bool,
    pub fields: &'static [(usize, Field)],
}

pub const fn query(command: &'static [u8], fields: &'static [(usize, Field)]) -> Query {
    Query {
        command,
        tagged: true,
        fields,
    }
}

#[derive(Debug)]
pub struct Family {
    /// Numer raportu, a zarazem pierwszy bajt poleceń nowszych słuchawek.
    pub id: u8,
    pub feature: bool,
    pub length: usize,
    pub port: Port,
    pub controls: &'static [Control],
    pub equaliser: Option<Scale>,
    pub queries: &'static [Query],
    /// Brak oznacza, że ustawienia znikną po odłączeniu.
    pub save: Option<&'static [u8]>,
    /// Prosi słuchawki, żeby pokrętło sterowało programem, a nie nimi.
    pub dial: Option<u8>,
    /// Pokrętło przysyła zdarzenia, które rozumiemy.
    pub has_dial: bool,
}

/// Większość urządzeń z ostatnich lat różni się od tego kilkoma polami.
pub const COMMON: Family = Family {
    id: 0,
    feature: false,
    length: 64,
    port: Port {
        interface: 3,
        page: 0xffc0,
    },
    controls: &[],
    equaliser: None,
    queries: &[],
    save: Some(&[0x09]),
    dial: None,
    has_dial: false,
};

/// Stan odczytany z urządzenia.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct HeadsetState {
    #[serde(default)]
    pub instance: Option<String>,
    #[serde(default)]
    pub battery_at: Option<std::time::SystemTime>,
    pub model: u16,
    pub connected: bool,
    pub battery: Option<u8>,
    pub charging: bool,
    pub muted: Option<bool>,
    pub dial: Option<(u8, u8)>,
    /// Ustawienia, które słuchawki same podały.
    pub values: Values,
}

impl HeadsetState {
    pub fn battery_level(&self) -> Option<u8> {
        self.battery
            .filter(|n| self.connected && *n <= 100 && crate::battery_fresh(self.battery_at))
    }
}

#[test]
fn a_missing_battery_answer_does_not_repeat_the_old_value() {
    const FAMILY: Family = Family {
        queries: &[query(
            &[0x1a],
            &[(1, Field::Online(3)), (2, Field::Percent)],
        )],
        ..COMMON
    };
    let family = &FAMILY;
    let mut state = family.initial_state(1);
    family.apply(0, &[0x1a, 3, 75], &mut state);
    assert_eq!(state.battery_level(), Some(75));
    state.dial = Some((41, 100));
    family.begin_query(&mut state);
    let mut misses = 0;
    for _ in 0..2 {
        family.finish_query(&mut state, &mut misses, false);
        assert!(state.connected);
        assert_eq!(state.dial, Some((41, 100)));
    }
    family.finish_query(&mut state, &mut misses, false);
    assert!(!state.connected);
    assert_eq!(state.dial, None);
    family.finish_query(&mut state, &mut misses, true);
    assert_eq!(misses, 0);
    assert_eq!(state.battery_level(), None);
    family.apply(0, &[0x1a, 3, 0], &mut state);
    assert_eq!(state.battery_level(), Some(0));
    family.apply(0, &[0x1a, 3, 255], &mut state);
    assert_eq!(state.battery_level(), None);
    family.apply(0, &[0x1a, 1, 65], &mut state);
    assert_eq!(state.battery_level(), None);
}

const PATIENCE: Duration = Duration::from_millis(150);

impl Family {
    fn packet(&self, bytes: impl Into<Vec<u8>>) -> Packet {
        let packet = Packet {
            feature: self.feature,
            ..Packet::write(self.id, bytes)
        };
        packet.padded(self.length)
    }

    fn control(&self, setting: Setting) -> Option<&'static Control> {
        self.controls.iter().find(|c| c.setting == setting)
    }

    fn reports_connection(&self) -> bool {
        let mut fields = self.queries.iter().flat_map(|query| query.fields);
        fields.any(|(_, field)| matches!(field, Field::Online(_) | Field::Offline(_)))
    }

    /// Brak świeżej baterii nie dowodzi odłączenia słuchawek.
    pub fn begin_query(&self, state: &mut HeadsetState) {
        state.battery = None;
        state.charging = false;
    }

    pub fn finish_query(&self, state: &mut HeadsetState, misses: &mut u8, answered: bool) {
        if answered || !self.reports_connection() {
            *misses = 0;
            return;
        }
        *misses = misses.saturating_add(1);
        if *misses >= 3 {
            state.connected = false;
            state.dial = None;
            state.muted = None;
        }
    }

    /// Stan przed pierwszą odpowiedzią. Kto nie umie powiedzieć, czy jest
    /// włączony, uchodzi za włączonego.
    pub fn initial_state(&self, model: u16) -> HeadsetState {
        HeadsetState {
            model,
            connected: !self.reports_connection(),
            ..Default::default()
        }
    }

    /// Oddaje pokrętło programowi albo z powrotem słuchawkom.
    pub fn dial(&self, on: bool) -> Option<Packet> {
        self.dial.map(|code| self.packet([code, on as u8]))
    }

    /// Zapytania o stan, które niczego nie zmieniają.
    pub fn queries(&self) -> Vec<Packet> {
        self.queries
            .iter()
            .map(|q| self.packet(q.command))
            .collect()
    }

    /// Obcina numer raportu, jeśli urządzenie go używa.
    fn body<'a>(&self, raw: &'a [u8]) -> &'a [u8] {
        &raw[raw.len().min((self.id != 0) as usize)..]
    }

    /// Czy to odpowiedź na zapytanie o tym numerze.
    pub fn answers(&self, query: usize, raw: &[u8]) -> bool {
        let Some(query) = self.queries.get(query) else {
            return false;
        };
        let body = self.body(raw);
        (!query.tagged || body.starts_with(query.command))
            && query.fields.iter().all(|(index, _)| *index < body.len())
    }

    pub fn apply(&self, query: usize, raw: &[u8], state: &mut HeadsetState) {
        if !self.answers(query, raw) {
            return;
        }
        let body = self.body(raw);
        let (mut battery, mut online, mut dial) = (None, None, (None, None));
        // W parze pchełek każde pole poziomu ma własny bit połączenia.
        // 0% prawidłowo połączonej słuchawki ma pierwszeństwo przed 80%.
        let mut members = self.queries[query].fields.iter().filter_map(|(at, field)| {
            if let Field::Online(value) = field {
                Some(body[*at] == *value)
            } else {
                None
            }
        });
        let paired = members.clone().count() == 2;
        let mut invalid = false;
        for (at, field) in self.queries[query].fields {
            let Some(byte) = body.get(*at).copied() else {
                continue;
            };
            let level = match field {
                Field::Percent => (byte <= 100).then_some(byte),
                Field::Bars => (byte <= 4).then(|| byte * 25),
                Field::Between(low, high) => (*high > *low && (*low..=*high).contains(&byte))
                    .then(|| (u16::from(byte - low) * 100 / u16::from(high - low)) as u8),
                _ => None,
            };
            if matches!(field, Field::Percent | Field::Bars | Field::Between(..))
                && (!paired || members.next() == Some(true))
            {
                if let Some(level) = level {
                    battery = Some(battery.map_or(level, |b: u8| b.min(level)));
                } else {
                    invalid = true;
                }
            }
            match field {
                Field::Online(v) => online = Some(online.unwrap_or(false) || byte == *v),
                Field::Offline(v) => online = Some(byte != *v),
                Field::Charging(v) => state.charging = byte == *v,
                Field::Muted(v) => state.muted = Some(byte == *v),
                Field::Game => dial.0 = Some(byte.min(100)),
                Field::Chat => dial.1 = Some(byte.min(100)),
                Field::Value(setting) => {
                    if let Some(value) = self.control(*setting).and_then(|c| c.read(byte)) {
                        state.values.set(*setting, value);
                    }
                }
                _ => {}
            }
        }
        let has_level = self.queries[query]
            .fields
            .iter()
            .any(|(_, field)| matches!(field, Field::Percent | Field::Bars | Field::Between(..)));
        if has_level {
            state.battery = battery.filter(|_| !invalid);
            if state.battery.is_some()
                && state
                    .battery_at
                    .and_then(|time| time.elapsed().ok())
                    .is_none_or(|age| age >= Duration::from_secs(5))
            {
                state.battery_at = Some(std::time::SystemTime::now());
            }
        }
        state.connected = online.unwrap_or(state.connected);
        if !state.connected {
            state.dial = None;
            state.muted = None;
        }
        if let (Some(game), Some(chat), true) = (dial.0, dial.1, state.connected) {
            state.dial = Some((game, chat));
        }
    }

    /// Zdarzenie wysłane bez pytania. `true`: warto zapytać o stan od nowa.
    pub fn event(&self, raw: &[u8], state: &mut HeadsetState) -> bool {
        match self.body(raw) {
            [0x45, game, chat, ..] if self.has_dial => {
                state.dial = Some(((*game).min(100), (*chat).min(100)));
                false
            }
            [code, ..] => (0xb0..=0xc5).contains(code),
            [] => false,
        }
    }

    /// Brak odpowiedzi nie jest błędem, bo wyłączone słuchawki milczą.
    fn state(&self, wire: &mut dyn Wire) -> Result<HeadsetState, Error> {
        let mut state = self.initial_state(0);
        for (n, question) in self.queries().iter().enumerate() {
            let reply = settings::ask(wire, question, PATIENCE, |raw| self.answers(n, raw))?;
            if let Some(reply) = reply {
                self.apply(n, &reply, &mut state);
            }
        }
        Ok(state)
    }

    fn reads(&self, setting: Setting) -> bool {
        let mut fields = self.queries.iter().flat_map(|query| query.fields);
        fields.any(|(_, field)| matches!(field, Field::Value(own) if *own == setting))
    }

    fn storage(&self) -> Storage {
        match self.save {
            Some(_) => Storage::Device,
            None => Storage::UntilReconnected,
        }
    }
}

impl Adjustable for Family {
    fn describe(&self, reading: &Reading) -> Settings {
        let settings = Settings::new(self.storage(), Origin::Device);
        let mut settings = controls::describe(self.controls, &reading.values, settings);
        if let Some(scale) = self.equaliser {
            settings = scale.describe(&reading.values, settings);
        }
        settings.battery_percent = reading.battery;
        settings::mark_origin(&mut settings, |setting| self.reads(setting));
        settings
    }

    fn reshape(&self, changed: Setting, draft: Settings) -> Settings {
        match self.equaliser {
            Some(scale) => scale.reshape(changed, draft),
            None => draft,
        }
    }

    /// Korektor idzie jednym pakietem, ze wszystkimi pasmami.
    fn written(&self, wanted: &Values, changed: &[Setting]) -> Vec<Setting> {
        let equaliser = changed.iter().copied().any(onboard_eq::is_part);
        let sent =
            |own: &Setting| changed.contains(own) || (equaliser && onboard_eq::is_part(*own));
        let all = wanted.iter().map(|(setting, _)| setting);
        all.filter(sent).collect()
    }

    fn read(&self, wire: &mut dyn Wire) -> Result<Reading, Error> {
        let state = self.state(wire)?;
        if !state.connected {
            return Err(Error::Asleep);
        }
        Ok(Reading {
            battery: state.battery,
            values: state.values,
            ..Default::default()
        })
    }

    fn write(
        &self,
        wire: &mut dyn Wire,
        wanted: &Values,
        changed: &[Setting],
    ) -> Result<(), Error> {
        // Nadajnik przyjmuje polecenia także za wyłączone słuchawki i wtedy
        // przepadają bez śladu.
        if !self.state(wire)?.connected {
            return Err(Error::Asleep);
        }
        let mut packets = controls::changes(self.controls, wanted, changed);
        if changed.iter().copied().any(onboard_eq::is_part) {
            packets.extend(self.equaliser.map(|scale| scale.packet(wanted)));
        }
        packets.extend(self.save.map(<[u8]>::to_vec));
        packets
            .into_iter()
            .try_for_each(|bytes| wire.send(&self.packet(bytes)))
    }
}
