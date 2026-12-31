//! Nagrane odpowiedzi z dokumentacji i testów projektów wymienionych
//! w docs/review-aim.md. Pytanie musi się zgadzać co do bajtu.

use super::*;

/// Słuchawki w pamięci. Każdy niespodziewany raport kończy test.
#[derive(Default)]
struct Fake {
    /// Początek jedynego dozwolonego pytania. Resztę wypełniają zera.
    request: Vec<u8>,
    length: usize,
    by_feature: bool,
    replies: Vec<Vec<u8>>,
    features: Vec<(u8, u8)>,
    fetched: Vec<Vec<u8>>,
    sent: usize,
}

impl Fake {
    fn new(request: &[u8], length: usize, replies: &[&[u8]]) -> Self {
        Self {
            request: request.to_vec(),
            length,
            replies: replies.iter().map(|reply| padded(length, reply)).collect(),
            ..Self::default()
        }
    }

    fn check(&mut self, report: &[u8]) -> Result<(), Error> {
        assert_eq!(report, padded(self.length, &self.request));
        self.sent += 1;
        Ok(())
    }
}

impl Port for Fake {
    fn send_feature(&mut self, report: &[u8]) -> Result<(), Error> {
        assert!(self.by_feature);
        self.check(report)
    }
    fn feature(&mut self, id: u8, _: usize) -> Result<Vec<u8>, Error> {
        let found = self.features.iter().find(|(number, _)| *number == id);
        found
            .map(|&(id, value)| vec![id, value])
            .ok_or(Error::Unavailable)
    }
    fn send_output(&mut self, report: &[u8]) -> Result<(), Error> {
        assert!(!self.by_feature);
        self.check(report)
    }
    fn input(&mut self, id: u8, _: Duration) -> Result<Option<Vec<u8>>, Error> {
        if self.replies.is_empty() {
            return Ok(None);
        }
        let reply = self.replies.remove(0);
        assert_eq!(reply[0], id);
        Ok(Some(reply))
    }
    fn fetch_input(&mut self, id: u8, length: usize) -> Result<Vec<u8>, Error> {
        assert_eq!((id, length), (7, race::LENGTH));
        Ok(match self.fetched.is_empty() {
            true => padded(length, &[7]),
            false => padded(length, &self.fetched.remove(0)),
        })
    }
    fn pause(&mut self, _: Duration) {}
}

fn battery(percent: u8, charging: Option<bool>) -> Result<Battery, Error> {
    Ok(Battery { percent, charging })
}

const CMEDIA: &[u8] = &[0x55, 0x65, 1];

fn media(kind: Media, reply: &[u8]) -> Result<Battery, Error> {
    Headset::Media(kind).ask(&mut Fake::new(CMEDIA, 64, &[reply]))
}

#[test]
fn a_panel_shows_the_battery_and_nothing_to_change() {
    let mut port = Fake::new(CMEDIA, 64, &[&[0x55, 0x65, 0x50, 2]]);
    let settings = Headset::Media(Media::Usual).read(&mut port).unwrap();
    assert_eq!(settings.battery_percent, Some(80));
    assert_eq!(settings.charging, Some(false));
    assert_eq!(port.sent, 1);
}

#[test]
fn airoha_headsets_report_the_level_without_charging() {
    // Audeze Maxwell 2, 51%.
    let reply = [
        7, 0x10, 0x80, 5, 0x5b, 3, 0, 0xd6, 0x0c, 0, 5, 0x5d, 5, 0, 0xd6, 0x0c, 0, 0, 0x33,
    ];
    let asked = |level| {
        let mut port = Fake::new(
            &[6, 7, 0x80, 5, 0x5a, 3, 0, 0xd6, 0x0c, 0],
            race::LENGTH,
            &[],
        );
        let mut reply = reply.to_vec();
        reply[18] = level;
        port.fetched = vec![vec![7], vec![7], reply];
        Headset::Race.ask(&mut port)
    };
    assert_eq!(asked(0x33), battery(51, None));
    // Tuż po włączeniu słuchawki podają zero.
    assert_eq!(asked(0), Err(Error::Asleep));
}

