//! Jedna karta dla ustawień, które integracja zmienia własnym protokołem,
//! i efektów świetlnych z OpenRGB.
use std::sync::{Arc, Mutex, PoisonError};

use ngine_core::{
    device::{Battery, Connection, Error, Setting, Settings, Storage},
    lights::Shape,
};

struct Joined {
    own: Arc<dyn Connection>,
    effects: Arc<dyn Connection>,
    /// Ustawienia z ostatniego odczytu własnym protokołem.
    keys: Mutex<Vec<Setting>>,
}

pub(super) fn connection(
    own: Arc<dyn Connection>,
    effects: Arc<dyn Connection>,
) -> Arc<dyn Connection> {
    Arc::new(Joined {
        own,
        effects,
        keys: Mutex::default(),
    })
}

fn keys(settings: &Settings) -> Vec<Setting> {
    settings.changed_from(&Settings::new(settings.storage, settings.origin))
}

/// Własne ustawienia mają pierwszeństwo. O tym, co zniknie po odłączeniu,
/// karta mówi przy samym ustawieniu, jeśli obie części różnią się trwałością.
fn merge(mut own: Settings, effects: &Settings) -> Settings {
    if own.storage != effects.storage {
        let short = if own.storage == Storage::UntilReconnected {
            keys(&own)
        } else {
            keys(effects)
        };
        own.storage = Storage::Device;
        own.maybe_forgotten.extend(short);
    }
    own.maybe_forgotten.extend(&effects.maybe_forgotten);
    own.not_reported.extend(&effects.not_reported);
    own.unsaved |= effects.unsaved;
    own.notice = own.notice.or(effects.notice);
    for setting in keys(effects) {
        if own.value(setting).is_none()
            && let Some(input) = effects.input(setting)
        {
            own = own.with(setting, input.clone());
        }
    }
    own
}

impl Joined {
    fn keys(&self) -> Vec<Setting> {
        let keys = self.keys.lock().unwrap_or_else(PoisonError::into_inner);
        keys.clone()
    }

    fn remember(&self, own: &Settings) {
        *self.keys.lock().unwrap_or_else(PoisonError::into_inner) = keys(own);
    }

    /// Część z własnym protokołem i część z efektami.
    fn split(&self, settings: &Settings) -> (Settings, Settings) {
        let keys = self.keys();
        let (mut own, mut effects) = (settings.clone(), settings.clone());
        own.retain(|setting| keys.contains(&setting));
        effects.retain(|setting| !keys.contains(&setting));
        (own, effects)
    }

    /// Jedna część wystarczy, bo mysz może spać, gdy OpenRGB nadal działa.
    fn join(
        &self,
        own: Result<Settings, Error>,
        effects: Result<Settings, Error>,
    ) -> Result<Settings, Error> {
        match (own, effects) {
            (Ok(own), Ok(effects)) => {
                self.remember(&own);
                Ok(merge(own, &effects))
            }
            (Ok(own), Err(_)) => {
                self.remember(&own);
                Ok(own)
            }
            (Err(_), Ok(effects)) => {
                self.keys
                    .lock()
                    .unwrap_or_else(PoisonError::into_inner)
                    .clear();
                Ok(effects)
            }
            (Err(error), Err(_)) => Err(error),
        }
    }
}

impl Connection for Joined {
    /// OpenRGB zna tylko diody, a klawisze opisuje własny protokół.
    fn keyboard_shape(&self) -> Option<Shape> {
        self.own.keyboard_shape()
    }

    fn paints_live(&self) -> bool {
        self.own.paints_live()
    }

    fn read(&self) -> Result<Settings, Error> {
        self.join(self.own.read(), self.effects.read())
    }

    fn battery(&self) -> Result<Option<Battery>, Error> {
        self.own.battery()
    }

