//! Jeden wpis autostartu na aplikację. Panel i silnik sprawdzają tę samą
//! ścieżkę, niezależnie od tego, który z nich otworzył użytkownik.
#[cfg(target_os = "linux")]
mod linux;
#[cfg(windows)]
mod windows;

#[derive(Clone, Copy)]
pub struct Startup {
    pub name: &'static str,
    file: &'static str,
    #[cfg(windows)]
    args: &'static str,
}

impl Startup {
    pub const fn new(name: &'static str, file: &'static str, args: &'static str) -> Self {
        #[cfg(target_os = "linux")]
        let _ = args; // Brak zasobnika, autostart otwiera okno.
        Self {
            name,
            file,
            #[cfg(windows)]
            args,
        }
    }
}