#[test]
fn alienware_aw920h_replies_are_checked_and_old_ones_dropped() {
    let captured = [7, 0xc0, 0x0a, 9, 0, 1, 0x5f, 0, 0, 0x1c, 0x10, 0x5f, 2, 6];
    let asked = |fetched: &[&[u8]]| {
        let mut port = Fake::new(&[6, 0xc0, 0x0a], race::LENGTH, &[]);
        port.fetched = fetched.iter().map(|report| report.to_vec()).collect();
        (Headset::Aw920h.ask(&mut port), port.sent)
    };
    let empty: &[u8] = &[7, 0, 0x80];
    assert_eq!(
        asked(&[empty, empty, &captured]).0,
        battery(95, Some(false))
    );
    // Stara odpowiedź nie znika, więc nie wiadomo, czy jest aktualna.
    assert_eq!(asked(&[&captured[..]; 60]), (Err(Error::Asleep), 3));

    let edited = |changes: &[(usize, u8)]| {
        let mut reply = captured;
        for &(at, value) in changes {
            reply[at] = value;
        }
        reply[13] = reply[3..13].iter().fold(0, |x, b| x ^ b);
        aw920h_answer(&reply)
    };
    assert_eq!(edited(&[(5, 0)]), Some(Err(Error::Asleep)));
    assert_eq!(edited(&[(7, 1)]), Some(battery(95, Some(true))));
    assert_eq!(edited(&[(8, 1), (11, 4)]), Some(battery(4, Some(false))));
    let mut damaged = captured;
    damaged[6] = 0x5e;
    assert_eq!(aw920h_answer(&damaged), None);
}

#[test]
fn c_media_replies_say_the_level_and_the_state() {
    use Media::*;
    // FIFINE HT6 (80%), ATK N9 V2 Ultimate (100%), MCHOSE V9 Turbo (50%).
    let ht6 = [0x55, 0x65, 0x50, 2, 2, 0, 0, 0xff];
    let n9 = [0x55, 0x65, 0x64, 2, 2, 0, 0, 4, 0, 0, 0, 0, 1, 2, 1];
    assert_eq!(media(Usual, &ht6), battery(80, Some(false)));
    assert_eq!(media(Usual, &n9), battery(100, Some(false)));
    assert_eq!(
        media(Usual, &[0x55, 0x65, 0x32, 2]),
        battery(50, Some(false))
    );
    assert_eq!(
        media(Usual, &[0x55, 0x65, 0x32, 3]),
        battery(50, Some(true))
    );
    assert_eq!(
        media(Usual, &[0x55, 0x65, 0x64, 4]),
        battery(100, Some(false))
    );
    // Uśpione słuchawki za odbiornikiem V9 Turbo i A700.
    assert_eq!(media(Usual, &[0x55, 0x65, 0, 0x1a]), Err(Error::Asleep));
    assert_eq!(
        media(Usual, &[0x55, 0x65, 0x65, 2]),
        Err(Error::UnexpectedReply)
    );
    // Stan, którego nikt nie opisał, i inny raport nie są odpowiedzią.
    assert_eq!(media(Usual, &[0x55, 0x65, 0x32, 0]), Err(Error::Asleep));
    assert_eq!(media(Usual, &[0x55, 0x0a, 0x32, 2]), Err(Error::Asleep));
}

#[test]
fn the_v9_pro_and_the_omnisound_do_not_claim_to_know_about_charging() {
    use Media::*;
    // MCHOSE V9 Pro przy 40%.
    assert_eq!(
        media(UnclearState, &[0x55, 0x65, 0x28, 0]),
        battery(40, None)
    );
    assert_eq!(
        media(UnclearState, &[0x55, 0x65, 0x28, 3]),
        battery(40, Some(true))
    );
    assert_eq!(media(UnclearState, &[0x55, 0x65, 0, 0]), Err(Error::Asleep));
    assert_eq!(media(LevelOnly, &[0x55, 0x65, 0x28]), battery(40, None));
    assert_eq!(media(LevelOnly, &[0x55, 0x65]), Err(Error::Asleep));
}

#[test]
fn newer_mchose_headsets_answer_or_report_by_themselves() {
    let request = [0x55, 0xaa, 1, 0, 1, 0, 1, 0x0b];
    let asked = |reply: &[u8]| Headset::Mc.ask(&mut Fake::new(&request, 64, &[reply]));
    let reply = [0x55, 0xaa, 1, 0, 3, 0, 1, 0x0b, 1, 0xc3];
    let notice = [0x55, 0xaa, 1, 1, 3, 0, 4, 0x22, 1, 0x40, 0x65];
    assert_eq!(asked(&reply), battery(67, Some(true)));
    assert_eq!(asked(&notice), battery(64, Some(false)));
    // MCHOSE R9: 75%, a po uśpieniu zero w miejscu włączenia.
    let r9 = [0x55, 0xaa, 1, 0, 3, 0, 1, 0x0b, 1, 0x4b];
    assert_eq!(asked(&r9), battery(75, Some(false)));
    let asleep = [0x55, 0xaa, 1, 0, 3, 0, 4, 0x22, 0, 0xff];
    assert_eq!(asked(&asleep), Err(Error::Asleep));
    let mut damaged = notice;
    damaged[10] = 0x66;
    assert_eq!(mc_answer(&padded(64, &damaged)), None);
}

