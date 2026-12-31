use std::collections::VecDeque;

use ngine_core::device::Value;

use super::*;

/// Mysz w pamięci: na każdy wysłany raport odpowiada podana funkcja.
struct Fake<F> {
    answer: F,
    size: Option<usize>,
    replies: VecDeque<Vec<u8>>,
    sent: Vec<Vec<u8>>,
}

fn fake<F: FnMut(&[u8]) -> Vec<Vec<u8>>>(size: usize, answer: F) -> Fake<F> {
    Fake {
        answer,
        size: Some(size),
        replies: VecDeque::new(),
        sent: Vec::new(),
    }
}

impl<F: FnMut(&[u8]) -> Vec<Vec<u8>>> Fake<F> {
    fn take(&mut self, report: &[u8]) {
        self.sent.push(report.to_vec());
        self.replies.extend((self.answer)(report));
    }

    /// Początki wysłanych raportów.
    fn starts(&self, length: usize) -> Vec<&[u8]> {
        self.sent.iter().map(|report| &report[..length]).collect()
    }
}

impl<F: FnMut(&[u8]) -> Vec<Vec<u8>>> Port for Fake<F> {
    fn feature_size(&self, _: u8) -> Option<usize> {
        self.size
    }

    fn send_feature(&mut self, report: &[u8]) -> Result<(), Error> {
        self.take(report);
        Ok(())
    }

    fn feature(&mut self, _: u8, _: usize) -> Result<Vec<u8>, Error> {
        self.replies.pop_front().ok_or(Error::Unavailable)
    }

    fn send_output(&mut self, report: &[u8]) -> Result<(), Error> {
        self.take(report);
        Ok(())
    }

    fn input(&mut self, _: u8, _: Duration) -> Result<Option<Vec<u8>>, Error> {
        Ok(self.replies.pop_front())
    }

    fn pause(&mut self, _: Duration) {}
}

fn padded(start: &[u8], length: usize) -> Vec<u8> {
    let mut report = start.to_vec();
    report.resize(length, 0);
    report
}

const UP_TO_1000: [u32; 4] = [125, 250, 500, 1000];

mod sora {
    use super::*;

    /// Stan z podłączonym odbiornikiem i odpowiedzi na odpytywanie.
    fn answer(request: &[u8]) -> Vec<Vec<u8>> {
        let mut reply = padded(&request[..5], 33);
        match request[2] {
            32 => {
                reply[8..12].copy_from_slice(b"M108");
                reply[15] = 149;
                reply[16] = 0x20;
                reply[18] = 70;
                reply[21] = 1;
            }
            _ => reply[5..8].copy_from_slice(&[1, 1, 2]),
        }
        vec![reply]
    }

    #[test]
    fn the_cable_reports_the_rate_and_writes_one_byte() {
        let mut mouse = fake(33, answer);
        let family = Polling::new(Status::Sora(false));
        let before = family.read(&mut mouse).unwrap();
        assert_eq!(before.number(Setting::PollingRate), Some(500));
        assert!(before.not_reported.is_empty());
        let mut after = before.clone();
        assert!(after.set(Setting::PollingRate, Value::Number(125)));
        mouse.sent.clear();
        family.write(&mut mouse, &before, &after).unwrap();
        assert_eq!(
            mouse.sent.last().unwrap()[..8],
            [12, 1, 7, 0, 0x5a, 1, 1, 8]
        );
    }

    #[test]
    fn the_receiver_never_claims_to_know_the_rate() {
        let mut mouse = fake(33, answer);
        let family = Polling::new(Status::Sora(true));
        let before = family.read(&mut mouse).unwrap();
        assert_eq!(before.not_reported, [Setting::PollingRate]);
        assert!(mouse.sent.iter().all(|report| report[2] == 32));
        let mut after = before.clone();
        assert!(after.set(Setting::PollingRate, Value::Number(500)));
        family.write(&mut mouse, &before, &after).unwrap();
        // Wysłana wartość zostaje na karcie, nadal z tym samym zastrzeżeniem.
        let now = family.read(&mut mouse).unwrap();
        assert_eq!(now.number(Setting::PollingRate), Some(500));
        assert_eq!(now.not_reported, [Setting::PollingRate]);
    }

    #[test]
    fn an_old_reply_does_not_confirm_a_write() {
        let mut mouse = fake(33, |request| {
            let mut reply = answer(request);
            reply[0][4] = 1;
            reply
        });
        assert_eq!(kmart::write(&mut mouse, 500), Err(Error::NotConfirmed));
    }

