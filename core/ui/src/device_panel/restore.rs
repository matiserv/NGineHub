//! Powrót do ustawień sprzed zapisu. Punkty przywracania trzyma `History`.

use std::rc::Rc;
use std::sync::{Arc, Weak};

use ngine_core::{
    device::{
        Connection, Error, Setting, Settings,
        history::{History, Point, Unfinished},
    },
    t,
};

use super::{Device, Draft, Task};

#[derive(Clone, Copy, PartialEq)]
pub(super) enum Operation {
    Save,
    Reset,
}

/// Tylko dla konkretnego nieudanego zapisu. Nie trafia do historii ani do
/// stanu strony odtwarzanego po ponownym podłączeniu.
pub(super) struct HistoryWarning {
    pub operation: Operation,
    instance: String,
    connection: Weak<dyn Connection>,
    before: Rc<Settings>,
    edited: Rc<Settings>,
    attempt: Option<Rescue>,
}

impl HistoryWarning {
    pub fn capture(
        task: &Task,
        device: &Device,
        draft: Option<&Draft>,
        attempt: Option<Rescue>,
    ) -> Option<Rc<Self>> {
        let operation = match task {
            Task::Save(_) => Operation::Save,
            Task::Reset => Operation::Reset,
            // Cofanie wymaga zgodności z aktualnym znacznikiem w pliku.
            _ => return None,
        };
        let draft = draft?;
        if draft.stored.identity == ngine_core::device::Identity::Unknown
            || device.instance.trim().is_empty()
        {
            return None;
        }
        Some(Rc::new(Self {
            operation,
            instance: device.instance.clone(),
            connection: Arc::downgrade(device.connection.as_ref()?),
            before: draft.stored.clone(),
            edited: draft.edited.clone(),
            attempt,
        }))
    }

    pub fn applies(&self, device: &Device, draft: Option<&Draft>) -> bool {
        self.instance == device.instance
            && device
                .connection
                .as_ref()
                .is_some_and(|connection| self.connection.ptr_eq(&Arc::downgrade(connection)))
            && draft.is_some_and(|draft| {
                Rc::ptr_eq(&self.before, &draft.stored) && self.edited == draft.edited
            })
    }

    /// Stary przycisk nie może zatwierdzić nowego ostrzeżenia, nawet po
    /// ponownej próbie zapisu tych samych wartości.
    pub fn decide(
        slot: &mut Option<Rc<Self>>,
        shown: &Rc<Self>,
        device: &Device,
        draft: Option<&Draft>,
        proceed: bool,
    ) -> Option<Approved> {
        if !slot
            .as_ref()
            .is_some_and(|pending| Rc::ptr_eq(pending, shown))
        {
            return None;
        }
        let warning = slot.take()?;
        if !proceed || !warning.applies(device, draft) {
            return None;
        }
        Some(Approved {
            operation: warning.operation,
            before: (*warning.before).clone(),
            edited: (*warning.edited).clone(),
            attempt: warning.attempt.clone(),
        })
    }
}

/// Zgoda zużywa się przy jednej próbie, również gdy odczyt się nie powiedzie.
pub(super) struct Approved {
    operation: Operation,
    before: Settings,
    edited: Settings,
    pub attempt: Option<Rescue>,
}

impl Approved {
    pub fn task(&self) -> Task {
        match self.operation {
            Operation::Save => Task::Save(super::changes(&self.before, &self.edited)),
            Operation::Reset => Task::Reset,
        }
    }

    pub fn run(
        self,
        connection: &dyn Connection,
        history: Option<&History>,
    ) -> Result<Settings, Error> {
        // Podczas namysłu mógł zmienić się model, bank albo zawartość.
        let mut current = connection.read()?;
        current.battery_percent = self.before.battery_percent;
        current.charging = self.before.charging;
        current.details.clone_from(&self.before.details);
        if current != self.before {
            return Err(Error::ChangedMeanwhile);
        }
        let attempt = self.attempt.as_ref().map(|rescue| &*rescue.save);
        // Jeśli zapis historii znów działa, wykonujemy go mimo zgody.
        if start(history, &self.before, attempt).is_err() {
            ngine_core::trace::note("device", "one confirmed operation without a restore point");
        }
        match self.operation {
            Operation::Save => connection.write(&self.before, &self.edited),
            Operation::Reset => connection.restore_factory(),
        }
    }
}

/// Domyślnie brak trwałej kopii zatrzymuje zapis przed wysłaniem polecenia.
fn start(
    history: Option<&History>,
    before: &Settings,
    attempt: Option<&Unfinished>,
) -> Result<(), Error> {
    let Some(history) = history else {
        return Ok(());
    };
    if attempt.is_none_or(|attempt| attempt.point.missing_in(before) > 0) {
        history
            .remember(before)
            .map_err(|_| Error::HistoryUnavailable)?;
    }
    if let Some(attempt) = attempt {
        history
            .begin(attempt)
            .map_err(|_| Error::HistoryUnavailable)?;
    }
    Ok(())
}

pub(super) fn save(
    connection: &dyn Connection,
    history: Option<&History>,
    before: &Settings,
    after: &Settings,
    attempt: Option<&Unfinished>,
) -> Result<Settings, Error> {
    if let Some(review) = ngine_core::device::switches::Review::changed(before, after) {
        let current = connection.read()?;
        ngine_core::device::switches::validate(before, after, &current, &review)?;
    }
    if before.unsaved || !after.changed_from(before).is_empty() {
        start(history, before, attempt)?;
    }
    connection.write(before, after)
}

pub(super) fn reset(
    connection: &dyn Connection,
    history: Option<&History>,
    before: &Settings,
    attempt: Option<&Unfinished>,
) -> Result<Settings, Error> {
    start(history, before, attempt)?;
    connection.restore_factory()
}

