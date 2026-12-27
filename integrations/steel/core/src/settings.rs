//! Rozmowa o ustawieniach zapisanych w urządzeniu. Uchwyt HID należy do
//! silnika, więc panel wysyła pytanie, a silnik je wykonuje.

use std::collections::BTreeMap;
use std::time::{Duration, Instant};

use ngine_core::device::{Error, Origin, Setting, Settings, Value};
use serde::{Deserialize, Serialize};

use crate::packet::Packet;
use crate::{gadgets, headsets, keyboards, lamps, mice, nova};

/// Wartości ustawień. W pliku i potoku to lista par, bo klucz JSON musi być
/// napisem.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(from = "Vec<(Setting, Value)>", into = "Vec<(Setting, Value)>")]
pub struct Values(BTreeMap<Setting, Value>);

impl From<Vec<(Setting, Value)>> for Values {
    fn from(list: Vec<(Setting, Value)>) -> Self {
        Self(list.into_iter().collect())
    }
}

impl From<Values> for Vec<(Setting, Value)> {
    fn from(values: Values) -> Self {
        values.0.into_iter().collect()
    }
}

impl Values {
    pub fn get(&self, setting: Setting) -> Option<Value> {
        self.0.get(&setting).copied()
    }

    pub fn number(&self, setting: Setting) -> Option<u32> {
        match self.get(setting)? {
            Value::Number(number) => Some(number),
            _ => None,
        }
    }

    pub fn is_on(&self, setting: Setting) -> Option<bool> {
        match self.get(setting)? {
            Value::Toggle(on) => Some(on),
            _ => None,
        }
    }

    pub fn set(&mut self, setting: Setting, value: Value) {
        self.0.insert(setting, value);
    }

    pub fn iter(&self) -> impl Iterator<Item = (Setting, Value)> {
        self.0.iter().map(|(setting, value)| (*setting, *value))
    }

    pub fn is_empty(&self) -> bool {
        self.0.is_empty()
    }

    /// Same wymienione ustawienia. Pozostałe panel mógł tylko założyć.
    pub fn only(&self, settings: &[Setting]) -> Self {
        let chosen = self.iter().filter(|(own, _)| settings.contains(own));
        Self(chosen.collect())
    }

    /// Wartości z `newer` mają pierwszeństwo.
    pub fn merge(&mut self, newer: &Self) {
        self.0.extend(newer.iter());
    }

    /// Wszystkie wartości kopii roboczej panelu.
    pub fn of(settings: &Settings) -> Self {
        let topics = settings.topics();
        let controls = topics.iter().flat_map(|(_, controls)| controls);
        Self(controls.map(|(s, input)| (*s, input.value())).collect())
    }
}

/// Pytanie o jeden egzemplarz, wskazany identyfikatorem USB.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Request {
    pub instance: String,
    pub action: Action,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub enum Action {
    Read,
    /// `wanted` zawiera komplet, bo część poleceń ustawia kilka wartości naraz.
    Write {
        wanted: Values,
        changed: Vec<Setting>,
        /// Profil, który pokazywała strona. Brak oznacza model bez profili albo
        /// panel starszy od silnika.
        #[serde(default)]
        shown_profile: Option<u8>,
    },
    SelectProfile(u8),
    /// Temporary edits from a checksum-verified profile preview. This must
    /// never go through the legacy keyboard profile save operation.
    ApexLive {
        bank: u8,
        source: String,
        wanted: Values,
        changed: Vec<Setting>,
    },
}

/// To, co urządzenie powiedziało o sobie. Silnik dokłada wartości, których
/// urządzenie nie podaje, a które sam kiedyś w nim zapisał.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Reading {
    pub values: Values,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub apex: Option<ApexPreview>,
    pub battery: Option<u8>,
    pub profile: Option<u8>,
    /// Ustawienia, które program sam zapisał i które nadal tam są. Pozostałe
    /// wartości spoza odczytu są tylko podpowiedzią.
    #[serde(default)]
    pub stored: Vec<Setting>,
}

/// No raw profile, key bindings, personal bitmaps or macros cross the IPC.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct ApexPreview {
    pub(crate) source: String,
    pub(crate) schema: u8,
    pub(crate) pairs: Vec<[u8; 3]>,
    pub(crate) applied: Values,
}

/// Otwarte urządzenie. W testach zastępuje je nagranie.
pub trait Wire {
    fn send(&mut self, packet: &Packet) -> Result<(), Error>;
    /// Jeden raport albo nic, gdy minął czas.
    fn receive(&mut self, timeout: Duration) -> Result<Option<Vec<u8>>, Error>;
    fn apex_channel(&self, _pid: u16) -> bool {
        false
    }
    fn apex_reply(&mut self) -> Result<Vec<u8>, Error> {
        Err(Error::Unavailable)
    }
    /// Wersja z deskryptora USB, np. 0x0416.
    fn release(&self) -> u16;
    fn pause(&mut self, time: Duration);
}

