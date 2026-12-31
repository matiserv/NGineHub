//! Wbudowane efekty kontrolera jako ustawienia wspólnego panelu.
//! Efekt działa w samym urządzeniu, a część kontrolerów potrafi go zapamiętać.

use std::io::{self, ErrorKind};
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::Duration;

use super::modes::{self, Mode};
use super::{Client, Controller, Details, SAVE_MODE, Session, UPDATE_LEDS, UPDATE_MODE, query_at};
use crate::config::Rgb;
use crate::device::{Connection, Error, Input, Origin, Setting, Settings, Storage};

/// UPDATEMODE tylko budzi wątek kontrolera, a SAVEMODE działa od razu. Bez
/// przerwy zapis mógłby wyprzedzić zmianę i utrwalić poprzedni efekt.
const SETTLE: Duration = Duration::from_millis(300);

/// To, co pokazuje kontroler: tryb i bufor kolorów diod.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct Look {
    index: usize,
    mode: Mode,
    leds: Vec<Rgb>,
}

impl Look {
    fn of(details: &Details, index: usize) -> Option<Self> {
        Some(Self {
            index,
            mode: details.modes.get(index)?.clone(),
            leds: super::colors(&details.colors),
        })
    }

    fn active(details: &Details) -> Result<Self, Error> {
        Self::of(details, details.active).ok_or(Error::UnexpectedReply)
    }

    /// Efekt wybrany w panelu, zanim użytkownik zmieni jego parametry.
    fn chosen(details: &Details, settings: &Settings) -> Option<Self> {
        let index = settings.number(Setting::Effect)? as usize;
        let mut look = Self::of(details, index)?;
        if index != details.active {
            look.mode.fit();
            look.mode.light_up();
            if look.mode.uses_led_colors() {
                modes::light_up(&mut look.leds);
            }
        }
        Some(look)
    }

    fn adjust(&mut self, wanted: &Settings) {
        self.mode.adjust(wanted);
        // Jedna próbka koloru opisuje całe urządzenie. Kolory stref namalowane
        // osobno zostają, dopóki użytkownik jej nie zmieni.
        if self.mode.uses_led_colors()
            && let Some(color) = wanted.colour(Setting::Colour(1))
            && self.leds.first() != Some(&color)
        {
            self.leds.fill(color);
        }
    }

    #[cfg(test)]
    fn settings(&self, modes: &[Mode], saved: bool) -> Settings {
        self.controls(modes, saved, false)
    }

    fn controls(&self, modes: &[Mode], saved: bool, volatile: bool) -> Settings {
        let options = if volatile {
            modes::volatile_effects(modes)
        } else {
            modes::effects(modes)
        };
        let storage = if self.mode.saves() {
            Storage::Device
        } else {
            Storage::UntilReconnected
        };
        // Serwer pamięta wysłane wartości, a po starcie podaje domyślne.
        let mut settings = Settings::new(storage, Origin::Assumed)
            .with(Setting::Effect, Input::choice(self.index as u32, &options));
        settings.unsaved = self.mode.saves() && !saved;
        if self.mode.uses_led_colors()
            && let Some(color) = self.leds.first()
        {
            settings = settings.with(Setting::Colour(1), Input::Colour(*color));
        }
        self.mode
            .controls()
            .into_iter()
            .fold(settings, |all, (setting, input)| all.with(setting, input))
    }
}

/// Efekty jednego kontrolera prywatnej sesji.
pub struct Effects {
    session: Arc<Session>,
    device: Controller,
    /// Ostatni odczyt. Z niego powstają kontrolki innego efektu w panelu.
    last: Mutex<Option<Details>>,
}

impl Effects {
    pub fn new(session: Arc<Session>, device: Controller) -> Self {
        Self {
            session,
            device,
            last: Mutex::new(None),
        }
    }

    /// W OpenRGB użytkownika zmieniamy tylko to, co widać. O zapisie w pamięci
    /// urządzeń decyduje on sam.
    fn offer(&self, look: &Look, modes: &[Mode], saved: bool) -> Settings {
        let mut settings =
            look.controls(modes, saved, self.session.family == super::Family::RgbNgine);
        if self.session.attached() || self.session.family == super::Family::RgbNgine {
            settings.storage = Storage::UntilReconnected;
            settings.unsaved = false;
        }
        settings
    }

