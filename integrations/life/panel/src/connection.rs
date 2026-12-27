//! Wspólny panel rozmawia z urządzeniem HID++ przez silnik, który jako jedyny
//! trzyma jego kanał. Każda operacja to osobne połączenie z silnikiem.

use std::sync::mpsc::{Receiver, channel};
use std::time::{Duration, Instant};

use lifengine_core::gadget::GadgetSettings;
use lifengine_core::shared::{describe, plan, profile_place};
use lifengine_core::{Command, OnboardOrder, Reading, Update, ipc};
use ngine_core::device::{Connection, Error, Settings};

/// Tyle czekamy, aż silnik wystartuje i znajdzie urządzenie.
const SEARCH: Duration = Duration::from_secs(6);
/// Odczyt wszystkich profili przez radio trwa do kilku sekund.
const ANSWER: Duration = Duration::from_secs(5);
/// Przerwa przed ponownym pytaniem.
const PAUSE: Duration = Duration::from_millis(300);
/// Niektóre słuchawki jeszcze chwilę podają starą wartość.
const CONFIRMATIONS: u32 = 3;

pub struct EngineConnection {
    instance: String,
}

impl EngineConnection {
    pub fn new(instance: String) -> Self {
        Self { instance }
    }

    fn engine(&self) -> Result<Pipe, Error> {
        Pipe::open(self.instance.clone())
    }
}

impl Connection for EngineConnection {
    fn read(&self) -> Result<Settings, Error> {
        Ok(describe(&self.engine()?.read()?))
    }

    fn write(&self, before: &Settings, after: &Settings) -> Result<Settings, Error> {
        write(&mut self.engine()?, before, after)
    }

    fn select_profile(&self, number: u8) -> Result<Settings, Error> {
        select_profile(&mut self.engine()?, number)
    }
}

/// Silnik widziany przez zapis. W testach zastępuje go urządzenie w pamięci.
trait Engine {
    fn read(&mut self) -> Result<Reading, Error>;
    fn order(&mut self, to: &Reading, order: OnboardOrder) -> Result<(), Error>;
    fn set(&mut self, to: &Reading, settings: GadgetSettings) -> Result<(), Error>;
    fn pause(&self);
}

fn write(engine: &mut impl Engine, before: &Settings, after: &Settings) -> Result<Settings, Error> {
    let reading = engine.read()?;
    let plan = plan(&reading, before, after)?;
    let same = |now: &Reading| {
        now.gadget.identity() == before.identity
            && now.gadget.connection == reading.gadget.connection
            && now
                .gadget
                .memory()
                .and_then(|memory| memory.current_sector())
                == before.physical_profile
    };
    if let Some(order) = plan.device.clone() {
        engine.order(&reading, order)?;
        let stored = engine.read()?;
        // Po nieudanym zapisie program dalej pilnuje poprzednich wartości.
        if !same(&stored) || stored.gadget.error.is_some() || !plan.device_confirmed(&stored) {
            return Err(Error::NotConfirmed);
        }
    }
    if plan.program != reading.settings {
        engine.set(&reading, plan.program.clone())?;
    }
    for attempt in 1.. {
        let result = engine.read()?;
        if same(&result) && plan.confirmed_by(&result) {
            return Ok(describe(&result));
        }
        if attempt == CONFIRMATIONS {
            break;
        }
        engine.pause();
    }
    Err(Error::NotConfirmed)
}

fn select_profile(engine: &mut impl Engine, number: u8) -> Result<Settings, Error> {
    let reading = engine.read()?;
    let place = profile_place(&reading.gadget, number).ok_or(Error::EmptyProfile)?;
    let target = reading
        .gadget
        .memory()
        .and_then(|memory| memory.target(place))
        .ok_or(Error::ChangedMeanwhile)?;
    engine.order(&reading, OnboardOrder::Use(target))?;
    let result = engine.read()?;
    if result.gadget.identity() == reading.gadget.identity()
        && result.gadget.connection == reading.gadget.connection
        && result.gadget.error.is_none()
        && result.gadget.memory().is_some_and(|memory| {
            memory.active == place && memory.current_sector() == Some(target.sector)
        })
    {
        Ok(describe(&result))
    } else {
        Err(Error::NotConfirmed)
    }
}

struct Pipe {
    instance: String,
    commands: ipc::Sender,
    updates: Receiver<Update>,
    question: u64,
}

impl Pipe {
    fn open(instance: String) -> Result<Self, Error> {
        if !crate::link::ensure_engine() {
            return Err(Error::Unavailable);
        }
        let (commands, mut messages) = ipc::connect_full().map_err(|_| Error::Unavailable)?;
        let (sender, updates) = channel();
        // Potok nie ma odczytu z limitem czasu. Wątek kończy się, gdy silnik
        // potwierdzi zakończenie rozmowy.
        std::thread::spawn(move || {
            while let Ok(Some(update)) = messages.recv::<Update>() {
                if sender.send(update).is_err() {
                    return;
                }
            }
        });
        Ok(Self {
            instance,
            commands,
            updates,
            question: 0,
        })
    }