#[test]
fn jbl_quantum_shows_only_levels_both_sources_agree_on() {
    let request = [0x88, 0, 0xdd, 1, 0, 1, 0, 2, 0, 0x0d, 0];
    let asked = |status, value| {
        let reply = [
            0x86, 0, 0xdd, 1, 0, 1, 0, 5, 0, 0, status, 0x0d, 0, 1, 0, value,
        ];
        let mut port = Fake::new(&request, 64, &[&reply]);
        port.by_feature = true;
        Headset::Quantum.ask(&mut port)
    };
    assert_eq!(asked(0, 85), battery(85, Some(false)));
    assert_eq!(asked(0, 0x80 | 40), battery(40, Some(true)));
    for unclear in [0, 1, 6, 0x86, 0x7f] {
        assert_eq!(asked(0, unclear), Err(Error::UnexpectedReply), "{unclear}");
    }
    assert_eq!(asked(0x80, 85), Err(Error::Asleep));
}

#[test]
fn older_jbl_quantum_levels_count_only_while_the_headset_is_linked() {
    let asked = |features: &[(u8, u8)]| {
        let mut port = Fake {
            features: features.to_vec(),
            ..Fake::default()
        };
        Headset::QuantumStored(Stored::Vendor).ask(&mut port)
    };
    // JBL Quantum 610, 90%.
    assert_eq!(asked(&[(0x68, 1), (0x49, 0x5a)]), battery(90, None));
    assert_eq!(asked(&[(0x68, 0), (0x49, 0x5a)]), Err(Error::Asleep));
    assert_eq!(asked(&[(0x68, 1), (0x49, 0)]), Err(Error::Asleep));
    assert_eq!(
        asked(&[(0x68, 1), (0x49, 0xff)]),
        Err(Error::UnexpectedReply)
    );
}

#[test]
fn jabra_replies_need_our_number_and_the_right_sender() {
    let turn = JABRA_TURN;
    let asked = |address: Address, reply: &[u8]| {
        let request = [5, address as u8, 0, turn, 0x46, 0x12, 2];
        let mut port = Fake::new(&request, 64, &[reply]);
        Headset::Jabra(address, Usage::First).ask(&mut port)
    };
    // Link 380 (60%), Evolve2 65 Flex na kablu (95%).
    let dongle = [5, 0, 4, turn, 0xca, 0x12, 2, 0, 0x3c, 0x0e, 0x10];
    let cable = [5, 0, 8, turn, 0xc8, 0x12, 2, 0x41, 0x5f];
    assert_eq!(
        asked(Address::BehindDongle, &dongle),
        battery(60, Some(false))
    );
    assert_eq!(asked(Address::OnUsb, &cable), battery(95, Some(true)));
    // Odmowa, gdy słuchawki są wyłączone. Bywa podpisana przez sam odbiornik.
    for from in [4, 1] {
        let refusal = [5, 0, from, turn, 0xc6, 0xfe, 0xf3];
        assert_eq!(asked(Address::BehindDongle, &refusal), Err(Error::Asleep));
    }
    let answer = |reply: &[u8]| jabra_answer(Address::BehindDongle, &padded(64, reply));
    assert_eq!(answer(&cable), None);
    assert_eq!(answer(&[5, 0, 4, turn + 1, 0xc8, 0x12, 2, 0, 60]), None);
    assert_eq!(answer(&[5, 0, 4, turn, 0x08, 0x12, 2, 0, 60]), None);
    let short = [5, 0, 4, turn, 0xc7, 0x12, 2, 1];
    assert_eq!(answer(&short), Some(Err(Error::UnexpectedReply)));
}