    #[test]
    fn a_missing_rate_keeps_the_battery_on_the_card() {
        let mut mouse = fake(33, |request| match request[2] {
            32 => answer(request),
            _ => Vec::new(),
        });
        let family = Polling::new(Status::Sora(false));
        let now = family.read(&mut mouse).unwrap();
        assert_eq!(now.battery_percent, Some(70));
        assert_eq!(now.number(Setting::PollingRate), None);
    }
}

mod g23 {
    use super::*;

    #[test]
    fn a_still_mouse_shows_its_rate_without_a_battery() {
        let mut mouse = fake(9, |request| match request[1] {
            0x81 => vec![vec![9, 0x81, 5, 0, 0, 0, 0, 0, 0]],
            _ => Vec::new(),
        });
        let now = Polling::new(Status::Incott(true)).read(&mut mouse).unwrap();
        assert_eq!(now.number(Setting::PollingRate), Some(4000));
        assert_eq!(now.battery_percent, None);
    }

    #[test]
    fn the_cable_stops_at_1000_hertz() {
        for (radio, highest) in [(false, 1000), (true, 8000)] {
            let mut mouse = fake(9, |_| vec![vec![9, 0x81, 0, 0, 0, 0, 0, 0, 0]]);
            let Ok(Rate::Stored(1000, offered)) = incott::read(&mut mouse, radio) else {
                panic!("brak odpytywania");
            };
            assert_eq!(offered.last(), Some(&highest));
        }
        let mut mouse = fake(9, |_| Vec::new());
        incott::write(&mut mouse, 2000).unwrap();
        assert_eq!(mouse.sent, [[9, 1, 6, 0, 0, 0, 0, 0, 0]]);
    }
}

mod vt2 {
    use super::*;

    /// Wybrany jest trzeci profil, a w nim 4000 Hz.
    fn answer(request: &[u8]) -> Vec<Vec<u8>> {
        let address = u32::from_le_bytes(request[4..8].try_into().unwrap());
        let value = match address {
            0x010c => 2,
            0x1080 => 0x82,
            _ => 0xee,
        };
        vec![vec![8, 2], padded(&[8, 1, 0, 0, 0, value], 32)]
    }

    #[test]
    fn the_rate_belongs_to_the_active_profile() {
        let mut mouse = fake(32, answer);
        let all = mouse::RATES.map(|(rate, _)| rate).to_vec();
        assert_eq!(rapoo::read(&mut mouse, 0x1422), Ok(Rate::Stored(4000, all)));
        mouse.sent.clear();
        rapoo::write(&mut mouse, 0x1422, 1000).unwrap();
        assert_eq!(
            mouse.sent,
            [
                vec![6, 0xa5, 0xa4, 1, 0x0c, 1, 0, 0],
                vec![6, 0xa5, 0xa5, 1, 0x80, 0x10, 0, 0, 1],
            ]
        );
    }

    #[test]
    fn the_max_is_only_read() {
        let mut mouse = fake(32, answer);
        assert_eq!(rapoo::read(&mut mouse, 0x1423), Ok(Rate::Shown(4000)));
        mouse.sent.clear();
        let refused = rapoo::write(&mut mouse, 0x1423, 1000);
        assert_eq!(refused, Err(Error::Unavailable));
        assert!(mouse.sent.is_empty());
    }
}

mod m719 {
    use super::*;

    const RADIO: u16 = 0xfa7e;

    fn reply(op: u8, data: &[u8]) -> Vec<u8> {
        let mut reply = padded(&[9, op, 0, 0, 0, data.len() as u8], 17);
        reply[6..6 + data.len()].copy_from_slice(data);
        let sum = reply.iter().copied().fold(0u8, u8::wrapping_add);
        reply[16] = 0x55u8.wrapping_sub(sum);
        reply
    }

    fn answer(request: &[u8]) -> Vec<Vec<u8>> {
        vec![match request[1] {
            1 => reply(1, &[0x46, 0x91, 0x07, 0x57]),
            3 => reply(3, &[1]),
            8 => reply(8, &[2, 0x53]),
            op => reply(op, &request[6..8]),
        }]
    }

