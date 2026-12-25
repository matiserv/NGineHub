//! Jeden pakiet dla wszystkich integracji, oddzielne sesje dla różnych detektorów.
use gpui::{App, AppContext};
use ngine_core::openrgb::{self, Family, Session, StartError};
use std::sync::{Arc, Mutex, Weak};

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
            let ready = cx
                .background_spawn(async { openrgb::package_ready() })
                .await;
            cx.update(|cx| {
                // W trakcie odczytu synchronizacja mogła już przygotować pliki.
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

#[derive(Clone, Default)]
pub(crate) struct Sessions {
    active: Arc<Mutex<[Weak<Session>; Family::COUNT]>>,
    changes: Option<async_channel::Sender<OpenRgbPackage>>,
}

impl Sessions {
    pub fn monitor(&mut self, cx: &mut App) {
        let (sender, inbox) = async_channel::unbounded();
        self.changes = Some(sender);
        OpenRgbPackage::check(cx);
        cx.spawn(async move |cx| {
            while let Ok(state) = inbox.recv().await {
                cx.update(|cx| {
                    // Nowa sesja budzi otwarty panel także wtedy, gdy pliki były już gotowe.
                    if state != OpenRgbPackage::Preparing
                        || OpenRgbPackage::current(cx) != OpenRgbPackage::Ready
                    {
                        cx.set_global(state);
                    }
                });
            }
        })
        .detach();
    }

    pub fn active(&self, family: Family) -> Option<Arc<Session>> {
        self.active.lock().unwrap()[family as usize].upgrade()
    }

    /// Tylko w tle. Zachowujemy kolejność uruchamiania detektorów, ale odczyt
    /// dostępnych sesji na wątku okna nie czeka na pobieranie ani skan.
    pub fn acquire(
        &self,
        family: Family,
        needed: impl FnOnce() -> bool,
    ) -> Result<Arc<Session>, StartError> {
        static START: Mutex<()> = Mutex::new(());
        let _start = START.lock().unwrap();
        if !needed() {
            return Err(StartError::Server);
        }
        if let Some(session) = self.active(family) {
            return Ok(session);
        }
        self.notify(OpenRgbPackage::Preparing);
        let result = Session::open(family).map(Arc::new);
        crate::preferences::diagnostics::openrgb_session(result.as_ref().err());
        if let Ok(session) = &result {
            self.active.lock().unwrap()[family as usize] = Arc::downgrade(session);
        }
        // Błąd startu serwera następuje dopiero po weryfikacji pakietu.
        self.notify(match result {
            Err(StartError::Package) => OpenRgbPackage::Failed,
            _ => OpenRgbPackage::Ready,
        });
        result
    }

    fn notify(&self, state: OpenRgbPackage) {
        if let Some(sender) = &self.changes {
            let _ = sender.try_send(state);
        }
    }
}
