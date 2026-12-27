//! Rozmowa pytanie i odpowiedź. Odpowiedź powtarza początek polecenia, a `FF AA`
//! oznacza odmowę albo uśpione urządzenie.

use std::time::Duration;

use ngine_core::{device::Error, protocols::reports::Port};

use super::command::{Bytes, Change, Question};

/// Dane raportu bez jego numeru.
pub type Reply = [u8; DATA];

const DATA: usize = 64;
/// Tyle bajtów zostaje na polecenie, gdy raport ma numer.
const NUMBERED_DATA: usize = 63;
const REFUSED: [u8; 2] = [0xff, 0xaa];
const REPLY_TIME: Duration = Duration::from_millis(500);
/// Odbiornik potrafi odmówić, zanim przyjdzie właściwa odpowiedź.
const AFTER_REFUSAL: Duration = Duration::from_millis(200);
const SAVE_TIME: Duration = Duration::from_secs(2);
const ATTEMPTS: usize = 3;
/// Tyle obcych raportów pomijamy, czekając na odpowiedź.
const STRAY_REPORTS: usize = 32;

/// Droga do jednego urządzenia. Za odbiornikiem wskazuje je numer raportu.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Address {
    /// Zero oznacza raport bez numeru.
    pub report: u8,
    /// Urządzenie bezprzewodowe może spać.
    pub wireless: bool,
}

pub struct Link<'a> {
    pub port: &'a mut dyn Port,
    pub address: Address,
}

#[derive(Debug)]
enum Answer {
    Accepted(Reply),
    Refused,
    Silence,
}

impl Link<'_> {
    /// Starsze zestawy słuchawkowe powtarzają tylko dwubajtowy kod polecenia.
    pub(super) fn headset_echo(&mut self, data: &[u8]) -> Result<Reply, Error> {
        if self.address.report != 0xcc || !(2..=NUMBERED_DATA).contains(&data.len()) {
            return Err(Error::OtherModel);
        }
        match self.exchange(&data.to_vec(), 2, REPLY_TIME)? {
            Answer::Accepted(reply) if reply[4..6] == REFUSED => Err(Error::NotConfirmed),
            Answer::Accepted(reply) => Ok(reply),
            Answer::Refused => Err(Error::NotConfirmed),
            Answer::Silence => Err(self.no_answer()),
        }
    }

    /// Odpowiedź, bez której nie wiadomo, jak urządzenie jest ustawione.
    pub fn ask(&mut self, question: Question) -> Result<Reply, Error> {
        match self.question(question)? {
            Answer::Accepted(reply) => Ok(reply),
            Answer::Refused if !self.address.wireless => Err(Error::UnexpectedReply),
            Answer::Refused | Answer::Silence => Err(self.no_answer()),
        }
    }

    /// Jedno z wielu podobnych pytań. Odmowa oznacza brak takiego pola, a cisza
    /// utratę urządzenia. Dalsze pytania tylko wydłużałyby czekanie.
    pub fn ask_one_of_many(&mut self, question: Question) -> Result<Option<Reply>, Error> {
        match self.question(question)? {
            Answer::Accepted(reply) => Ok(Some(reply)),
            Answer::Refused => Ok(None),
            Answer::Silence => Err(self.no_answer()),
        }
    }

    fn no_answer(&self) -> Error {
        if self.address.wireless {
            Error::Asleep
        } else {
            Error::Unavailable
        }
    }

    /// `None`, gdy ten egzemplarz nie zna pytania. Panel nie pokazuje wtedy
    /// ustawienia, zamiast zgadywać jego wartość.
    pub fn ask_if_known(&mut self, question: Question) -> Result<Option<Reply>, Error> {
        Ok(match self.question(question)? {
            Answer::Accepted(reply) => Some(reply),
            Answer::Refused | Answer::Silence => None,
        })
    }

    /// Pytanie nic nie zmienia, więc po ciszy można je powtórzyć.
    fn question(&mut self, question: Question) -> Result<Answer, Error> {
        let bytes = question.bytes();
        for _ in 0..ATTEMPTS {
            let answer = self.exchange(&bytes, question.echoed(), REPLY_TIME)?;
            if !matches!(answer, Answer::Silence) {
                return Ok(answer);
            }
        }
        Ok(Answer::Silence)
    }

    /// Zmiany nie powtarzamy. Cisza nie jest błędem, bo o wyniku i tak
    /// rozstrzyga odczyt po zapisie.
    pub fn change(&mut self, change: Change) -> Result<(), Error> {
        match self.send(change, REPLY_TIME)? {
            Answer::Refused => Err(Error::NotConfirmed),
            Answer::Accepted(_) | Answer::Silence => Ok(()),
        }
    }

    /// Trwałego zapisu nie da się sprawdzić odczytem, więc musi go potwierdzić
    /// samo urządzenie.
    pub fn save(&mut self, change: Change) -> Result<(), Error> {
        match self.send(change, SAVE_TIME)? {
            Answer::Accepted(_) => Ok(()),
            Answer::Refused | Answer::Silence => Err(Error::NotConfirmed),
        }
    }

    fn send(&mut self, change: Change, wait: Duration) -> Result<Answer, Error> {
        let answer = self.exchange(&change.bytes(), 4, wait)?;
        Ok(match answer {
            Answer::Accepted(reply) if reply[4..6] == REFUSED => Answer::Refused,
            other => other,
        })
    }

    fn exchange(&mut self, bytes: &Bytes, echoed: usize, wait: Duration) -> Result<Answer, Error> {
        let mut report = vec![0; 1 + self.data_size()];
        report[0] = self.address.report;
        report[1..=bytes.len()].copy_from_slice(bytes);
        self.drop_old_reports()?;
        self.port.send_output(&report)?;

        let mut refused = false;
        for _ in 0..STRAY_REPORTS {
            let wait = if refused { AFTER_REFUSAL } else { wait };
            let Some(input) = self.port.input(self.address.report, wait)? else {
                break;
            };
            let Some(reply) = self.data(&input) else {
                continue;
            };
            if reply[..echoed] == report[1..=echoed] {
                return Ok(Answer::Accepted(reply));
            }
            refused |= reply[..2] == REFUSED;
        }
        Ok(if refused {
            Answer::Refused
        } else {
            Answer::Silence
        })
    }

    /// Spóźniona odpowiedź na poprzednie pytanie wyglądałaby jak bieżąca.
    fn drop_old_reports(&mut self) -> Result<(), Error> {
        for _ in 0..STRAY_REPORTS {
            if self
                .port
                .input(self.address.report, Duration::ZERO)?
                .is_none()
            {
                break;
            }
        }
        Ok(())
    }

    fn data_size(&self) -> usize {
        if self.address.report == 0 {
            DATA
        } else {
            NUMBERED_DATA
        }
    }

    /// Odcina numer raportu. `None` dla raportu o innym numerze, np. zdarzenia.
    fn data(&self, input: &[u8]) -> Option<Reply> {
        let data = match (self.address.report, input) {
            (0, data) => data,
            (report, [first, data @ ..]) if *first == report => data,
            _ => return None,
        };
        let mut reply = [0; DATA];
        let length = data.len().min(DATA);
        reply[..length].copy_from_slice(&data[..length]);
        Some(reply)
    }
}