/// Nie pozwalamy, aby stały strumień raportów zagłodził rozmowę.
const MAX_DRAIN: usize = 32;
const TRIES: usize = 4;

/// Wysyła pytanie i czeka na odpowiedź, którą rozpozna `accepts`.
pub fn ask(
    wire: &mut dyn Wire,
    question: &Packet,
    patience: Duration,
    accepts: impl Fn(&[u8]) -> bool,
) -> Result<Option<Vec<u8>>, Error> {
    for _ in 0..MAX_DRAIN {
        if wire.receive(Duration::ZERO)?.is_none() {
            break;
        }
    }
    wire.send(question)?;
    let until = Instant::now() + patience;
    for _ in 0..MAX_DRAIN {
        let left = until.saturating_duration_since(Instant::now());
        match wire.receive(left)? {
            Some(reply) if accepts(&reply) => return Ok(Some(reply)),
            Some(_) => {}
            None => break,
        }
    }
    Ok(None)
}

/// Model, który umie zmienić ustawienia w sobie.
pub trait Adjustable: Sync {
    fn apex_pid(&self) -> Option<u16> {
        None
    }
    /// Opis dla panelu. Wartości spoza `reading` są początkowe.
    fn describe(&self, reading: &Reading) -> Settings;

    fn read(&self, wire: &mut dyn Wire) -> Result<Reading, Error>;

    /// Wysyła zmiany. Modele z profilami utrwala oddzielnie `perform`
    /// dopiero po sprawdzeniu, że numer pokazany w panelu jest nadal aktywny.
    fn write(&self, wire: &mut dyn Wire, wanted: &Values, changed: &[Setting])
    -> Result<(), Error>;

    /// Dopasowuje kopię roboczą panelu, gdy jedno ustawienie wynika z innego.
    fn reshape(&self, _changed: Setting, draft: Settings) -> Settings {
        draft
    }

    /// Wszystko, co trafiło do urządzenia razem ze zmianami, bo jedno polecenie
    /// ustawia czasem kilka wartości.
    fn written(&self, _wanted: &Values, changed: &[Setting]) -> Vec<Setting> {
        changed.to_vec()
    }

    /// Każdy profil w pamięci urządzenia ma własne wartości.
    fn has_profiles(&self) -> bool {
        false
    }

    /// Profil, do którego trafiłby teraz zapis. `None`, gdy nie da się go poznać.
    fn active_profile(&self, _wire: &mut dyn Wire) -> Result<Option<u8>, Error> {
        Ok(None)
    }

    fn select_profile(&self, _wire: &mut dyn Wire, _number: u8) -> Result<(), Error> {
        Err(Error::Unavailable)
    }
}

/// Kolekcja HID, która przyjmuje ustawienia modelu.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Port {
    pub interface: i32,
    pub page: u16,
}

pub fn find(pid: u16) -> Option<(Port, &'static dyn Adjustable)> {
    mice::adjustable(pid)
        .or_else(|| nova::adjustable(pid))
        .or_else(|| headsets::adjustable(pid))
        .or_else(|| keyboards::adjustable(pid))
        .or_else(|| lamps::adjustable(pid))
        .or_else(|| gadgets::adjustable(pid))
}

/// Wykonuje jedno pytanie. Udany zapis oznacza, że wszystko, co urządzenie
/// potrafi podać, zgadza się z życzeniem.
pub fn perform(
    model: &dyn Adjustable,
    wire: &mut dyn Wire,
    action: &Action,
) -> Result<Reading, Error> {
    match action {
        Action::Read => model.read(wire),
        Action::ApexLive {
            bank,
            source,
            wanted,
            changed,
        } => {
            let pid = model.apex_pid().ok_or(Error::Unavailable)?;
            crate::switches::preview::apply(wire, pid, *bank, source, wanted, changed)
        }
        Action::SelectProfile(number) => {
            if let Some(pid) = model.apex_pid() {
                return crate::switches::preview::load(wire, pid, *number);
            }
            model.select_profile(wire, *number)?;
            model.read(wire)
        }
        Action::Write {
            wanted,
            changed,
            shown_profile,
        } => {
            if changed.is_empty() {
                return model.read(wire);
            }
            if model.has_profiles() {
                let active = model.active_profile(wire)?.ok_or(Error::UnexpectedReply)?;
                if Some(active) != *shown_profile {
                    return Err(Error::ChangedMeanwhile);
                }
                model
                    .write(wire, wanted, changed)
                    .map_err(|_| Error::NotConfirmed)?;
                crate::boards::save_profile(wire, active).map_err(|_| Error::NotConfirmed)?;
                let checked =
                    confirmed(model, wire, wanted, changed).map_err(|_| Error::NotConfirmed)?;
                return if checked.profile == Some(active) {
                    Ok(checked)
                } else {
                    Err(Error::NotConfirmed)
                };
            }
            model.write(wire, wanted, changed)?;
            confirmed(model, wire, wanted, changed)
        }
    }
}