    fn show(&self, details: Details) -> Result<Settings, Error> {
        let look = Look::active(&details)?;
        let saved = self.session.saved_look(&self.device).as_ref() == Some(&look);
        let settings = self.offer(&look, &details.modes, saved);
        *self.last.lock().unwrap() = Some(details);
        Ok(settings)
    }
}

impl Connection for Effects {
    fn read(&self) -> Result<Settings, Error> {
        let (_, details) = query_at(self.session.endpoint, |client| client.locate(&self.device))
            .map_err(problem)?;
        self.show(details)
    }

    fn reshape(&self, changed: Setting, draft: Settings) -> Settings {
        if !matches!(changed, Setting::Effect | Setting::RandomColour) {
            return draft;
        }
        let last = self.last.lock().unwrap();
        let Some(details) = last.as_ref() else {
            return draft;
        };
        let Some(mut look) = Look::chosen(details, &draft) else {
            return draft;
        };
        if changed == Setting::RandomColour {
            look.adjust(&draft);
        }
        let saved = self.session.saved_look(&self.device).as_ref() == Some(&look);
        self.offer(&look, &details.modes, saved)
    }

    fn write(&self, _: &Settings, after: &Settings) -> Result<Settings, Error> {
        let generic = self.session.family == super::Family::RgbNgine;
        if generic && !super::usb::enabled() {
            return Err(Error::Unavailable);
        }
        // Klatka animacji między zmianą a zapisem utrwaliłaby inny obraz.
        let details = {
            let _writer = self.session.lock.lock().unwrap();
            let mut client = Client::connect(self.session.endpoint).map_err(problem)?;
            let saved = self.session.saved_look(&self.device);
            let keep = !generic && !self.session.attached();
            let change = change(&mut client, &self.device, after, saved.as_ref(), keep)?;
            if let Some(look) = change.newly_saved {
                self.session.remember_look(&self.device, look);
            }
            change.details
        };
        self.show(details)
    }
}

struct Change {
    details: Details,
    newly_saved: Option<Look>,
}

/// Zmiana, odczyt i dopiero wtedy zapis w pamięci urządzenia. To, co już jest
/// włączone i zapisane, nie wywołuje żadnego polecenia.
fn change(
    client: &mut Client,
    device: &Controller,
    settings: &Settings,
    saved: Option<&Look>,
    keep: bool,
) -> Result<Change, Error> {
    let (id, mut details) = client.locate(device).map_err(problem)?;
    if !keep
        && !modes::volatile_effects(&details.modes)
            .iter()
            .any(|choice| Some(choice.value) == settings.number(Setting::Effect))
    {
        return Err(Error::Unavailable);
    }
    let mut wanted = Look::chosen(&details, settings).ok_or(Error::UnexpectedReply)?;
    wanted.adjust(settings);
    let packet = wanted.mode.packet(wanted.index);
    if Look::active(&details)? != wanted {
        if !keep && wanted.mode.saves_itself() {
            return Err(Error::Unavailable);
        }
        client.send(id, UPDATE_MODE, &packet).map_err(problem)?;
        if wanted.mode.uses_led_colors() {
            let leds = super::led_packet(&wanted.leds);
            client.send(id, UPDATE_LEDS, &leds).map_err(problem)?;
        }
        thread::sleep(SETTLE);
        details = confirm(client, id, device, &wanted)?;
    }
    if !keep || !wanted.mode.saves() || saved == Some(&wanted) {
        return Ok(Change {
            details,
            newly_saved: None,
        });
    }
    client.renew();
    client.send(id, SAVE_MODE, &packet).map_err(problem)?;
    // Serwer nie potwierdza zapisu. Odpowiedź na odczyt z tej samej kolejki
    // oznacza tylko, że sterownik skończył wysyłać polecenie.
    let details = confirm(client, id, device, &wanted)?;
    Ok(Change {
        details,
        newly_saved: Some(wanted),
    })
}

fn confirm(
    client: &mut Client,
    id: u32,
    device: &Controller,
    wanted: &Look,
) -> Result<Details, Error> {
    client.renew();
    let details = client.details(id).map_err(problem)?;
    if details.device != *device {
        return Err(Error::Unavailable);
    }
    if Look::active(&details)? != *wanted {
        return Err(Error::NotConfirmed);
    }
    Ok(details)
}

