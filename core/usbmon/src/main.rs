//! `nginehub-usbmon`: jedyny program NGineHub z uprawnieniami administratora.
//! Uruchamia go `pkexec`, a zasady opisuje `io.github.matiserv.nginehub.usbmon`.
//!
//! Umie jedno: nagrać rozmowę wskazanego urządzenia USB do potoku, który
//! dostał. Uprawnienia oddaje, zanim przeczyta pierwsze zdarzenie. Root zostaje
//! tylko w jednym przypadku: gdy sami załadowaliśmy moduł, osobny proces czeka
//! na koniec, żeby go zwolnić, i niczego przy tym nie czyta.

#[cfg(target_os = "linux")]
mod privilege;

#[cfg(target_os = "linux")]
fn main() {
    std::process::exit(privilege::run());
}

/// Na innych systemach pakiet tylko się kompiluje, razem z resztą projektu.
#[cfg(not(target_os = "linux"))]
fn main() {
    eprintln!("nginehub-usbmon works on Linux only");
    std::process::exit(1);
}