    #[test]
    fn a_write_is_framed_by_programming_mode() {
        let mut mouse = fake(17, answer);
        let stored = Rate::Stored(500, UP_TO_1000.to_vec());
        assert_eq!(redragon::read(&mut mouse, RADIO), Ok(stored));
        mouse.sent.clear();
        redragon::write(&mut mouse, RADIO, 1000).unwrap();
        let sent: Vec<_> = mouse
            .sent
            .iter()
            .map(|report| (report[1], report[6], report[7]))
            .collect();
        assert_eq!(
            sent,
            [
                (3, 0, 0),
                (1, 0x17, 0x2a),
                (2, 1, 0),
                (7, 1, 0x54),
                (2, 0, 0)
            ]
        );
    }

    #[test]
    fn another_brand_is_recognised_before_programming() {
        let mut mouse = fake(17, |request| match request[1] {
            1 => vec![reply(1, &[1, 2, 3, 4])],
            _ => answer(request),
        });
        let refused = redragon::write(&mut mouse, RADIO, 1000);
        assert_eq!(refused, Err(Error::OtherModel));
        assert!(mouse.sent.iter().all(|report| matches!(report[1], 1 | 3)));
    }

    #[test]
    fn programming_mode_is_closed_after_a_failed_write() {
        let mut mouse = fake(17, |request| match request[1] {
            7 => Vec::new(),
            _ => answer(request),
        });
        assert!(redragon::write(&mut mouse, RADIO, 1000).is_err());
        assert_eq!(mouse.sent.last().unwrap()[1..7], [2, 0, 0, 0, 1, 0]);
    }

    #[test]
    fn a_damaged_pair_and_an_untested_model_are_not_written() {
        let mut mouse = fake(17, |request| match request[1] {
            8 => vec![reply(8, &[2, 2])],
            _ => answer(request),
        });
        let damaged = redragon::read(&mut mouse, RADIO);
        assert_eq!(damaged, Err(Error::UnexpectedReply));
        let mut mouse = fake(17, answer);
        assert_eq!(redragon::read(&mut mouse, 0xfa08), Ok(Rate::Shown(500)));
        mouse.sent.clear();
        let refused = redragon::write(&mut mouse, 0xfa08, 1000);
        assert_eq!(refused, Err(Error::Unavailable));
        assert!(mouse.sent.is_empty());
    }
}

mod m690 {
    use super::*;

    /// Pamięta oba bloki tak jak mysz: zapis zmienia późniejszy odczyt.
    struct Memory {
        settings: Vec<u8>,
        buttons: Vec<u8>,
        linked: u8,
    }

    impl Memory {
        fn new() -> Self {
            let mut settings: Vec<u8> = (0..154).map(|byte| byte as u8 | 0x40).collect();
            settings[..4].copy_from_slice(&[8, 0x21, 0, 0]);
            settings[9..11].copy_from_slice(&[0x13, 0x74]);
            settings[152] = 0xa5;
            let mut buttons: Vec<u8> = (100..188).collect();
            buttons[..4].copy_from_slice(&[8, 0x22, 0, 0]);
            Self {
                settings,
                buttons,
                linked: 1,
            }
        }

        fn answer(&mut self, request: &[u8]) -> Vec<Vec<u8>> {
            match (request[0], request[1]) {
                (5, 0x21) => vec![padded(&self.settings, 520)],
                (5, 0x22) => vec![padded(&self.buttons, 520)],
                (5, op) => vec![padded(&[5, op, self.linked], 8)],
                (8, 0x21) => {
                    self.settings[4..].copy_from_slice(&request[4..154]);
                    Vec::new()
                }
                _ => {
                    self.buttons[4..].copy_from_slice(&request[4..88]);
                    Vec::new()
                }
            }
        }
    }

    #[test]
    fn only_the_rate_changes_in_the_whole_block() {
        let mut memory = Memory::new();
        let (settings, buttons) = (memory.settings.clone(), memory.buttons.clone());
        let mut mouse = fake(520, |request| memory.answer(request));
        let stored = Rate::Stored(1000, UP_TO_1000.to_vec());
        assert_eq!(mirage::read(&mut mouse, true), Ok(stored));
        mirage::write(&mut mouse, true, 250).unwrap();
        let writes: Vec<_> = mouse.sent.iter().filter(|report| report[0] == 8).collect();
        assert_eq!(writes.len(), 2);
        // Długości bloków z nagrania programu producenta.
        assert_eq!((writes[0][3], writes[1][3]), (146, 80));
        assert_eq!(writes[1][88], 0xa5);
        let mut wanted = settings;
        wanted[10] = 0x72;
        assert_eq!(memory.settings, wanted);
        assert_eq!(memory.buttons, buttons);
    }