fn problem(error: io::Error) -> Error {
    match error.kind() {
        ErrorKind::AlreadyExists => Error::Ambiguous,
        ErrorKind::InvalidData => Error::UnexpectedReply,
        _ => Error::Unavailable,
    }
}

#[cfg(test)]
mod tests {
    use super::super::modes::tests::wire;
    use super::super::tests::{describe, example, expect, frame, recolor, report_data, server};
    use super::super::{COUNT, VERSION, parse_controller};
    use super::*;
    use crate::device::Value;
    use std::io::{Read, Write};
    use std::net::TcpStream;

    /// Direct bez zapisu i Breathing z jasnością, tempem, kolorem i zapisem.
    fn board(active: u32, breathing: [u32; 2], color: [u8; 4]) -> Vec<u8> {
        let direct = [0, 0x20, 0, 0, 0, 0, 0, 0, 0, 0, 0, 1];
        let [speed, brightness] = breathing;
        let pulse = [1, 0x151, 0, 9, 0, 4, 1, 1, speed, brightness, 0, 2];
        describe(
            &example(),
            &[
                wire("Direct", direct, &[]),
                wire("Breathing", pulse, &[color]),
            ],
            active,
            &[("Strip", 1, 2, &[])],
        )
    }

    /// Ładunek 1101 i 1102, złożony z tego samego opisu co odpowiedź serwera.
    fn breathing_packet(breathing: [u32; 2], color: [u8; 4]) -> Vec<u8> {
        let [speed, brightness] = breathing;
        let pulse = [1, 0x151, 0, 9, 0, 4, 1, 1, speed, brightness, 0, 2];
        let mode = wire("Breathing", pulse, &[color]);
        let mut packet = (mode.len() as u32 + 8).to_le_bytes().to_vec();
        packet.extend(1u32.to_le_bytes());
        packet.extend(mode);
        packet
    }

    fn listed(socket: &mut TcpStream, descriptions: &[&[u8]]) {
        expect(socket, 0, COUNT, &[]);
        let count = descriptions.len() as u32;
        socket
            .write_all(&frame(0, COUNT, &count.to_le_bytes()))
            .unwrap();
        for (id, description) in (0..).zip(descriptions) {
            report_data(socket, id, description);
        }
    }

    fn silent(socket: &mut TcpStream) {
        assert_eq!(socket.read(&mut [0]).unwrap(), 0);
    }

    /// Panel: wybór Breathing, środkowa jasność i czerwony kolor.
    fn red_breathing(details: &Details) -> Settings {
        let current = Look::active(details).unwrap();
        let mut draft = current.settings(&details.modes, false);
        assert!(draft.set(Setting::Effect, Value::Number(1)));
        let chosen = Look::chosen(details, &draft).unwrap();
        let mut draft = chosen.settings(&details.modes, false);
        assert_eq!(draft.colour(Setting::Colour(1)), Some(Rgb(255, 255, 255)));
        assert!(draft.set(Setting::Brightness, Value::Number(2)));
        assert!(draft.set(Setting::Colour(1), Value::Colour(Rgb(255, 0, 0))));
        draft
    }

    #[test]
    fn effect_is_set_confirmed_and_only_then_saved() {
        let before = board(0, [5, 0], [0; 4]);
        let after = board(1, [5, 2], [255, 0, 0, 0]);
        let settings = red_breathing(&parse_controller(&before, VERSION).unwrap());
        assert_eq!(settings.storage, Storage::Device);
        assert!(settings.unsaved);
        let (mut client, job) = server(move |socket| {
            let packet = breathing_packet([5, 2], [255, 0, 0, 0]);
            listed(socket, &[&before]);
            expect(socket, 0, UPDATE_MODE, &packet);
            report_data(socket, 0, &after);
            expect(socket, 0, SAVE_MODE, &packet);
            report_data(socket, 0, &after);
            // Drugi zapis tego samego tylko odczytuje stan.
            listed(socket, &[&after]);
            silent(socket);
        });
        let first = change(&mut client, &example(), &settings, None, true).unwrap();
        let saved = first.newly_saved.unwrap();
        let shown = Look::active(&first.details)
            .unwrap()
            .settings(&first.details.modes, true);
        assert!(!shown.unsaved);
        let again = change(&mut client, &example(), &shown, Some(&saved), true).unwrap();
        assert!(again.newly_saved.is_none());
        drop(client);
        job.join().unwrap();
    }

