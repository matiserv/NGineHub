//! Nagrywanie rozmowy jednego urządzenia USB przez binarne API usbmon
//! (<https://docs.kernel.org/usb/usbmon.html>). Bez libpcap, bez tekstowego API
//! w debugfs i bez własnego modułu jądra.
//!
//! Z tego samego kodu korzystają dwie strony:
//! - `nginehub-usbmon`, mały program, któremu polkit daje uprawnienia,
//! - NGineHub, gdy administrator sam udostępnił kontu `/dev/usbmonN`.
//!
//! Dzięki temu filtr prywatności jest jeden i działa, zanim dane opuszczą
//! proces, który je przeczytał.
//!
//! Strumień zaczyna się opisami urządzenia, konfiguracji i raportów HID, które
//! jądro ma od podłączenia. Wyglądają jak zwykłe odczyty, ale do urządzenia nic
//! wtedy nie wysyłamy.
//!
//! # Co wolno zatrzymać
//!
//! Zdarzenie zawsze zachowuje czas, adres, stan i długość. Zawartość zostaje
//! tylko wtedy, gdy pozwala na to któryś wiersz. Wątpliwość oznacza samą
//! długość.
//!
//! | Dane | Zawartość zostaje, gdy |
//! |---|---|
//! | Inne urządzenia, dźwięk i obraz | nigdy, nie ma nawet zdarzenia |
//! | Wejście z numerowanymi raportami | opis HID jest cały i zrozumiały, interfejs nie jest klawiaturą ani myszą rozruchową, każdy raport wejściowy ma numer, wszystkie pola i kolekcje tego numeru są na stronach producenta (FF00-FFFF), a długość zgadza się z opisem |
//! | Wejście z jednym raportem bez numeru | jak wyżej, a żaden raport wejściowy interfejsu nie używa zwykłej strony HID |
//! | Odpowiedź na `GET_REPORT(Feature)` | widzieliśmy samo pytanie, a wszystkie pola raportu są na stronach producenta, także w interfejsie rozruchowym |
//! | Odpowiedź na `GET_REPORT(Input)` | jak zwykłe wejście tego interfejsu |
//! | Opis urządzenia, konfiguracji i raportów HID | zawsze, poza tekstami, bo tam jest numer seryjny |
//! | Wyjście do interfejsu HID lub producenta | zawsze, poza kluczami bezpieczeństwa FIDO |
//! | Wszystko inne, np. pamięć masowa albo nieznane żądania sterujące | nigdy |
//!
//! Strona producenta jest warunkiem koniecznym, ale nie wystarczającym.
//! Klawiatura w trybie programowym potrafi wysyłać tym samym kanałem naciśnięte
//! klawisze, dlatego drugi filtr w NGineHub zostawia z wejścia tylko to, co
//! wygląda na odpowiedź.
#![cfg(target_os = "linux")]

pub mod abi;
pub mod device;
pub mod environment;
mod filter;
pub mod helper;
mod recorder;
pub mod reports;

pub use filter::file_header;
pub use recorder::{Batch, Recorder, Source, Usbmon};