/// Urządzenie potrzebuje chwili, żeby podać nowe wartości, więc ponawiamy
/// tylko odczyt.
fn confirmed(
    model: &dyn Adjustable,
    wire: &mut dyn Wire,
    wanted: &Values,
    changed: &[Setting],
) -> Result<Reading, Error> {
    for _ in 0..TRIES {
        let reading = model.read(wire)?;
        let applied = changed.iter().all(|&setting| {
            let now = reading.values.get(setting);
            now.is_none() || now == wanted.get(setting)
        });
        if applied {
            return Ok(reading);
        }
        wire.pause(Duration::from_millis(150));
    }
    Err(Error::NotConfirmed)
}

/// Co wysłać po kliknięciu zapisu. Wartości początkowe są tylko domysłem, więc
/// nie mogą trafić do urządzenia razem z jedną zmianą użytkownika.
pub fn to_write(before: &Settings, after: &Settings) -> Vec<Setting> {
    after.changed_from(before)
}

/// Rozróżnia wartości zapisane kiedyś przez program od początkowych.
pub fn mark_stored(settings: &mut Settings, stored: &[Setting]) {
    if settings.origin == Origin::Device {
        settings.not_reported.retain(|own| !stored.contains(own));
        return;
    }
    let all = Values::of(settings);
    let (known, unknown): (Vec<_>, Vec<_>) =
        all.0.into_keys().partition(|own| stored.contains(own));
    if !known.is_empty() {
        settings.origin = Origin::Remembered;
        settings.not_reported = unknown;
    }
}

/// Oddziela wartości odczytane od tych, które tylko pamiętamy.
pub fn mark_origin(settings: &mut Settings, reads: impl Fn(Setting) -> bool) {
    let all = Values::of(settings);
    let (read, silent): (Vec<_>, Vec<_>) = all.0.keys().partition(|setting| reads(**setting));
    if read.is_empty() {
        settings.origin = Origin::Assumed;
    } else {
        settings.not_reported = silent;
    }
}

#[cfg(test)]
pub mod fake {
    //! Urządzenie na niby: zapisuje polecenia i odpowiada z listy.
    use super::*;
    use std::collections::VecDeque;

    #[derive(Default)]
    pub struct Recorder {
        pub sent: Vec<Packet>,
        /// Początek pytania i odpowiedź na nie.
        pub replies: Vec<(Vec<u8>, Vec<u8>)>,
        pub release: u16,
        waiting: VecDeque<Vec<u8>>,
    }

    impl Recorder {
        pub fn answering(replies: &[(&[u8], &[u8])]) -> Self {
            let own = |&(question, reply): &(&[u8], &[u8])| (question.to_vec(), reply.to_vec());
            Self {
                replies: replies.iter().map(own).collect(),
                ..Default::default()
            }
        }

        /// Początki poleceń, które nie były pytaniami.
        pub fn commands(&self) -> Vec<&[u8]> {
            let asked = |p: &&Packet| !self.replies.iter().any(|(q, _)| p.bytes.starts_with(q));
            self.sent
                .iter()
                .filter(asked)
                .map(|p| &p.bytes[..])
                .collect()
        }
    }

    impl Wire for Recorder {
        fn send(&mut self, packet: &Packet) -> Result<(), Error> {
            let reply = self
                .replies
                .iter()
                .find(|(q, _)| packet.bytes.starts_with(q));
            self.waiting.extend(reply.map(|(_, reply)| reply.clone()));
            self.sent.push(packet.clone());
            Ok(())
        }

        fn receive(&mut self, _: Duration) -> Result<Option<Vec<u8>>, Error> {
            Ok(self.waiting.pop_front())
        }

        fn release(&self) -> u16 {
            self.release
        }

        fn pause(&mut self, _: Duration) {}
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn values_survive_the_pipe_and_the_settings_file() {
        let mut values = Values::default();
        values.set(Setting::EqualiserBand(125), Value::Number(24));
        values.set(Setting::Surround, Value::Toggle(true));
        let request = Request {
            instance: "USB\\1".into(),
            action: Action::Write {
                wanted: values.clone(),
                changed: vec![Setting::Surround],
                shown_profile: Some(2),
            },
        };
        let text = serde_json::to_string(&request).unwrap();
        assert_eq!(serde_json::from_str::<Request>(&text).unwrap(), request);
    }