/// Dwa bajty, młodszy pierwszy.
pub fn number(reply: &Reply, at: usize) -> u16 {
    u16::from_le_bytes([reply[at], reply[at + 1]])
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::protocols::fake::Script;

    const CABLE: Address = Address {
        report: 0,
        wireless: false,
    };
    const PAIRED: Address = Address {
        report: 3,
        wireless: true,
    };

    fn ask(script: &mut Script, address: Address) -> Result<Reply, Error> {
        Link {
            port: script,
            address,
        }
        .ask(Question::Identity)
    }

    #[test]
    fn frames_differ_with_and_without_a_report_number() {
        let mut cable = Script::new([Some(vec![0x12, 0, 0, 0, 9])]);
        assert_eq!(ask(&mut cable, CABLE).unwrap()[4], 9);
        assert_eq!(cable.sent[0].len(), 65);
        let mut paired = Script::new([Some(vec![3, 0x12, 0, 0, 0, 9])]);
        assert_eq!(ask(&mut paired, PAIRED).unwrap()[4], 9);
        assert_eq!(paired.sent[0].len(), 64);
        assert_eq!(paired.sent[0][..2], [3, 0x12]);
    }

    #[test]
    fn events_and_an_early_refusal_do_not_hide_the_answer() {
        let mut script = Script::new([
            Some(vec![3, 0x12, 8, 1, 0, 1]),
            Some(vec![5, 0x12, 0, 0, 0, 7]),
            Some(vec![3, 0xff, 0xaa]),
            Some(vec![3, 0x12, 0, 0, 0, 9]),
        ]);
        assert_eq!(ask(&mut script, PAIRED).unwrap()[4], 9);
        assert_eq!(script.sent.len(), 1);
    }

    #[test]
    fn a_refusal_means_sleep_only_behind_a_receiver() {
        let refusal = || Script::new([Some(vec![0xff, 0xaa]), None]);
        assert_eq!(
            ask(&mut refusal(), CABLE).unwrap_err(),
            Error::UnexpectedReply
        );
        let radio = Address {
            wireless: true,
            ..CABLE
        };
        assert_eq!(ask(&mut refusal(), radio).unwrap_err(), Error::Asleep);
        assert_eq!(
            ask(&mut Script::new([]), CABLE).unwrap_err(),
            Error::Unavailable
        );
    }

    #[test]
    fn questions_are_repeated_after_silence_but_changes_are_not() {
        let mut script = Script::new([None, None, Some(vec![0x12, 0, 0, 0, 5])]);
        assert!(ask(&mut script, CABLE).is_ok());
        assert_eq!(script.sent.len(), 3);

        let mut silent = Script::new([]);
        let mut link = Link {
            port: &mut silent,
            address: CABLE,
        };
        assert_eq!(link.change(Change::ActiveDpiStage(1)), Ok(()));
        assert_eq!(link.save(Change::SaveMouse), Err(Error::NotConfirmed));
        assert_eq!(silent.sent.len(), 2);
    }

    #[test]
    fn a_refusal_inside_the_echo_stops_the_change() {
        let mut script = Script::new([Some(vec![0x51, 0x31, 9, 0, 0xff, 0xaa])]);
        let mut link = Link {
            port: &mut script,
            address: CABLE,
        };
        let result = link.change(Change::ActiveDpiStage(1));
        assert_eq!(result, Err(Error::NotConfirmed));
    }
}