    fn send(&mut self, command: &Command) -> Result<(), Error> {
        self.commands.send(command).map_err(|_| Error::Unavailable)
    }

    /// Pyta raz. `None`, gdy silnik nie widzi urządzenia albo jeszcze startuje.
    fn ask(&mut self) -> Result<Option<Reading>, Error> {
        self.question += 1;
        self.send(&Command::Read(self.question, self.instance.clone()))?;
        let deadline = Instant::now() + ANSWER;
        loop {
            let left = deadline.saturating_duration_since(Instant::now());
            match self.updates.recv_timeout(left) {
                Ok(Update::Reading(question, reading)) if question == self.question => {
                    return Ok(reading.map(|reading| *reading));
                }
                Ok(_) => {}
                Err(_) => return Ok(None),
            }
        }
    }
}

impl Drop for Pipe {
    fn drop(&mut self) {
        let _ = self.commands.finish();
    }
}

impl Engine for Pipe {
    fn read(&mut self) -> Result<Reading, Error> {
        let started = Instant::now();
        loop {
            if let Some(reading) = self.ask()? {
                return Ok(reading);
            }
            if started.elapsed() >= SEARCH {
                return Err(Error::Unavailable);
            }
            self.pause();
        }
    }

    fn order(&mut self, to: &Reading, order: OnboardOrder) -> Result<(), Error> {
        let gadget = &to.gadget;
        self.send(&Command::Onboard(
            gadget.id.clone(),
            gadget.connection,
            order,
        ))
    }

    fn set(&mut self, to: &Reading, settings: GadgetSettings) -> Result<(), Error> {
        let gadget = &to.gadget;
        let settings = Box::new(settings);
        self.send(&Command::Gadget(
            gadget.id.clone(),
            gadget.connection,
            settings,
        ))
    }