    /// Po aktualizacji panel i silnik mogą przez chwilę mieć różne wersje.
    #[test]
    fn a_write_from_an_older_panel_is_still_understood() {
        let text =
            r#"{"instance":"USB\\1","action":{"Write":{"wanted":[],"changed":["Surround"]}}}"#;
        let request: Request = serde_json::from_str(text).unwrap();
        let expected = Action::Write {
            wanted: Values::default(),
            changed: vec![Setting::Surround],
            shown_profile: None,
        };
        assert_eq!(request.action, expected);
        // Starszy silnik pomija pole, którego nie zna.
        let newer = text.replace(r#""changed""#, r#""unknown_field":3,"changed""#);
        assert_eq!(serde_json::from_str::<Request>(&newer).unwrap(), request);
    }

    struct Stubborn;

    impl Adjustable for Stubborn {
        fn describe(&self, _: &Reading) -> Settings {
            unreachable!()
        }
        fn read(&self, _: &mut dyn Wire) -> Result<Reading, Error> {
            let values = vec![(Setting::Surround, Value::Toggle(false))];
            Ok(Reading {
                values: values.into(),
                ..Default::default()
            })
        }
        fn write(&self, wire: &mut dyn Wire, _: &Values, _: &[Setting]) -> Result<(), Error> {
            wire.send(&Packet::write(0, [1]))
        }
    }

    #[test]
    fn a_device_that_kept_the_old_value_is_not_reported_as_saved() {
        let mut wire = fake::Recorder::default();
        let write = |setting, value| Action::Write {
            wanted: vec![(setting, value)].into(),
            changed: vec![setting],
            shown_profile: None,
        };
        let surround = write(Setting::Surround, Value::Toggle(true));
        assert_eq!(
            perform(&Stubborn, &mut wire, &surround),
            Err(Error::NotConfirmed)
        );
        assert_eq!(wire.sent.len(), 1, "ponawiamy odczyt, nigdy zapis");
        // Tego ustawienia urządzenie nie podaje, więc nie ma czego porównać.
        let sidetone = write(Setting::Sidetone, Value::Number(3));
        assert!(perform(&Stubborn, &mut wire, &sidetone).is_ok());
    }

    fn described(origin: Origin) -> Settings {
        use ngine_core::device::{Input, Storage};
        Settings::new(Storage::Device, origin)
            .with(Setting::Surround, Input::Toggle(false))
            .with(Setting::RapidTrigger, Input::Toggle(false))
    }

    #[test]
    fn only_settings_saved_by_the_program_count_as_remembered() {
        let mut never = described(Origin::Assumed);
        mark_stored(&mut never, &[Setting::Sidetone]);
        assert_eq!(never, described(Origin::Assumed));

        let mut partly = described(Origin::Assumed);
        mark_stored(&mut partly, &[Setting::Surround]);
        assert_eq!(partly.origin, Origin::Remembered);
        assert_eq!(partly.not_reported, [Setting::RapidTrigger]);

        let mut readable = described(Origin::Device);
        readable.not_reported = vec![Setting::Surround, Setting::RapidTrigger];
        mark_stored(&mut readable, &[Setting::Surround]);
        assert_eq!(readable.origin, Origin::Device);
        assert_eq!(readable.not_reported, [Setting::RapidTrigger]);
    }

    #[test]
    fn the_first_save_does_not_write_values_the_user_never_chose() {
        for origin in [Origin::Assumed, Origin::Remembered, Origin::Device] {
            let before = described(origin);
            let mut after = before.clone();
            assert!(to_write(&before, &after).is_empty());
            after.set(Setting::Surround, Value::Toggle(true));
            assert_eq!(to_write(&before, &after), [Setting::Surround]);
        }
        // Reszta strony nadal uchodzi za domysł.
        let mut settings = described(Origin::Assumed);
        mark_stored(&mut settings, &[Setting::Surround]);
        assert_eq!(settings.origin, Origin::Remembered);
        assert_eq!(settings.not_reported, [Setting::RapidTrigger]);
    }

    #[test]
    fn nothing_is_sent_when_nothing_changed() {
        let mut wire = fake::Recorder::default();
        let action = Action::Write {
            wanted: Values::default(),
            changed: Vec::new(),
            shown_profile: None,
        };
        assert!(perform(&Stubborn, &mut wire, &action).is_ok());
        assert!(wire.sent.is_empty());
    }
}