#[test]
fn epos_frames_match_the_captured_ones() {
    let request = [
        1, 0xeb, 0xfe, 1, 0, 4, 0, 1, 0, 4, 0, 0xa5, 0, 0x12, 0, 3, 0,
    ];
    let captured = [
        1, 0xeb, 0xfe, 1, 0, 4, 0, 0, 0, 6, 0, 0x5f, 0, 0x12, 0, 3, 0, 0x28, 0,
    ];
    let mut port = Fake::new(&request, 107, &[&[1, 0xeb], &captured]);
    assert_eq!(Headset::Epos(Epos::OnUsb).ask(&mut port), battery(40, None));

    let mut through_dongle = request;
    through_dongle[7] = 5;
    let mut reply = captured;
    reply[7] = 4;
    let asked = |reply: &[u8]| {
        let mut port = Fake::new(&through_dongle, 107, &[reply]);
        Headset::Epos(Epos::BehindDongle).ask(&mut port)
    };
    assert_eq!(asked(&reply), battery(40, None));
    // Pytanie wraca z odbiornika bez odpowiedzi.
    assert_eq!(asked(&request), Err(Error::Asleep));
    let mut damaged = captured;
    damaged[17] ^= 1;
    assert_eq!(epos_answer(Epos::OnUsb, &padded(107, &damaged)), None);
}

#[test]
fn fractal_scape_says_whether_it_is_linked_and_on_its_cable() {
    let asked = |radio, linked, cable| {
        let mut reply = [0; 24];
        reply[..3].copy_from_slice(&[2, 0xf1, 0x21]);
        (reply[15], reply[19], reply[23]) = (73, linked, cable);
        let mut port = Fake::new(&[2, 0xf1, 0x21], 4, &[]);
        port.replies = vec![reply.to_vec()];
        Headset::Scape(radio).ask(&mut port)
    };
    assert_eq!(asked(true, 1, 0), battery(73, Some(false)));
    assert_eq!(asked(true, 0, 0), Err(Error::Asleep));
    assert_eq!(asked(false, 0, 1), battery(73, Some(true)));
}

#[test]
fn moondrop_and_lenovo_replies_are_read() {
    let asked = |linked| {
        let reply = [0x4b, 0x80, 0x27, 6, 0, 0, 0, 0, linked, 0x32];
        Headset::Moondrop.ask(&mut Fake::new(&[0x4b, 0x80, 0x27], 64, &[&reply]))
    };
    assert_eq!(asked(1), battery(50, None));
    assert_eq!(asked(0), Err(Error::Asleep));

    let asked = |error| {
        let reply = [0x27, 1, error, 0, 0, 0, 0, 80];
        let mut port = Fake::new(&[0x24, 1], 61, &[&reply]);
        port.by_feature = true;
        Headset::Voip.ask(&mut port)
    };
    assert_eq!(asked(0), battery(80, None));
    assert_eq!(asked(1), Err(Error::Asleep));
}

/// Nagrania mają numery innych pytań. Zamieniamy je na nasz razem z sumą.
fn renumbered(captured: &[u8]) -> Vec<u8> {
    let mut reply = captured.to_vec();
    let (last, body) = reply.split_last_mut().unwrap();
    assert_eq!(*last, sum(&body[5..]));
    body[11..13].copy_from_slice(&INZONE_TURN);
    *last = sum(&body[5..]);
    reply
}

#[test]
fn inzone_replies_have_a_number_and_a_sum() {
    let mut request = vec![2, 0x0c, 1, 0, 0xfc, 8, 0x96, 0xc3, 0x41, 4, 1, 0x0d, 0x40];
    request.push(sum(&request[6..]));
    let asked =
        |headset: Headset, reply: &[u8]| headset.ask(&mut Fake::new(&request, 64, &[reply]));
    let h5 = [
        2, 0x0e, 4, 0xff, 0x0b, 0, 0x96, 0xc3, 0x14, 4, 0x10, 2, 1, 0, 0x32, 0xb6,
    ];
    let buds = [
        2, 0x12, 4, 0xff, 0x0f, 0, 0x96, 0xc3, 0x14, 4, 0x10, 1, 0, 0, 0x63, 0, 0x63, 0xff, 0x60,
        0xa7,
    ];
    assert_eq!(
        asked(Headset::Inzone, &renumbered(&h5)),
        battery(50, Some(false))
    );
    assert_eq!(
        asked(Headset::InzoneBuds, &renumbered(&buds)),
        battery(99, None)
    );
    // Cudzy numer, choć z dobrą sumą, nie jest odpowiedzią na nasze pytanie.
    assert_eq!(asked(Headset::Inzone, &h5), Err(Error::Asleep));

    let edited = |at: usize, value: u8| {
        let mut reply = renumbered(&buds);
        reply[at] = value;
        let end = reply.len() - 1;
        reply[end] = sum(&reply[5..end]);
        reply
    };
    assert_eq!(
        asked(Headset::InzoneBuds, &edited(16, 40)),
        battery(40, None)
    );
    // Jedna słuchawka w etui.
    assert_eq!(
        asked(Headset::InzoneBuds, &edited(16, 0xff)),
        battery(99, None)
    );
}