    fn write(&self, before: &Settings, after: &Settings) -> Result<Settings, Error> {
        let (own_before, effects_before) = self.split(before);
        let (own_after, effects_after) = self.split(after);
        if !own_after.changed_from(&own_before).is_empty() {
            self.own.write(&own_before, &own_after)?;
        }
        // Efekt można też tylko utrwalić, bez żadnej zmiany.
        if !effects_after.changed_from(&effects_before).is_empty() || before.unsaved {
            self.effects.write(&effects_before, &effects_after)?;
        }
        self.read()
            .map_err(|_| Error::NotConfirmed)?
            .confirm(before, after)
    }

    fn reshape(&self, changed: Setting, draft: Settings) -> Settings {
        let (own, effects) = self.split(&draft);
        if own.value(changed).is_some() {
            return merge(self.own.reshape(changed, own), &effects);
        }
        merge(own, &self.effects.reshape(changed, effects))
    }
}

#[cfg(test)]
mod tests {
    use ngine_core::device::{Input, Origin, Value};

    use super::*;

    /// Pamięta zapisane ustawienia i liczy zapisy.
    struct Part {
        now: Mutex<Result<Settings, Error>>,
        writes: Mutex<u32>,
        full: bool,
    }

    impl Part {
        fn new(storage: Storage, setting: Setting) -> Arc<Self> {
            let settings =
                Settings::new(storage, Origin::Device).with(setting, Input::Toggle(false));
            Arc::new(Self {
                now: Mutex::new(Ok(settings)),
                writes: Mutex::new(0),
                full: setting == OWN,
            })
        }

        fn writes(&self) -> u32 {
            *self.writes.lock().unwrap()
        }
    }

    impl Connection for Part {
        fn keyboard_shape(&self) -> Option<Shape> {
            Some(Shape::Keys { full: self.full })
        }

        fn read(&self) -> Result<Settings, Error> {
            self.now.lock().unwrap().clone()
        }

        fn write(&self, before: &Settings, after: &Settings) -> Result<Settings, Error> {
            *self.writes.lock().unwrap() += 1;
            let mut now = self.now.lock().unwrap();
            let known = keys(now.as_ref().unwrap());
            // Druga część nigdy nie dostaje cudzych ustawień.
            assert_eq!(keys(before), known);
            assert_eq!(keys(after), known);
            *now = Ok(after.clone());
            now.clone()
        }
    }

    const OWN: Setting = Setting::MotionSync;
    const LIGHT: Setting = Setting::RandomColour;

    fn parts() -> (Arc<Part>, Arc<Part>, Arc<dyn Connection>) {
        let own = Part::new(Storage::UntilReconnected, OWN);
        let effects = Part::new(Storage::Device, LIGHT);
        let joined = connection(own.clone(), effects.clone());
        (own, effects, joined)
    }

    #[test]
    fn each_change_reaches_only_its_own_protocol() {
        let (own, effects, joined) = parts();
        let before = joined.read().unwrap();
        assert_eq!(before.maybe_forgotten, [OWN]);
        let mut after = before.clone();
        assert!(after.set(OWN, Value::Toggle(true)));
        let now = joined.write(&before, &after).unwrap();
        assert_eq!((own.writes(), effects.writes()), (1, 0));
        let mut after = now.clone();
        assert!(after.set(LIGHT, Value::Toggle(true)));
        let now = joined.write(&now, &after).unwrap();
        assert_eq!((own.writes(), effects.writes()), (1, 1));
        assert_eq!((now.is_on(OWN), now.is_on(LIGHT)), (Some(true), Some(true)));
    }

    #[test]
    fn the_key_map_comes_from_the_own_protocol() {
        let (_, _, joined) = parts();
        assert_eq!(joined.keyboard_shape(), Some(Shape::Keys { full: true }));
    }

    #[test]
    fn a_sleeping_mouse_keeps_its_effects() {
        let (own, effects, joined) = parts();
        *own.now.lock().unwrap() = Err(Error::Asleep);
        let now = joined.read().unwrap();
        assert_eq!((now.value(OWN), now.is_on(LIGHT)), (None, Some(false)));
        *effects.now.lock().unwrap() = Err(Error::Unavailable);
        assert_eq!(joined.read().unwrap_err(), Error::Asleep);
    }
}