    #[test]
    fn nothing_is_saved_through_a_server_of_the_user() {
        let before = board(0, [5, 0], [0; 4]);
        let after = board(1, [5, 2], [255, 0, 0, 0]);
        let settings = red_breathing(&parse_controller(&before, VERSION).unwrap());
        let (mut client, job) = server(move |socket| {
            listed(socket, &[&before]);
            let packet = breathing_packet([5, 2], [255, 0, 0, 0]);
            expect(socket, 0, UPDATE_MODE, &packet);
            report_data(socket, 0, &after);
            silent(socket);
        });
        let result = change(&mut client, &example(), &settings, None, false).unwrap();
        assert!(result.newly_saved.is_none());
        drop(client);
        job.join().unwrap();
    }

    #[test]
    fn a_rejected_effect_is_never_saved() {
        let before = board(0, [5, 0], [0; 4]);
        let settings = red_breathing(&parse_controller(&before, VERSION).unwrap());
        let (mut client, job) = server(move |socket| {
            listed(socket, &[&before]);
            let packet = breathing_packet([5, 2], [255, 0, 0, 0]);
            expect(socket, 0, UPDATE_MODE, &packet);
            report_data(socket, 0, &before);
            silent(socket);
        });
        let result = change(&mut client, &example(), &settings, None, true);
        assert_eq!(result.err(), Some(Error::NotConfirmed));
        drop(client);
        job.join().unwrap();
    }

    #[test]
    fn led_colour_mode_without_save_flag_sends_only_mode_and_colours() {
        let before = board(1, [5, 2], [255, 0, 0, 0]);
        let details = parse_controller(&before, VERSION).unwrap();
        let mut draft = Look::active(&details)
            .unwrap()
            .settings(&details.modes, true);
        assert!(draft.set(Setting::Effect, Value::Number(0)));
        let mut draft = Look::chosen(&details, &draft)
            .unwrap()
            .settings(&details.modes, false);
        assert_eq!(draft.storage, Storage::UntilReconnected);
        assert!(!draft.unsaved);
        assert!(draft.set(Setting::Colour(1), Value::Colour(Rgb(1, 2, 3))));
        let after = recolor(&board(0, [5, 2], [255, 0, 0, 0]), &[1, 2, 3, 0, 1, 2, 3, 0]);
        let (mut client, job) = server(move |socket| {
            listed(socket, &[&before]);
            let direct = [0, 0x20, 0, 0, 0, 0, 0, 0, 0, 0, 0, 1];
            let mode = wire("Direct", direct, &[]);
            let mut packet = (mode.len() as u32 + 8).to_le_bytes().to_vec();
            packet.extend([0; 4]);
            packet.extend(mode);
            expect(socket, 0, UPDATE_MODE, &packet);
            let leds = [14, 0, 0, 0, 2, 0, 1, 2, 3, 0, 1, 2, 3, 0];
            expect(socket, 0, UPDATE_LEDS, &leds);
            report_data(socket, 0, &after);
            silent(socket);
        });
        let result = change(&mut client, &example(), &draft, None, true).unwrap();
        assert!(result.newly_saved.is_none());
        drop(client);
        job.join().unwrap();
    }

    #[test]
    fn identical_controllers_receive_nothing() {
        let before = board(0, [5, 0], [0; 4]);
        let settings = red_breathing(&parse_controller(&before, VERSION).unwrap());
        let (mut client, job) = server(move |socket| {
            listed(socket, &[&before, &before]);
            silent(socket);
        });
        let result = change(&mut client, &example(), &settings, None, true);
        assert_eq!(result.err(), Some(Error::Ambiguous));
        drop(client);
        job.join().unwrap();
    }

    #[test]
    fn one_colour_sample_keeps_painted_zones_until_it_changes() {
        let painted = [1, 2, 3, 0, 9, 9, 9, 0];
        let data = recolor(&board(0, [5, 0], [0; 4]), &painted);
        let details = parse_controller(&data, VERSION).unwrap();
        let mut look = Look::active(&details).unwrap();
        let mut settings = look.settings(&details.modes, false);
        look.adjust(&settings);
        assert_eq!(look.leds, [Rgb(1, 2, 3), Rgb(9, 9, 9)]);
        assert!(settings.set(Setting::Colour(1), Value::Colour(Rgb(4, 5, 6))));
        look.adjust(&settings);
        assert_eq!(look.leds, [Rgb(4, 5, 6); 2]);
    }
}