/// Zwykły zapis różnic między tym, co może być teraz w urządzeniu, a punktem.
pub(super) fn bring_back(
    save: &Unfinished,
    name: &str,
    connection: &dyn Connection,
    history: Option<&History>,
) -> Result<Settings, Error> {
    let now = connection.read()?;
    if !save.fits(name, &now) {
        return Err(Error::ChangedMeanwhile);
    }
    let from = save.possible(&now, connection);
    let wanted = save.restore(&from, connection);
    if save.missing_in(&wanted) != 0 {
        return Err(Error::ChangedMeanwhile);
    }
    if wanted.changed_from(&from).is_empty() {
        return Ok(now);
    }
    if let Some(history) = history {
        history.check(save).map_err(|_| Error::HistoryUnavailable)?;
        history
            .remember(&now)
            .map_err(|_| Error::HistoryUnavailable)?;
    }
    connection.write(&from, &wanted)
}

/// Punkt przywracania zestawiony z tym, co jest teraz w urządzeniu.
pub(crate) struct Earlier {
    pub at: u64,
    pub wanted: Settings,
    pub changed: Vec<Setting>,
    pub skipped: usize,
}

/// Pomija punkty innego profilu i takie, które niczego by nie zmieniły.
pub(crate) fn earlier(
    points: &[Point],
    now: &Settings,
    connection: &dyn Connection,
) -> Vec<Earlier> {
    let suitable = points.iter().filter(|point| point.fits(now));
    let compared = suitable.map(|point| {
        let wanted = point.apply(now, connection);
        Earlier {
            at: point.at,
            changed: wanted.changed_from(now),
            skipped: point.missing_in(&wanted),
            wanted,
        }
    });
    compared.filter(|point| !point.changed.is_empty()).collect()
}

/// Pozostałe błędy oznaczają, że niczego nie wysłano.
fn may_be_partial(error: Error) -> bool {
    matches!(
        error,
        Error::NotConfirmed | Error::UnexpectedReply | Error::Unavailable | Error::Asleep
    )
}

/// Oferta powrotu do ustawień sprzed zapisu, który mógł się nie dokończyć.
#[derive(Clone, Debug, PartialEq)]
pub(super) struct Rescue {
    pub save: Arc<Unfinished>,
    /// Czy to na pewno ten sam egzemplarz. Bez tego użytkownik sam sprawdza
    /// i zapisuje zmiany.
    pub sure: bool,
}

impl Rescue {
    /// Zapis na otwartej stronie. `older` to nieudana próba, którą ten powrót
    /// też obejmie, razem z jej niepewnością.
    pub fn new(
        name: &str,
        before: &Settings,
        after: &Settings,
        older: Option<&Self>,
    ) -> Option<Self> {
        let save = Unfinished::new(name, before, after, older.map(|older| &*older.save))?;
        Some(Self {
            sure: save.point.has_known_model() && older.is_none_or(|older| older.sure),
            save: Arc::new(save),
        })
    }

    /// Po każdej przerwie w łączności. Numer USB, także seryjny, bywa ten sam
    /// w wielu sztukach, więc nie dowodzi, że wróciło to samo urządzenie.
    pub fn returned(self) -> Self {
        Self {
            sure: false,
            ..self
        }
    }
}

/// Czy po tej rozmowie wiadomo, że odpowiadało wciąż to samo urządzenie. Gdy
/// mysz śpi, za odbiornikiem może ją zastąpić inna.
fn is_still_here(rescue: &Rescue, result: Result<&Settings, Error>) -> bool {
    match result {
        Ok(now) => rescue.save.point.is_from(now),
        Err(error) => matches!(
            error,
            Error::NotConfirmed | Error::UnexpectedReply | Error::EmptyProfile
        ),
    }
}

/// Jedna rozmowa z urządzeniem i to, co po niej zostaje z oferty powrotu.
pub(super) struct Talk {
    pub task: Task,
    /// Nazwa urządzenia na stronie.
    pub name: String,
    pub history: Option<History>,
    pub rescue: Option<Rescue>,
    /// Oferta sprzed tego zapisu.
    pub older: Option<Rescue>,
}

impl Talk {
    pub fn run(
        &mut self,
        connection: &dyn Connection,
        request: impl FnOnce(&dyn Connection) -> Result<Settings, Error>,
    ) -> Result<Settings, Error> {
        let history = self.history.as_ref();
        let reads = matches!(self.task, Task::Read | Task::Profile(_));
        let result = request(connection);
        let outcome = result.as_ref().map_err(|error| *error);
        if reads && let (Some(history), Ok(now)) = (history, outcome) {
            // Po zmianie profilu może czekać na niego osobna, przerwana próba.
            let found = history.unfinished_for(&self.name, now).or_else(|| {
                self.rescue
                    .is_none()
                    .then(|| history.unfinished())
                    .flatten()
            });
            if let Some(save) = found
                && self.rescue.as_ref().is_none_or(|old| *old.save != save)
            {
                self.rescue = Some(Rescue {
                    save: Arc::new(save),
                    sure: false,
                });
            }
        }
        let left = self.left(outcome);
        if let (Some(history), Some(finished)) = (history, &self.rescue)
            && left.as_ref() != Some(finished)
        {
            history.settle(&finished.save, left.as_ref().map(|rescue| &*rescue.save));
        }
        self.rescue = left;
        if let Some(rescue) = &mut self.rescue {
            rescue.sure &= is_still_here(rescue, outcome);
        }
        result
    }

    fn left(&self, result: Result<&Settings, Error>) -> Option<Rescue> {
        let (rescue, older) = (self.rescue.clone(), self.older.clone());
        match (&self.task, result) {
            (Task::Read | Task::Profile(_), Ok(now)) => {
                rescue.filter(|rescue| rescue.save.is_needed(&self.name, now))
            }
            // Ten zapis nie mówi nic o innym profilu ani innej myszy za odbiornikiem.
            (Task::Save(_) | Task::Reset, Ok(now)) => {
                older.filter(|older| !older.save.fits(&self.name, now))
            }
            (Task::Restore, Ok(_)) => None,
            (Task::Save(_) | Task::Reset, Err(error)) if !may_be_partial(error) => older,
            (_, Err(_)) => rescue,
        }
    }
}

