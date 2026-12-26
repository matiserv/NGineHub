//! Pakiet OpenRGB i sesje marek. Sesje uruchamiają się same, gdy skan znajdzie
//! pasujący sprzęt. Pobranie pakietu wymaga kliknięcia.
mod supervisor;

use gpui::{App, AppContext};
use ngine_core::openrgb::{self, Family, Running, Session};
use std::{
    sync::{Arc, Condvar, Mutex, MutexGuard},
    time::{Duration, Instant},
};

use crate::hardware::{Hardware, Identified};
use supervisor::State;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum OpenRgbPackage {
    Checking,
    Missing,
    Preparing,
    Ready,
    Failed,
}

impl gpui::Global for OpenRgbPackage {}

impl OpenRgbPackage {
    pub fn current(cx: &App) -> Self {
        cx.try_global::<Self>().copied().unwrap_or(Self::Checking)
    }

    pub fn check(cx: &mut App) {
        if matches!(
            cx.try_global::<Self>(),
            Some(Self::Checking | Self::Preparing)
        ) {
            return;
        }
        cx.set_global(Self::Checking);
        cx.spawn(async move |cx| {
            // Gdy działa OpenRGB użytkownika, własny pakiet jest zbędny.
            let ready = cx
                .background_spawn(async {
                    openrgb::running() != Running::Nobody || openrgb::package_ready()
                })
                .await;
            cx.update(|cx| {
                if Self::current(cx) == Self::Checking {
                    cx.set_global(if ready { Self::Ready } else { Self::Missing });
                }
            });
        })
        .detach();
    }

    /// Zadanie należy do aplikacji, więc zmiana widoku nie gubi wyniku pobrania.
    pub fn prepare(cx: &mut App) {
        if !matches!(Self::current(cx), Self::Missing | Self::Failed) {
            return;
        }
        cx.set_global(Self::Preparing);
        cx.spawn(async move |cx| {
            let result = cx
                .background_spawn(async { openrgb::prepare_package() })
                .await;
            cx.update(|cx| {
                if Self::current(cx) == Self::Preparing {
                    cx.set_global(if result.is_ok() {
                        Self::Ready
                    } else {
                        Self::Failed
                    });
                }
            });
        })
        .detach();
    }
}

/// Połączenie jednej marki, tak jak widzi je jej strona.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) enum Link {
    /// Brak sprzętu tej marki.
    #[default]
    Idle,
    /// Pakiet czeka na zgodę na pobranie.
    Package,
    Connecting,
    Ready,
    /// Światłami zarządza OpenRGB użytkownika, a my wysyłamy do niego kolory.
    Attached,
    /// OpenRGB użytkownika działa bez serwera SDK.
    Unreachable,
    Retrying,
    /// Próby się skończyły. Następną uruchamia użytkownik.
    Failed,
}

impl Link {
    pub fn connected(self) -> bool {
        matches!(self, Self::Ready | Self::Attached)
    }
}

/// Kontrolery jednej marki z ostatniego skanu.
#[derive(Clone)]
pub(crate) struct Roster {
    pub session: Arc<Session>,
    pub devices: Arc<[Identified]>,
    /// Rośnie po każdym nowym połączeniu i zmianie listy.
    pub revision: u64,
}

/// Zmiana, po której otwarta strona musi się odświeżyć.
pub(crate) struct Changed;
impl gpui::Global for Changed {}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Event {
    Package(OpenRgbPackage),
    Link,
    /// Zmieniła się lista kontrolerów, a z nią urządzenia na stronie.
    Devices,
}

#[derive(Clone, Default)]
pub(crate) struct Sessions(Arc<Shared>);

#[derive(Default)]
struct Shared {
    state: Mutex<State>,
    wake: Condvar,
}

impl Shared {
    /// Panika innego wątku nie może zatrzymać okna.
    fn lock(&self) -> MutexGuard<'_, State> {
        self.state
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
    }
}

impl Sessions {
    pub fn monitor(&self, cx: &mut App) {
        let (sender, inbox) = async_channel::unbounded();
        supervisor::spawn(self.0.clone(), move |event| {
            let _ = sender.try_send(event);
        });
        cx.set_global(Changed);
        OpenRgbPackage::check(cx);
        let sessions = self.clone();
        cx.observe_global::<OpenRgbPackage>(move |cx| {
            if OpenRgbPackage::current(cx) == OpenRgbPackage::Ready {
                sessions.change(State::package_ready);
            }
        })
        .detach();
        cx.spawn(async move |cx| {
            while let Ok(event) = inbox.recv().await {
                cx.update(|cx| match event {
                    // Trwające pobieranie samo ogłosi swój wynik.
                    Event::Package(state) => {
                        let now = OpenRgbPackage::current(cx);
                        if now != OpenRgbPackage::Preparing && now != state {
                            cx.set_global(state);
                        }
                    }
                    Event::Link => cx.set_global(Changed),
                    Event::Devices => {
                        cx.set_global(Changed);
                        crate::device_panel::reload(cx);
                    }
                });
            }
        })
        .detach();
    }

    fn change(&self, change: impl FnOnce(&mut State)) {
        let mut state = self.0.lock();
        change(&mut state);
        state.changed = true;
        self.0.wake.notify_all();
    }

    /// Marka ma sprzęt w ostatnim skanie. `expected` wylicza egzemplarze USB,
    /// które OpenRGB powinien znaleźć.
    pub fn want(&self, hardware: Hardware, expected: Vec<String>) {
        if self.0.lock().is_wanted(hardware.family, &expected) {
            return;
        }
        self.change(|state| state.want(hardware, expected));
    }

    pub fn forget(&self, family: Family) {
        if self.0.lock().has(family) {
            self.change(|state| state.forget(family));
        }
    }

    /// Odczytaj ponownie strefy i listę kontrolerów z działającej sesji.
    pub fn survey(&self, family: Family) {
        self.change(|state| state.survey(family));
    }

    pub fn retry(&self, family: Family) {
        self.change(|state| state.retry(family));
    }

    pub fn link(&self, family: Family) -> Link {
        self.0.lock().link(family)
    }

    pub fn roster(&self, family: Family) -> Option<Roster> {
        self.0.lock().roster(family)
    }

    /// Kończy własne serwery razem z programem. Zawieszony proces zamknie
    /// system, gdy zniknie nasz.
    pub fn shut_down(&self) {
        self.change(State::shut_down);
        let deadline = Instant::now() + Duration::from_secs(1);
        while self.0.lock().is_leaving() && Instant::now() < deadline {
            std::thread::sleep(Duration::from_millis(10));
        }
    }
}