    fn pause(&self) {
        std::thread::sleep(PAUSE);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use lifengine_core::gadget::{Dial, Gadget, Kind};
    use lifengine_core::onboard::{Onboard, Press, Stored};
    use ngine_core::device::{Setting, Value};

    struct Mouse {
        reading: Reading,
        /// Tyle odczytów podaje jeszcze stan sprzed zmiany.
        late: u32,
        previous: Option<Reading>,
        refuses: bool,
        orders: Vec<OnboardOrder>,
        sets: u32,
    }

    impl Engine for Mouse {
        fn read(&mut self) -> Result<Reading, Error> {
            if self.late > 0
                && let Some(previous) = &self.previous
            {
                self.late -= 1;
                return Ok(previous.clone());
            }
            Ok(self.reading.clone())
        }

        fn order(&mut self, _: &Reading, order: OnboardOrder) -> Result<(), Error> {
            self.orders.push(order.clone());
            if self.refuses {
                self.reading.gadget.error = Some("odmowa".into());
                return Ok(());
            }
            let onboard = self.reading.gadget.onboard.as_mut().unwrap();
            match order {
                OnboardOrder::Save(target, stored) => {
                    assert_eq!(onboard.target(target.number), Some(target));
                    onboard.profiles[target.number as usize] = *stored;
                }
                OnboardOrder::Use(target) => {
                    assert_eq!(onboard.target(target.number), Some(target));
                    onboard.active = target.number;
                }
                _ => unreachable!(),
            }
            Ok(())
        }

        fn set(&mut self, _: &Reading, settings: GadgetSettings) -> Result<(), Error> {
            self.previous = Some(self.reading.clone());
            self.sets += 1;
            self.reading.gadget.sidetone = settings.sidetone.or(self.reading.gadget.sidetone);
            self.reading.settings = settings;
            Ok(())
        }

        fn pause(&self) {}
    }

    fn mouse() -> Mouse {
        let profile = Stored {
            on: true,
            rate: 1000,
            dpi: [400, 800, 0, 0, 0],
            buttons: vec![Press::Mouse(1), Press::Mouse(2)],
            ..Default::default()
        };
        let gadget = Gadget {
            kind: Kind::Mouse,
            dpi: Some(Dial {
                options: (100..=3200).step_by(50).collect(),
                value: 400,
            }),
            sidetone: Some(20),
            onboard: Some(Onboard {
                profiles: vec![profile.clone(), profile],
                sectors: vec![1, 2],
                ..Default::default()
            }),
            ..Default::default()
        };
        Mouse {
            reading: Reading {
                gadget,
                settings: GadgetSettings::default(),
            },
            late: 0,
            previous: None,
            refuses: false,
            orders: Vec::new(),
            sets: 0,
        }
    }

    fn changed(mouse: &Mouse, setting: Setting, value: u32) -> (Settings, Settings) {
        let before = describe(&mouse.reading);
        let mut after = before.clone();
        assert!(after.set(setting, Value::Number(value)));
        (before, after)
    }

    #[test]
    fn nothing_is_sent_when_nothing_changed() {
        let mut mouse = mouse();
        let settings = describe(&mouse.reading);
        assert_eq!(
            write(&mut mouse, &settings, &settings),
            Ok(settings.clone())
        );
        assert!(mouse.orders.is_empty() && mouse.sets == 0);
    }

    #[test]
    fn a_changed_override_or_stored_rate_stops_the_plan_before_io() {
        for (old, new, persisted) in [
            (None, Some(250), 1000),
            (Some(250), None, 1000),
            (Some(250), Some(500), 1000),
            (Some(250), Some(250), 500),
        ] {
            let mut mouse = mouse();
            mouse.reading.gadget.rate = Some(Dial {
                options: vec![250, 500, 1000],
                value: old.unwrap_or(1000),
            });
            mouse.reading.settings.managed = true;
            mouse.reading.settings.rate = old;
            let (before, after) = changed(&mouse, Setting::DpiStage(1), 1200);
            assert_eq!(before.unsaved, old.is_some());
            mouse.reading.settings.rate = new;
            let gadget = &mut mouse.reading.gadget;
            gadget.rate.as_mut().unwrap().value = new.unwrap_or(persisted);
            gadget.onboard.as_mut().unwrap().profiles[0].rate = persisted;
            assert_eq!(
                write(&mut mouse, &before, &after),
                Err(Error::ChangedMeanwhile)
            );
            assert!(mouse.orders.is_empty());
            assert_eq!(mouse.sets, 0);
        }
    }

    #[test]
    fn an_override_only_save_keeps_a_restorable_rate() {
        use ngine_core::device::history::Point;
        let mut mouse = mouse();
        mouse.reading.gadget.rate = Some(Dial {
            options: vec![250, 500, 1000],
            value: 250,
        });
        mouse.reading.settings.managed = true;
        mouse.reading.settings.rate = Some(250);
        let before = describe(&mouse.reading);
        assert!(before.unsaved);
        let point = Point::of(&before).unwrap();
        let now = write(&mut mouse, &before, &before).unwrap();
        assert_eq!(now.number(Setting::PollingRate), Some(250));
        assert!(!now.unsaved);
        let restored = point.apply(&now, &EngineConnection::new("mock".into()));
        let back = write(&mut mouse, &now, &restored).unwrap();
        assert_eq!(back.number(Setting::PollingRate), Some(1000));
        assert_eq!(mouse.orders.len(), 2);
    }

    #[test]
    fn a_profile_change_is_one_save_and_leaves_the_program_alone() {
        let mut mouse = mouse();
        let (before, after) = changed(&mouse, Setting::DpiStage(1), 1200);
        let result = write(&mut mouse, &before, &after).unwrap();
        assert_eq!(result.number(Setting::DpiStage(1)), Some(1200));
        assert_eq!((mouse.orders.len(), mouse.sets), (1, 0));
    }

    #[test]
    fn a_refused_save_is_reported_and_stops_the_rest() {
        let mut mouse = mouse();
        mouse.refuses = true;
        let (before, mut after) = changed(&mouse, Setting::DpiStage(1), 1200);
        assert!(after.set(Setting::Sidetone, Value::Number(70)));
        assert_eq!(write(&mut mouse, &before, &after), Err(Error::NotConfirmed));
        assert_eq!(mouse.sets, 0);
    }

    #[test]
    fn a_late_answer_is_asked_for_again() {
        let mut mouse = mouse();
        let (before, after) = changed(&mouse, Setting::Sidetone, 70);
        mouse.late = 2;
        assert!(write(&mut mouse, &before, &after).is_ok());
        let (before, after) = changed(&mouse, Setting::Sidetone, 30);
        mouse.late = CONFIRMATIONS + 1;
        assert_eq!(write(&mut mouse, &before, &after), Err(Error::NotConfirmed));
    }

    #[test]
    fn selecting_a_profile_shows_its_values() {
        let mut mouse = mouse();
        mouse.reading.gadget.onboard.as_mut().unwrap().profiles[1].dpi[0] = 3200;
        let settings = select_profile(&mut mouse, 2).unwrap();
        assert_eq!(settings.number(Setting::DpiStage(1)), Some(3200));
        assert_eq!(settings.profiles.unwrap().active, 2);
        assert_eq!(select_profile(&mut mouse, 3), Err(Error::EmptyProfile));
        mouse
            .reading
            .gadget
            .onboard
            .as_mut()
            .unwrap()
            .sectors
            .clear();
        assert_eq!(select_profile(&mut mouse, 1), Err(Error::ChangedMeanwhile));
        assert_eq!(mouse.orders.len(), 1);
    }
}
