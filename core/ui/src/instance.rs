//! Kolejne uruchomienia kierujemy do istniejącego okna.
use crate::Navigation;
use ngine_platform::Action;
use std::io;

pub use ngine_platform::quit;

pub fn claim(id: &'static str, nav: Navigation) -> io::Result<bool> {
    register(id, nav, true)
}

pub fn claim_background(id: &'static str, nav: Navigation) -> io::Result<bool> {
    register(id, nav, false)
}

fn register(id: &'static str, nav: Navigation, activate: bool) -> io::Result<bool> {
    ngine_platform::claim(id, activate, move |action| match action {
        Action::Show => nav.show(id),
        Action::Quit => nav.quit(),
    })
}