    #[test]
    fn a_sleeping_mouse_and_empty_buttons_stop_the_write() {
        for (is_linked, error) in [(false, Error::Asleep), (true, Error::UnexpectedReply)] {
            let mut memory = Memory::new();
            memory.linked = is_linked.into();
            memory.buttons[8..].fill(0);
            let mut mouse = fake(520, |request| memory.answer(request));
            assert_eq!(mirage::write(&mut mouse, true, 250), Err(error));
            assert!(mouse.sent.iter().all(|report| report[0] == 5));
        }
    }
}

mod m6 {
    use super::*;

    const RADIO: u16 = 0xd029;

    /// Trzy prędkości na liście. Kabel ma drugą, odbiornik trzecią.
    fn answer(separate: bool) -> impl FnMut(&[u8]) -> Vec<Vec<u8>> {
        move |request| match (request[0], request[1]) {
            (0xb3, 6) => {
                let mut reply = padded(&[0xb4, 6], 64);
                let status = &mut reply[1..];
                status[2] = 0x10;
                status[3] = 0x20;
                status[43..49].copy_from_slice(&[0, 1, 2, 9, 9, 9]);
                status[49] = 3;
                vec![reply]
            }
            (0xb5, 2) => {
                let mut reply = padded(&[0xb6, 2], 21);
                reply[2] = 6;
                reply[14] = if separate { 2 } else { 0 };
                vec![reply]
            }
            (0xb5, 0x41) => vec![padded(&[0xb6, 0xe4, 0, 0x41], 21)],
            other => panic!("nieznane pytanie {other:x?}"),
        }
    }

    #[test]
    fn each_link_has_its_own_level_on_a_shared_list() {
        let offered = vec![125, 500, 1000];
        for (pid, hertz) in [(0xd060, 500), (RADIO, 1000)] {
            let mut mouse = fake(21, answer(false));
            let stored = Rate::Stored(hertz, offered.clone());
            assert_eq!(keychron::read(&mut mouse, pid), Ok(stored));
        }
        let mut mouse = fake(21, answer(false));
        keychron::write(&mut mouse, RADIO, 500).unwrap();
        let sent = mouse.sent.last().unwrap();
        assert_eq!(sent[..11], [0xb5, 0x41, 1, 1, 0, 1, 2, 0, 0, 0, 3]);
    }

    #[test]
    fn separate_lists_and_untested_models_are_not_written() {
        let mut mouse = fake(21, answer(true));
        let refused = keychron::write(&mut mouse, RADIO, 500);
        assert_eq!(refused, Err(Error::Unavailable));
        assert!(mouse.starts(2).iter().all(|start| start[1] != 0x41));
        let mut mouse = fake(21, answer(false));
        assert_eq!(keychron::read(&mut mouse, 0xd049), Ok(Rate::Shown(500)));
        mouse.sent.clear();
        assert!(keychron::write(&mut mouse, 0xd049, 500).is_err());
        assert!(mouse.sent.is_empty());
    }

    #[test]
    fn a_level_beyond_the_list_is_not_a_rate() {
        let mut status = [0; 61];
        status[49] = 3;
        status[2] = 0x30;
        assert_eq!(keychron::gears(&status, false), Err(Error::UnexpectedReply));
        status[2] = 0;
        status[43] = 6;
        assert_eq!(keychron::gears(&status, false), Err(Error::UnexpectedReply));
    }
}

#[test]
fn the_m5_reply_needs_a_correct_checksum() {
    let reply = |is_valid: bool| {
        move |_: &[u8]| {
            let mut reply = padded(&[0x44, 0, 0x83, 3], 64);
            reply[8] = 5;
            let sum = reply.iter().copied().fold(0u8, u8::wrapping_add);
            reply[63] = 0xa1u8.wrapping_sub(sum).wrapping_add(!is_valid as u8);
            vec![reply]
        }
    };
    assert_eq!(m5(&mut fake(64, reply(true))), Ok(Rate::Shown(4000)));
    assert_eq!(m5(&mut fake(64, reply(false))), Err(Error::Asleep));
}

#[test]
fn a_shown_rate_is_a_line_and_not_a_control() {
    let family = Polling::new(Status::M5);
    let now = family.describe(sheet(None), Rate::Shown(2000));
    assert!(now.is_empty());
    assert_eq!(now.details.last().unwrap().1, "2000 Hz");
}