/// Kilka pierwszych nazw i liczba pozostałych.
pub(crate) fn listed(names: impl ExactSizeIterator<Item = String>, most: usize) -> String {
    listed_by(", ", names, most)
}

/// Jak wyżej, z innym rozdzielnikiem.
pub(super) fn listed_by(
    separator: &str,
    names: impl ExactSizeIterator<Item = String>,
    most: usize,
) -> String {
    let rest = names.len().saturating_sub(most);
    let names = names.take(most).collect::<Vec<_>>().join(separator);
    if rest == 0 {
        names
    } else {
        t!("device.and_more", names, rest)
    }
}

/// Wiersz listy: tyle nazw, ile się zmieści, ale przynajmniej jedna.
pub(super) fn brief(
    start: String,
    names: impl ExactSizeIterator<Item = String> + Clone,
    most: usize,
    room: usize,
) -> String {
    let mut line = start.clone();
    for most in (1..=most).rev() {
        line = format!("{start}{}", listed(names.clone(), most));
        if line.chars().count() <= room {
            return line;
        }
    }
    let kept: String = line.chars().take(room - 1).collect();
    format!("{}…", kept.trim_end())
}

/// Czas od zapisu nie wymaga znajomości strefy czasowej.
pub(crate) fn ago(at: u64) -> String {
    let now = ngine_core::trace::now() / 1_000_000;
    let minutes = now.saturating_sub(at) / 60;
    match (minutes, minutes / 60) {
        (0, _) => t!("device.ago.now").into(),
        (_, 0) => t!("device.ago.minutes", minutes),
        (_, hours @ 1..48) => t!("device.ago.hours", hours),
        (_, hours) => t!("device.ago.days", hours / 24),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use ngine_core::{
        device::{Identity, Input, Origin, Profiles, Storage, Unit, Value},
        trace,
    };
    use std::sync::Mutex;

    fn mouse(dpi: u32, sleep: u32) -> Settings {
        Settings::new(Storage::Device, Origin::Device)
            .with(
                Setting::DpiStage(1),
                Input::range(dpi, 100..=8000, 100, Unit::Dpi),
            )
            .with(
                Setting::SleepTime,
                Input::range(sleep, 0..=30, 1, Unit::MinutesOrOff),
            )
    }

    /// Po `room` zmianach mysz przestaje przyjmować następne.
    struct Fake {
        now: Mutex<Settings>,
        room: Mutex<usize>,
        sent: Mutex<Vec<Setting>>,
    }

    impl Fake {
        fn new(now: Settings, room: usize) -> Self {
            Self {
                now: Mutex::new(now),
                room: Mutex::new(room),
                sent: Mutex::default(),
            }
        }

        fn sent(&self) -> Vec<Setting> {
            std::mem::take(&mut self.sent.lock().unwrap())
        }
    }

    impl Connection for Fake {
        fn read(&self) -> Result<Settings, Error> {
            Ok(self.now.lock().unwrap().clone())
        }

        fn write(&self, before: &Settings, after: &Settings) -> Result<Settings, Error> {
            let mut now = self.now.lock().unwrap();
            for setting in after.changed_from(before) {
                self.sent.lock().unwrap().push(setting);
                let mut room = self.room.lock().unwrap();
                if *room > 0 {
                    *room -= 1;
                    now.set(setting, after.value(setting).unwrap());
                }
            }
            now.clone().confirm(before, after)
        }

        fn restore_factory(&self) -> Result<Settings, Error> {
            *self.now.lock().unwrap() = mouse(1600, 0);
            self.read()
        }
    }

    fn history(dir: &tempfile::TempDir) -> History {
        History::at(dir.path().join("history.json"), "mouse/a".into())
    }

    fn list(history: &History, mouse: &Fake) -> Vec<(Settings, usize)> {
        let found = earlier(&history.points(), &mouse.read().unwrap(), mouse);
        let pair = |point: Earlier| (point.wanted, point.skipped);
        found.into_iter().map(pair).collect()
    }

    #[test]
    fn switch_write_rechecks_the_bank_and_device_before_history_or_io() {
        let dir = tempfile::tempdir().unwrap();
        let history = history(&dir);
        let point = Setting::Magnetic(4, ngine_core::device::Magnetic::Actuation);
        let mut saved = Settings::new(Storage::Device, Origin::Device)
            .with(point, Input::range(150, 10..=400, 5, Unit::Travel));
        saved.identity = Identity::Own("board A".into());
        saved.physical_profile = Some(1);
        let mut draft = saved.clone();
        assert!(draft.set(point, Value::Number(120)));
        for bank in [false, true] {
            let mut other = saved.clone();
            if bank {
                other.physical_profile = Some(2);
            } else {
                other.identity = Identity::Own("board B".into());
            }
            let device = Fake::new(other, usize::MAX);
            assert_eq!(
                save(&device, Some(&history), &saved, &draft, None),
                Err(Error::ChangedMeanwhile)
            );
            assert!(device.sent().is_empty());
            assert!(history.points().is_empty());
        }
        let device = Fake::new(saved.clone(), usize::MAX);
        save(&device, Some(&history), &saved, &draft, None).unwrap();
        assert_eq!(device.sent(), [point]);
    }

    #[test]
    fn a_wrong_save_and_a_factory_reset_can_be_taken_back() {
        let dir = tempfile::tempdir().unwrap();
        let history = history(&dir);
        let device = Fake::new(mouse(400, 5), usize::MAX);
        let (first, second) = (mouse(400, 5), mouse(800, 9));
        // Zapis bez zmian nie zostawia punktu.
        save(&device, Some(&history), &first, &first, None).unwrap();
        assert!(history.points().is_empty());
        save(&device, Some(&history), &first, &second, None).unwrap();
        assert_eq!(list(&history, &device), [(first.clone(), 0)]);
        reset(&device, Some(&history), &second, None).unwrap();
        let both = [(second.clone(), 0), (first.clone(), 0)];
        assert_eq!(list(&history, &device), both);
        // Wczytany punkt zapisuje się jak zwykła zmiana i też da się go cofnąć.
        save(&device, Some(&history), &mouse(1600, 0), &second, None).unwrap();
        let both = [(mouse(1600, 0), 0), (first, 0)];
        assert_eq!(list(&history, &device), both);
    }

    /// Urządzenie bez odczytu: strona widzi tylko ostatni udany zapis programu.
    struct Blind {
        real: Fake,
        memory: Mutex<Settings>,
        /// Program kończy działanie w trakcie wysyłania.
        crash: bool,
    }

    impl Blind {
        fn new(now: Settings, room: usize) -> Self {
            Self {
                memory: Mutex::new(blind(now.clone())),
                real: Fake::new(now, room),
                crash: false,
            }
        }
    }

    impl Connection for Blind {
        fn read(&self) -> Result<Settings, Error> {
            Ok(self.memory.lock().unwrap().clone())
        }

        fn write(&self, before: &Settings, after: &Settings) -> Result<Settings, Error> {
            let sent = self.real.write(before, after);
            assert!(!self.crash, "koniec programu");
            sent.map_err(|_| Error::Unavailable)?;
            *self.memory.lock().unwrap() = after.clone();
            self.read()
        }
    }

    fn blind(mut settings: Settings) -> Settings {
        settings.origin = Origin::Remembered;
        settings
    }

    fn talk(task: Task, history: Option<&History>, rescue: Option<Rescue>) -> Talk {
        Talk {
            task,
            name: "Test".into(),
            history: history.cloned(),
            rescue,
            older: None,
        }
    }

    /// Zapis ze strony i oferta, która po nim zostaje.
    fn write(
        device: &dyn Connection,
        history: Option<&History>,
        after: &Settings,
        older: Option<Rescue>,
    ) -> (Result<Settings, Error>, Option<Rescue>) {
        let before = device.read().unwrap();
        let merged = older.as_ref().filter(|_| before.origin != Origin::Device);
        let attempt = Rescue::new("Test", &before, after, merged);
        let mut talk = talk(Task::Save(String::new()), history, attempt);
        talk.older = older;
        let attempt = talk.rescue.clone();
        let attempt = attempt.as_ref().map(|rescue| &*rescue.save);
        let request = |device: &dyn Connection| save(device, history, &before, after, attempt);
        let result = talk.run(device, request);
        (result, talk.rescue)
    }

    /// Odczyt po podłączeniu albo uruchomieniu programu.
    fn read(
        device: &dyn Connection,
        history: Option<&History>,
        place: Option<Rescue>,
    ) -> Option<Rescue> {
        reread(device, history, place.map(Rescue::returned)).1
    }

    /// Odczyt na wciąż otwartej stronie.
    fn reread(
        device: &dyn Connection,
        history: Option<&History>,
        rescue: Option<Rescue>,
    ) -> (Result<Settings, Error>, Option<Rescue>) {
        let mut talk = talk(Task::Read, history, rescue);
        let result = talk.run(device, |device| device.read());
        (result, talk.rescue)
    }

    fn restore(
        device: &dyn Connection,
        history: Option<&History>,
        rescue: &Rescue,
    ) -> (Result<Settings, Error>, Option<Rescue>) {
        let mut talk = talk(Task::Restore, history, Some(rescue.clone()));
        let request = |device: &dyn Connection| bring_back(&rescue.save, "Test", device, history);
        let result = talk.run(device, request);
        (result, talk.rescue)
    }

    #[test]
    fn a_half_written_device_gets_its_settings_back() {
        let dir = tempfile::tempdir().unwrap();
        let history = history(&dir);
        let (before, after) = (mouse(400, 5), mouse(800, 9));
        let device = Fake::new(before.clone(), 1);
        let (failed, rescue) = write(&device, Some(&history), &after, None);
        assert_eq!(failed, Err(Error::NotConfirmed));
        let rescue = rescue.unwrap();
        assert!(rescue.sure);
        assert_eq!(device.read(), Ok(mouse(800, 5)));
        // Powrót też może się nie udać, a oferta zostaje.
        let (failed, rescue) = restore(&device, Some(&history), &rescue);
        assert_eq!(failed, Err(Error::NotConfirmed));
        *device.room.lock().unwrap() = usize::MAX;
        device.sent();
        let (back, left) = restore(&device, Some(&history), &rescue.unwrap());
        assert_eq!((back, left), (Ok(before), None));
        assert_eq!(device.sent(), [Setting::DpiStage(1)]);
        assert_eq!(history.unfinished(), None);
    }

    #[test]
    fn replugging_a_device_without_a_readout_keeps_the_offer() {
        let dir = tempfile::tempdir().unwrap();
        let history = history(&dir);
        let before = blind(mouse(400, 5));
        // Bez pliku ofertę przenosi sama strona, a po restarcie sam plik.
        for (disk, memory) in [(None, true), (Some(&history), false)] {
            let device = Blind::new(mouse(400, 5), 1);
            let (failed, rescue) = write(&device, disk, &blind(mouse(800, 9)), None);
            assert_eq!(failed, Err(Error::Unavailable));
            assert_eq!(device.read().as_ref(), Ok(&before));
            assert_eq!(device.real.read(), Ok(mouse(800, 5)));
            let kept = read(&device, disk, rescue.filter(|_| memory)).unwrap();
            assert!(!kept.sure);
            *device.real.room.lock().unwrap() = usize::MAX;
            let (back, left) = restore(&device, disk, &kept);
            assert_eq!((back, left), (Ok(before.clone()), None));
            assert_eq!(device.real.read(), Ok(mouse(400, 5)));
            assert_eq!(read(&device, disk, None), None);
        }
    }

    #[test]
    fn replugging_a_readable_device_keeps_only_a_justified_offer() {
        let dir = tempfile::tempdir().unwrap();
        let history = history(&dir);
        let (before, after) = (mouse(400, 5), mouse(800, 9));
        for (room, needed) in [(0, false), (1, true), (2, false)] {
            let device = Fake::new(before.clone(), room);
            // Kabel wypadł, zanim program dostał odpowiedź.
            let attempt = Rescue::new("Test", &before, &after, None);
            let mut cut = talk(Task::Save(String::new()), Some(&history), attempt.clone());
            let saved = attempt.as_ref().map(|rescue| &*rescue.save);
            let request = |device: &dyn Connection| {
                let _ = save(device, Some(&history), &before, &after, saved);
                Err(Error::Unavailable)
            };
            assert!(cut.run(&device, request).is_err());
            assert_eq!(cut.rescue, attempt.map(Rescue::returned));
            let kept = read(&device, Some(&history), cut.rescue);
            assert_eq!(kept.is_some(), needed, "{room}");
            assert_eq!(history.unfinished().is_some(), needed);
        }
    }

    #[test]
    fn a_program_closed_during_a_write_offers_the_restore_at_the_next_start() {
        let dir = tempfile::tempdir().unwrap();
        let mut device = Blind::new(mouse(400, 5), 1);
        device.crash = true;
        let interrupted = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            write(&device, Some(&history(&dir)), &blind(mouse(800, 9)), None)
        }));
        assert!(interrupted.is_err());
        // Nowy proces zna tylko plik.
        device.crash = false;
        let history = history(&dir);
        *device.real.room.lock().unwrap() = usize::MAX;
        let kept = read(&device, Some(&history), None).unwrap();
        let (back, left) = restore(&device, Some(&history), &kept);
        assert_eq!((back, left), (Ok(blind(mouse(400, 5))), None));
        assert_eq!(device.real.read(), Ok(mouse(400, 5)));
        assert_eq!(history.unfinished(), None);
    }

    #[test]
    fn a_device_that_came_back_needs_a_look_before_the_restore() {
        let dir = tempfile::tempdir().unwrap();
        let history = history(&dir);
        let device = Blind::new(mouse(400, 5), 1);
        let (_, rescue) = write(&device, Some(&history), &blind(mouse(800, 9)), None);
        for place in [rescue, None] {
            let kept = read(&device, Some(&history), place).unwrap();
            assert!(!kept.sure);
        }
        // Strona pokazuje różnice, choć urządzenie nie ma odczytu, a zapis
        // wysyła wszystko, co mogła zmienić przerwana próba.
        let kept = read(&device, Some(&history), None).unwrap();
        let now = device.read().unwrap();
        let shown = kept.save.possible(&now, &device);
        let wanted = kept.save.point.apply(&shown, &device);
        let changed = [Setting::DpiStage(1), Setting::SleepTime];
        assert_eq!(wanted.changed_from(&shown), changed);
        *device.real.room.lock().unwrap() = usize::MAX;
        device.real.sent();
        device.write(&shown, &wanted).unwrap();
        assert_eq!(device.real.sent(), changed);
        assert_eq!(device.real.read(), Ok(mouse(400, 5)));
    }

    #[test]
    fn another_unit_never_gets_the_offer() {
        let dir = tempfile::tempdir().unwrap();
        let first = history(&dir);
        let device = Fake::new(mouse(400, 5), 1);
        let (_, rescue) = write(&device, Some(&first), &mouse(800, 9), None);
        // Drugi egzemplarz tego samego modelu ma inny identyfikator.
        let second = History::at(dir.path().join("history.json"), "mouse/b".into());
        assert_eq!(read(&device, Some(&second), None), None);
        // Pod innym urządzeniem na stronie oferta czeka na tamto.
        let mut other = talk(Task::Read, Some(&first), None);
        other.name = "Other".into();
        other.run(&device, |device| device.read()).unwrap();
        let hidden = other.rescue.unwrap();
        let now = device.read().unwrap();
        assert!(!hidden.save.fits("Other", &now) && hidden.save.fits("Test", &now));
        let refused = bring_back(&hidden.save, "Other", &device, None);
        assert_eq!(refused, Err(Error::ChangedMeanwhile));
        assert_eq!(
            first.unfinished().as_ref(),
            rescue.as_ref().map(|r| &*r.save)
        );
    }

    fn from(mut settings: Settings, identity: Identity) -> Settings {
        settings.identity = identity;
        settings
    }

    /// Novus zasnął w trakcie zapisu, a za tym samym odbiornikiem 3554:FB07
    /// obudził się Nexus Ultra. Nazwa na stronie jest dla obu taka sama.
    #[test]
    fn another_model_behind_the_receiver_never_gets_the_offer() {
        let (novus, nexus) = (Identity::Own("3f:03".into()), Identity::Own("3f:02".into()));
        let dir = tempfile::tempdir().unwrap();
        let history = history(&dir);
        let device = Fake::new(from(mouse(400, 5), novus.clone()), 1);
        let after = from(mouse(800, 9), novus.clone());
        let (_, rescue) = write(&device, Some(&history), &after, None);
        let rescue = rescue.unwrap();
        assert!(rescue.sure);
        *device.room.lock().unwrap() = usize::MAX;
        *device.now.lock().unwrap() = from(mouse(3200, 0), nexus.clone());
        device.sent();
        let (refused, _) = restore(&device, Some(&history), &rescue);
        assert_eq!(refused, Err(Error::ChangedMeanwhile));
        assert!(device.sent().is_empty());
        assert!(list(&history, &device).is_empty());
        // Druga mysz zapisuje własne ustawienia, a oferta czeka na pierwszą.
        // Może ją teraz przejąć także inny Novus, więc bez jednego kliknięcia.
        let (now, left) = reread(&device, Some(&history), Some(rescue));
        let left = left.unwrap();
        assert!(!left.sure && !left.save.fits("Test", &now.unwrap()));
        let own = from(mouse(1600, 0), nexus);
        let (saved, left) = write(&device, Some(&history), &own, Some(left));
        assert!(saved.is_ok());
        *device.now.lock().unwrap() = from(mouse(800, 5), novus);
        let (now, left) = reread(&device, Some(&history), left);
        let left = left.unwrap();
        assert!(!left.sure && left.save.fits("Test", &now.unwrap()));
    }

    /// Fabryka wpisała w obu sztukach ten sam numer seryjny, więc mają wspólny
    /// identyfikator USB i wspólne punkty.
    #[test]
    fn a_second_unit_with_the_same_serial_needs_a_look() {
        let dir = tempfile::tempdir().unwrap();
        let history = history(&dir);
        let first = Fake::new(mouse(400, 5), 1);
        let (_, rescue) = write(&first, Some(&history), &mouse(800, 9), None);
        let second = Fake::new(mouse(3200, 0), usize::MAX);
        for place in [rescue, None] {
            let kept = read(&second, Some(&history), place).unwrap();
            assert!(!kept.sure);
            // Dalsze odczyty tej strony niczego już nie dowodzą.
            let (_, kept) = reread(&second, Some(&history), Some(kept));
            assert!(!kept.unwrap().sure);
        }
        assert!(second.sent().is_empty());
    }

    #[test]
    fn one_click_lasts_only_while_the_same_device_keeps_answering() {
        let device = Fake::new(mouse(400, 5), 1);
        let (_, rescue) = write(&device, None, &mouse(800, 9), None);
        let (_, rescue) = reread(&device, None, rescue);
        assert!(rescue.as_ref().unwrap().sure);
        let after = |error| {
            let mut talk = talk(Task::Read, None, rescue.clone());
            talk.run(&device, |_| Err(error)).unwrap_err();
            // Mysz się obudziła, ale to może być już inna sztuka.
            reread(&device, None, talk.rescue).1.unwrap().sure
        };
        assert!(after(Error::NotConfirmed) && after(Error::UnexpectedReply));
        for error in [
            Error::Asleep,
            Error::Unavailable,
            Error::NotPaired,
            Error::OtherModel,
            Error::ChangedMeanwhile,
            Error::Ambiguous,
        ] {
            assert!(!after(error), "{error:?}");
        }
        *device.room.lock().unwrap() = usize::MAX;
        let (back, left) = restore(&device, None, &rescue.unwrap());
        assert_eq!((back, left), (Ok(mouse(400, 5)), None));
    }

    #[test]
    fn a_receiver_that_does_not_name_its_mouse_always_needs_a_look() {
        let unknown = |dpi, sleep| from(mouse(dpi, sleep), Identity::Unknown);
        let device = Fake::new(unknown(400, 5), 1);
        let (_, rescue) = write(&device, None, &unknown(800, 9), None);
        let rescue = rescue.unwrap();
        assert!(!rescue.sure && rescue.save.fits("Test", &device.read().unwrap()));
    }

    #[test]
    fn a_new_attempt_does_not_make_an_old_offer_certain() {
        let device = Blind::new(mouse(400, 5), 0);
        let (_, first) = write(&device, None, &blind(mouse(800, 5)), None);
        let back = first.map(Rescue::returned);
        let (_, both) = write(&device, None, &blind(mouse(400, 9)), back);
        assert!(!both.unwrap().sure);
    }

    #[test]
    fn a_point_of_another_profile_is_refused_and_waits() {
        let dir = tempfile::tempdir().unwrap();
        let history = history(&dir);
        let on = |mut settings: Settings, active| {
            settings.profiles = Some(Profiles { active, count: 3 });
            settings
        };
        let device = Fake::new(on(mouse(400, 5), 1), 1);
        let (_, rescue) = write(&device, Some(&history), &on(mouse(800, 9), 1), None);
        *device.room.lock().unwrap() = usize::MAX;
        *device.now.lock().unwrap() = on(mouse(3200, 0), 2);
        assert!(list(&history, &device).is_empty());
        device.sent();
        let (refused, left) = restore(&device, Some(&history), &rescue.unwrap());
        assert_eq!(refused, Err(Error::ChangedMeanwhile));
        assert!(!may_be_partial(Error::ChangedMeanwhile));
        assert!(device.sent().is_empty());
        // Udany zapis w drugim profilu nie kończy sprawy pierwszego.
        let (saved, left) = write(&device, Some(&history), &on(mouse(1600, 0), 2), left);
        assert!(saved.is_ok());
        assert!(!left.unwrap().save.fits("Test", &device.read().unwrap()));
        *device.now.lock().unwrap() = on(mouse(800, 5), 1);
        let kept = read(&device, Some(&history), None).unwrap();
        let (back, left) = restore(&device, Some(&history), &kept);
        assert_eq!((back, left), (Ok(on(mouse(400, 5), 1)), None));
    }

    #[test]
    fn success_ends_the_offer_and_a_refusal_changes_nothing() {
        let rescue = |dpi| Rescue::new("Test", &mouse(400, 5), &mouse(dpi, 5), None);
        let (new, old) = (rescue(800), rescue(1600));
        let left = |task, result: Result<&Settings, Error>| {
            let mut talk = talk(task, None, new.clone());
            talk.older = old.clone();
            talk.left(result)
        };
        let save = || Task::Save(String::new());
        let now = mouse(3200, 5);
        for task in [save(), Task::Restore, Task::Reset] {
            assert_eq!(left(task, Ok(&now)), None);
        }
        // Niczego nie wysłano, więc liczy się poprzedni nieudany zapis.
        assert_eq!(left(save(), Err(Error::Ambiguous)), old);
        assert_eq!(left(Task::Reset, Err(Error::OtherModel)), old);
        for (task, error) in [
            (save(), Error::NotConfirmed),
            (Task::Restore, Error::Ambiguous),
            (Task::Profile(1), Error::Asleep),
            (Task::Read, Error::Unavailable),
        ] {
            assert_eq!(left(task, Err(error)), new);
        }
        // Zmiana profilu kończy ofertę tylko wtedy, gdy odczyt czegoś dowodzi.
        assert_eq!(left(Task::Profile(1), Ok(&now)), new);
        assert_eq!(left(Task::Profile(1), Ok(&mouse(400, 5))), None);
    }

    #[test]
    fn two_failed_saves_without_a_readout_are_undone_together() {
        let device = Blind::new(mouse(400, 5), 0);
        let (_, first) = write(&device, None, &blind(mouse(800, 5)), None);
        // Obie próby zmieniły urządzenie, choć program dostał błędy.
        *device.real.now.lock().unwrap() = mouse(800, 5);
        let (_, both) = write(&device, None, &blind(mouse(400, 9)), first);
        *device.real.now.lock().unwrap() = mouse(800, 9);
        *device.real.room.lock().unwrap() = usize::MAX;
        let (back, _) = restore(&device, None, &both.unwrap());
        assert_eq!(back, Ok(blind(mouse(400, 5))));
        assert_eq!(device.real.read(), Ok(mouse(400, 5)));
    }

    #[test]
    fn initial_values_are_nothing_to_go_back_to() {
        let mut unknown = mouse(400, 5);
        unknown.origin = Origin::Assumed;
        assert_eq!(
            Unfinished::new("Test", &unknown, &mouse(800, 5), None),
            None
        );
    }

    #[test]
    fn an_unwritable_history_blocks_save_and_reset_before_io() {
        let dir = tempfile::tempdir().unwrap();
        // Plik w miejscu folderu, więc nie da się w nim niczego utworzyć.
        let file = dir.path().join("file");
        std::fs::write(&file, "").unwrap();
        let history = History::at(file.join("history.json"), "mouse/full-disk".into());
        let device = Fake::new(mouse(400, 5), usize::MAX);
        let before = mouse(400, 5);
        let attempt = Unfinished::new("Test", &before, &mouse(800, 5), None);
        let saved = save(
            &device,
            Some(&history),
            &before,
            &mouse(800, 5),
            attempt.as_ref(),
        );
        assert_eq!(saved, Err(Error::HistoryUnavailable));
        assert_eq!(
            reset(&device, Some(&history), &before, attempt.as_ref()),
            Err(Error::HistoryUnavailable)
        );
        assert!(device.sent().is_empty());
        assert_eq!(device.read().unwrap(), before);
        let noted = trace::snapshot("test").events;
        let own = |event: &trace::Event| event.text.starts_with("restore points not saved");
        assert!(noted.iter().any(|event| own(event) && event.is_error));

        // Użytkownik naprawia katalog i ponownie zapisuje ten sam szkic.
        std::fs::remove_file(&file).unwrap();
        let wanted = mouse(800, 5);
        assert_eq!(
            save(&device, Some(&history), &before, &wanted, attempt.as_ref()),
            Ok(wanted)
        );
        let reopened = History::at(file.join("history.json"), "mouse/full-disk".into());
        assert_eq!(reopened.unfinished(), attempt);
    }

    #[test]
    fn history_warning_cancel_and_consent_are_bound_to_one_draft_and_connection() {
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("file");
        std::fs::write(&file, "").unwrap();
        let path = file.join("history.json");
        let history = History::at(path.clone(), "mouse/a".into());
        let before = mouse(400, 5);
        let wanted = mouse(800, 5);
        let fake = Arc::new(Fake::new(before.clone(), usize::MAX));
        let mut device = Device {
            name: "Test".into(),
            instance: "a".into(),
            kind: crate::DeviceKind::Mouse,
            connection: Some(fake.clone()),
            lights: None,
            note: String::new(),
        };
        let mut draft = Draft {
            stored: Rc::new(before.clone()),
            edited: Rc::new(wanted.clone()),
            guessed: false,
            restored: None,
            outcome: None,
        };
        let attempt = Rescue::new("Test", &before, &wanted, None).unwrap();
        let fail = || {
            save(
                fake.as_ref(),
                Some(&history),
                &before,
                &wanted,
                Some(&attempt.save),
            )
        };
        assert_eq!(fail(), Err(Error::HistoryUnavailable));
        let warning = |device: &Device, draft: &Draft| {
            HistoryWarning::capture(
                &Task::Save(String::new()),
                device,
                Some(draft),
                Some(attempt.clone()),
            )
            .unwrap()
        };
        let cancelled = warning(&device, &draft);
        let mut slot = Some(cancelled.clone());
        assert!(
            HistoryWarning::decide(&mut slot, &cancelled, &device, Some(&draft), false).is_none()
        );
        assert!(slot.is_none() && fake.sent().is_empty());
        assert_eq!(*draft.edited, wanted);

        let shown = warning(&device, &draft);
        slot = Some(shown.clone());
        assert!(
            HistoryWarning::decide(&mut slot, &cancelled, &device, Some(&draft), true).is_none()
        );
        assert!(slot.is_some());
        draft.edited = Rc::new(mouse(1200, 5));
        assert!(HistoryWarning::decide(&mut slot, &shown, &device, Some(&draft), true).is_none());
        draft.edited = Rc::new(wanted.clone());
        let shown = warning(&device, &draft);
        slot = Some(shown.clone());
        device.connection = Some(Arc::new(Fake::new(before.clone(), usize::MAX)));
        assert!(HistoryWarning::decide(&mut slot, &shown, &device, Some(&draft), true).is_none());
        device.connection = Some(fake.clone());
        let shown = warning(&device, &draft);
        slot = Some(shown.clone());
        let approved =
            HistoryWarning::decide(&mut slot, &shown, &device, Some(&draft), true).unwrap();
        assert_eq!(
            approved.run(fake.as_ref(), Some(&history)),
            Ok(wanted.clone())
        );
        assert_eq!(fake.sent(), [Setting::DpiStage(1)]);
        assert!(HistoryWarning::decide(&mut slot, &shown, &device, Some(&draft), true).is_none());
        assert_eq!(fail(), Err(Error::HistoryUnavailable));
        assert!(fake.sent().is_empty());
        // Po opróżnieniu dysku nie ma fałszywego punktu z zatwierdzonego wyjątku.
        std::fs::remove_file(&file).unwrap();
        let reopened = History::at(path, "mouse/a".into());
        assert!(reopened.points().is_empty() && reopened.unfinished().is_none());
        assert!(HistoryWarning::capture(&Task::Restore, &device, Some(&draft), None).is_none());
    }

    #[test]
    fn a_confirmed_reset_rechecks_the_bank_and_saves_history_if_space_is_back() {
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("file");
        std::fs::write(&file, "").unwrap();
        let path = file.join("history.json");
        let history = History::at(path.clone(), "mouse/a".into());
        let mut before = mouse(400, 5);
        before.physical_profile = Some(1);
        before.can_restore_factory = true;
        let fake = Arc::new(Fake::new(before.clone(), usize::MAX));
        let device = Device {
            name: "Test".into(),
            instance: "a".into(),
            kind: crate::DeviceKind::Mouse,
            connection: Some(fake.clone()),
            lights: None,
            note: String::new(),
        };
        let draft = Draft {
            stored: Rc::new(before.clone()),
            edited: Rc::new(before.clone()),
            guessed: false,
            restored: None,
            outcome: None,
        };
        let approved = || {
            let attempt = Rescue::new("Test", &before, &before, None).unwrap();
            assert_eq!(
                reset(fake.as_ref(), Some(&history), &before, Some(&attempt.save)),
                Err(Error::HistoryUnavailable)
            );
            let shown = HistoryWarning::capture(&Task::Reset, &device, Some(&draft), Some(attempt))
                .unwrap();
            let mut slot = Some(shown.clone());
            HistoryWarning::decide(&mut slot, &shown, &device, Some(&draft), true).unwrap()
        };
        let first = approved();
        fake.now.lock().unwrap().physical_profile = Some(2);
        assert_eq!(
            first.run(fake.as_ref(), Some(&history)),
            Err(Error::ChangedMeanwhile)
        );
        fake.now.lock().unwrap().physical_profile = Some(1);
        let second = approved();
        assert_eq!(second.task(), Task::Reset);
        std::fs::remove_file(&file).unwrap();
        let mut talk = talk(Task::Reset, Some(&history), second.attempt.clone());
        let now = talk
            .run(fake.as_ref(), |connection| {
                second.run(connection, Some(&history))
            })
            .unwrap();
        assert_eq!(now, mouse(1600, 0));
        let reopened = History::at(path, "mouse/a".into());
        assert_eq!(reopened.points().len(), 1);
        assert!(reopened.unfinished().is_none());
    }

    #[test]
    fn an_override_only_save_creates_a_durable_marker_for_memory_values() {
        let dir = tempfile::tempdir().unwrap();
        let history = history(&dir);
        let mut before = mouse(400, 5);
        before.unsaved = true;
        before
            .persisted
            .push((Setting::DpiStage(1), ngine_core::device::Value::Number(800)));
        let fake = Fake::new(before.clone(), 0);
        let attempt = Unfinished::new("Test", &before, &before, None).unwrap();
        save(&fake, Some(&history), &before, &before, Some(&attempt)).unwrap();
        let durable = history.unfinished().unwrap();
        assert_eq!(durable.restore(&mouse(400, 5), &fake), mouse(800, 5));
    }

    #[test]
    fn rollback_only_touches_attempted_fields() {
        let before = mouse(400, 5);
        let device = Fake::new(mouse(800, 5), usize::MAX);
        let rescue = Rescue::new("Test", &before, &mouse(400, 9), None).unwrap();
        assert!(!rescue.save.is_needed("Test", &device.read().unwrap()));
        *device.now.lock().unwrap() = mouse(800, 7);
        let (back, left) = restore(&device, None, &rescue);
        assert_eq!((back, left), (Ok(mouse(800, 5)), None));
        assert_eq!(device.sent(), [Setting::SleepTime]);
    }

    #[test]
    fn two_interrupted_profiles_survive_reopening_and_independent_restore() {
        let dir = tempfile::tempdir().unwrap();
        let history = history(&dir);
        let on = |bank, mut settings: Settings| {
            settings.physical_profile = Some(bank);
            settings
        };
        for bank in [3, 5] {
            let device = Fake::new(on(bank, mouse(400, 5)), 1);
            let (result, _) = write(&device, Some(&history), &on(bank, mouse(800, 9)), None);
            assert_eq!(result, Err(Error::NotConfirmed));
        }
        let mut place = None;
        for bank in [3, 5] {
            let device = Fake::new(on(bank, mouse(800, 5)), usize::MAX);
            let found = read(&device, Some(&history), place).unwrap();
            assert!(found.save.fits("Test", &device.read().unwrap()));
            let (back, _) = restore(&device, Some(&history), &found);
            assert_eq!(back, Ok(on(bank, mouse(400, 5))));
            place = Some(found);
        }
        assert_eq!(history.unfinished(), None);
    }

    #[test]
    fn a_long_list_of_changes_is_cut_and_time_is_relative() {
        let names = |count: usize| (0..count).map(|n| n.to_string());
        assert_eq!(listed(names(3), 3), "0, 1, 2");
        assert_eq!(listed(names(7), 3), t!("device.and_more", "0, 1, 2", 4));
        let line = |count, room| brief("5: ".into(), names(count), 3, room);
        assert_eq!(line(2, 9), "5: 0, 1");
        assert_eq!(line(7, 99), format!("5: {}", listed(names(7), 3)));
        let two = format!("5: {}", listed(names(7), 2));
        assert_eq!(line(7, two.chars().count()), two);
        assert_eq!(line(7, 5), "5: 0…");
        let now = trace::now() / 1_000_000;
        // Po cofnięciu zegara punkt może mieć datę z przyszłości.
        assert_eq!(ago(now + 900), t!("device.ago.now"));
        assert_eq!(ago(now - 5 * 60 - 20), t!("device.ago.minutes", 5));
        assert_eq!(ago(now - 47 * 3600 - 20), t!("device.ago.hours", 47));
        assert_eq!(ago(now - 48 * 3600 - 20), t!("device.ago.days", 2));
    }
}
