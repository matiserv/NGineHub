//! Nagrane odpowiedzi z dokumentacji i testów projektów wymienionych
//! w docs/review-aim.md. Pytanie musi się zgadzać co do bajtu.

use super::*;

/// Mysz w pamięci. Na każde pytanie ma kolejną odpowiedź z listy.
struct Fake {
    questions: Vec<Vec<u8>>,
    replies: Vec<Vec<u8>>,
    asked: usize,
    by_feature: bool,
}

impl Fake {
    fn new(by_feature: bool, questions: &[&[u8]], replies: &[&[u8]]) -> Self {
        let owned = |list: &[&[u8]]| list.iter().map(|report| report.to_vec()).collect();
        Self {
            questions: owned(questions),
            replies: owned(replies),
            asked: 0,
            by_feature,
        }
    }

    /// Dozwolony jest tylko raport z listy, dopełniony zerami.
    fn check(&mut self, report: &[u8]) -> Result<(), Error> {
        let allowed = self.questions.iter().any(|question| {
            report.starts_with(question) && report[question.len()..].iter().all(|&b| b == 0)
        });
        assert!(allowed, "{report:02x?}");
        self.asked += 1;
        Ok(())
    }

    fn next(&mut self) -> Option<Vec<u8>> {
        (!self.replies.is_empty()).then(|| self.replies.remove(0))
    }
}

impl Port for Fake {
    fn send_feature(&mut self, report: &[u8]) -> Result<(), Error> {
        assert!(self.by_feature);
        self.check(report)
    }
    fn feature(&mut self, _: u8, length: usize) -> Result<Vec<u8>, Error> {
        let mut reply = self.next().unwrap_or_default();
        reply.resize(length, 0);
        Ok(reply)
    }
    fn send_output(&mut self, report: &[u8]) -> Result<(), Error> {
        assert!(!self.by_feature);
        self.check(report)
    }
    fn input(&mut self, id: u8, _: Duration) -> Result<Option<Vec<u8>>, Error> {
        let reply = self.next();
        assert!(id == 0 || reply.as_ref().is_none_or(|reply| reply[0] == id));
        Ok(reply.map(|mut reply| {
            reply.resize(reply.len().max(64), 0);
            reply
        }))
    }
    fn pause(&mut self, _: Duration) {}
}

fn battery(percent: u8, charging: Option<bool>) -> Result<(u8, Option<bool>), Error> {
    Ok((percent, charging))
}

fn ask(mouse: MouseBattery, port: &mut Fake) -> Result<(u8, Option<bool>), Error> {
    let settings = mouse.read(port)?;
    let percent = settings.battery_percent.ok_or(Error::Unavailable)?;
    Ok((percent, settings.charging))
}

/// Odpowiedź MCHOSE podana przed odwróceniem bajtów.
fn mchose_reply(id: u8, data: &[u8]) -> Vec<u8> {
    let mut reply = vec![0xff; if id == 0x11 { 21 } else { 65 }];
    reply[..2].copy_from_slice(&[id, 0xf9]);
    for (to, from) in reply[2..].iter_mut().zip(data) {
        *to = !from;
    }
    reply
}

#[test]
fn mchose_replies_are_inverted_and_name_the_mouse() {
    let short = [&[0x11, 0xf9][..], &[0xff; 19]].concat();
    let long = [&[0x12, 0xf9][..], &[0xff; 63]].concat();
    let questions: &[&[u8]] = &[&short, &long];
    // M7 Ultra za odbiornikiem 5253:1020, 100%. Pusta odpowiedź to samo pytanie.
    let m7 = mchose_reply(0x11, &[0x53, 0x52, 0x31, 0, 2, 5, 7, 0, 9, 0x64, 0, 0x64]);
    let mut port = Fake::new(true, questions, &[&short, &m7, &short, &m7]);
    let settings = MouseBattery::Mchose.read(&mut port).unwrap();
    assert_eq!(settings.battery_percent, Some(100));
    assert_eq!(settings.charging, Some(false));
    assert_eq!(settings.own_name, Some("MCHOSE M7 Ultra"));
    assert_eq!(port.asked, 4);

    // A5 Ultra odpowiada dopiero na długim raporcie, 60%.
    let mut a5 = vec![
        0x12, 0xf9, 0x25, 0xf4, 0x9d, 0xb8, 0xff, 0xfd, 0xf5, 0xfc, 0xf6, 0xc3, 0xff, 0xc0,
    ];
    a5.resize(65, 0xff);
    let replies: Vec<&[u8]> = vec![&short, &short, &short, &short, &a5, &a5];
    let mut port = Fake::new(true, questions, &replies);
    let settings = MouseBattery::Mchose.read(&mut port).unwrap();
    assert_eq!(settings.battery_percent, Some(60));
    assert_eq!(settings.identity, Identity::Unknown);

    // Śpiąca mysz i obcy producent.
    let mut port = Fake::new(true, questions, &[]);
    assert_eq!(ask(MouseBattery::Mchose, &mut port), Err(Error::Asleep));
    let stranger = mchose_reply(0x11, &[0x34, 0x12, 0x31, 0, 2, 5, 7, 0, 9, 0x64, 0]);
    let mut port = Fake::new(true, questions, &[stranger.as_slice(); 4]);
    assert_eq!(ask(MouseBattery::Mchose, &mut port), Err(Error::OtherModel));
}

#[test]
fn newer_mchose_replies_need_their_sum() {
    let request: &[u8] = &[0x4d, 1, 1, 0, 0, 9, 0, 0, 8];
    let reply = |data: &[u8]| {
        let mut reply = vec![0x4d, 1, 1, data.len() as u8, 0, 9, 0, 0];
        reply.extend(data);
        reply.push(xor(&reply[2..]));
        reply
    };
    let asked = |replies: &[&[u8]]| {
        let mut port = Fake::new(false, &[request], replies);
        (ask(MouseBattery::MchoseInfo, &mut port), port.asked)
    };
    // A7 V3 Ultra+ za odbiornikiem 3837:1018: 85%, ładuje się.
    let captured = [
        0x37, 0x38, 0x26, 0x40, 4, 0, 0, 0, 0, 0x10, 2, 1, 0x55, 0, 8, 0xe4,
    ];
    assert_eq!(asked(&[&reply(&captured)]), (battery(85, Some(true)), 1));
    let away: &[u8] = &[0x4d, 1, 1, 1, 0, 9, 0, 0, 0xff, 0];
    assert_eq!(asked(&[away, away]), (Err(Error::Asleep), 2));
    assert_eq!(asked(&[away, &reply(&captured)]).0, battery(85, Some(true)));
    let mut unlinked = captured;
    unlinked[10] = 0;
    assert_eq!(asked(&[&reply(&unlinked)]).0, Err(Error::Asleep));
    let mut damaged = reply(&captured);
    damaged[20] = 0x54;
    assert_eq!(mchose_info_answer(&damaged), None);
    assert_eq!(
        mchose_info_answer(&[0x4d, 1, 1, 0x0e, 0, 9, 0, 0, 0x37]),
        None
    );
}

/// Odpowiedź platformy AJ179 z dobrą sumą.
fn info_reply(command: u8, model: &[u8; 4], power: u8, percent: u8, linked: u8) -> Vec<u8> {
    let mut reply = vec![0; 32];
    reply[..4].copy_from_slice(&[command, 0, 1, 0x0b]);
    reply[4..8].copy_from_slice(model);
    reply[10..12].copy_from_slice(&[0x95, 1]);
    (reply[12], reply[13], reply[14]) = (power, percent, linked);
    reply[31] = sum(&reply[4..31]);
    reply
}

#[test]
fn an_aj179_receiver_keeps_the_level_of_a_sleeping_mouse_to_itself() {
    let asked = |radio, reply: &[u8]| {
        let mut port = Fake::new(false, &[&[0, 0x10]], &[reply]);
        MouseBattery::Aj179 { radio }.read(&mut port)
    };
    let awake = info_reply(0x10, b"M179", 0, 81, 1);
    // Dokładnie tyle, ile w nagraniu.
    assert_eq!(awake[31], 0xd6);
    let settings = asked(true, &awake).unwrap();
    assert_eq!(settings.battery_percent, Some(81));
    assert_eq!(settings.own_name, Some("AJAZZ AJ179 V2"));
    let asleep = info_reply(0x10, b"M179", 0, 82, 0);
    assert_eq!(asleep[31], 0xd6);
    assert_eq!(asked(true, &asleep), Err(Error::Asleep));
    // Kabel nie używa tego bajtu.
    assert_eq!(asked(false, &asleep).unwrap().battery_percent, Some(82));
    // Inphic na tym samym odbiorniku.
    let other = asked(true, &info_reply(0x10, b"M910", 0, 55, 1)).unwrap();
    assert_eq!(other.identity, Identity::Unknown);
    let mut damaged = awake;
    damaged[13] = 80;
    assert_eq!(asked(true, &damaged), Err(Error::Asleep));
}

#[test]
fn a_charging_sc580_has_no_level() {
    let asked = |power| {
        let reply = info_reply(0x30, b"M137", power, 94, 1);
        let mut port = Fake::new(false, &[&[0, 0x30, 0, 1]], &[&reply]);
        MouseBattery::Sc580.read(&mut port).unwrap()
    };
    // Nagranie: 94% na baterii.
    assert_eq!(info_reply(0x30, b"M137", 0, 94, 1)[31], {
        let captured = [0x4d, 0x31, 0x33, 0x37, 0, 0, 0x95, 1, 0, 0x5e, 1];
        sum(&captured)
    });
    assert_eq!(asked(0).battery_percent, Some(94));
    let charging = asked(1);
    assert_eq!(
        (charging.battery_percent, charging.charging),
        (None, Some(true))
    );
    assert_eq!(asked(2).charging, Some(false));
}

#[test]
fn bit_mouse_requests_and_replies_match_the_captured_ones() {
    // Odbiornik NearLink 373B:1216, 90%. Dalsze bajty zostały po innej odpowiedzi.
    let request = [8, 0x7d, 0x72, 2, 0, 1, 7, 1];
    assert_eq!(bit_mouse_request(true, 7)[..8], request);
    let level: &[u8] = &[8, 0x72, 0, 5, 0, 7, 1, 0x5a, 0xbc, 0x10];
    let charging: &[u8] = &[8, 0x72, 0, 5, 0, 15, 1, 1];
    let questions: &[&[u8]] = &[&request, &[8, 0x85, 0x72, 2, 0, 1, 15, 1]];
    let near = MouseBattery::BitMouse {
        radio: true,
        zero: false,
    };
    let mut port = Fake::new(false, questions, &[level, charging]);
    assert_eq!(ask(near, &mut port), battery(90, Some(true)));
    let mut port = Fake::new(false, questions, &[level]);
    assert_eq!(ask(near, &mut port), battery(90, None));
    let mut port = Fake::new(false, questions, &[]);
    assert_eq!(ask(near, &mut port), Err(Error::Asleep));

    let answer =
        |zero, state, length| bit_mouse_answer(7, zero, &[8, 0x72, state, 5, 0, 7, length, 60]);
    assert_eq!(answer(false, 1, 1), Some(Ok(60)));
    assert_eq!(answer(true, 1, 1), Some(Err(Error::Asleep)));
    assert_eq!(answer(true, 0, 2), Some(Err(Error::Asleep)));
    assert_eq!(answer(false, 0xff, 1), Some(Err(Error::Asleep)));
    assert_eq!(answer(false, 0, 0), Some(Err(Error::Asleep)));
}

#[test]
fn a_machenike_receiver_without_its_mouse_shows_nothing() {
    let asked = |radio, link, percent, power| {
        let mut reply = vec![
            0x51, 6, 1, 0, 0x8a, 0x24, 0x4e, 0xff, 5, 1, link, percent, power,
        ];
        reply.resize(21, 0);
        let mouse = MouseBattery::Telink {
            mouse: 0xff4e,
            radio,
        };
        ask(mouse, &mut Fake::new(true, &[&[0x51, 6]], &[&reply]))
    };
    // Trzy nagrania z Machenike L7.
    assert_eq!(asked(true, 9, 64, 0), battery(64, Some(false)));
    assert_eq!(asked(false, 0, 74, 1), battery(74, Some(true)));
    assert_eq!(asked(true, 1, 64, 1), Err(Error::Asleep));

    let stranger: &[u8] = &[0x51, 6, 1, 0, 0x8a, 0x24, 0x12, 0xff, 5, 1, 9, 64, 0];
    let mouse = MouseBattery::Telink {
        mouse: 0xff4e,
        radio: true,
    };
    let mut port = Fake::new(true, &[&[0x51, 6]], &[stranger]);
    assert_eq!(ask(mouse, &mut port), Err(Error::OtherModel));
    // W raporcie wciąż leży odpowiedź na inne pytanie.
    let other: &[u8] = &[0x51, 3, 1, 0x8a, 0x24, 0x4e, 0xff, 1];
    let mut port = Fake::new(true, &[&[0x51, 6]], &[other; 6]);
    assert_eq!(ask(mouse, &mut port), Err(Error::Asleep));
}

#[test]
fn nordic_frames_add_up_to_their_sum() {
    let mut request = [0; 65];
    request[1..5].copy_from_slice(&[0x41, 0, 0x81, 1]);
    request[64] = 0xde;
    assert_eq!(sum(&request), 0xa1);
    let reply = |data: &[u8]| {
        let mut reply = vec![0; 64];
        reply[..data.len()].copy_from_slice(data);
        reply[63] = 0xa1u8.wrapping_sub(sum(&reply));
        reply
    };
    let asked = |reply: &[u8]| {
        let mut port = Fake::new(false, &[&request], &[reply]);
        ask(MouseBattery::Nordic, &mut port)
    };
    assert_eq!(
        asked(&reply(&[0x41, 0, 0x8c, 1, 0, 0, 90])),
        battery(90, None)
    );
    let longer = [0x41, 0, 0x81, 1, 1, 0, 0x15, 0x19, 8, 8, 0, 63];
    assert_eq!(asked(&reply(&longer)), battery(63, None));
    let mut damaged = reply(&longer);
    damaged[11] = 64;
    assert_eq!(asked(&damaged), Err(Error::Asleep));
}

#[test]
fn a_sora_v2_is_read_when_its_receiver_sees_it() {
    let asked = |mouse, percent, charging, full, linked| {
        let mut reply = vec![0; 32];
        reply[..2].copy_from_slice(&[5, 0x15]);
        reply[9..13].copy_from_slice(&[percent, charging, full, linked]);
        let request: &[u8] = &[5, 0x15, 0, 0, 1];
        ask(
            mouse,
            &mut Fake::new(true, &[request], &[reply.as_slice(); 4]),
        )
    };
    let sora = |radio| MouseBattery::SoraV2 { radio, full: false };
    let pm1 = MouseBattery::SoraV2 {
        radio: true,
        full: true,
    };
    assert_eq!(asked(sora(true), 32, 0, 0, 1), battery(32, Some(false)));
    assert_eq!(asked(sora(true), 87, 1, 0, 1), battery(87, Some(true)));
    assert_eq!(asked(sora(true), 87, 1, 0, 0), Err(Error::Asleep));
    assert_eq!(asked(sora(false), 87, 1, 0, 0), battery(87, Some(true)));
    // Źródła różnie rozumieją zero, więc go nie pokazujemy.
    assert_eq!(asked(sora(true), 0, 0, 0, 1), Err(Error::Asleep));
    assert_eq!(asked(sora(true), 101, 0, 0, 1), Err(Error::UnexpectedReply));
    assert_eq!(asked(pm1, 98, 1, 1, 1), battery(100, Some(false)));
}

#[test]
fn a_ten_answers_each_question_separately() {
    let questions: &[&[u8]] = &[&[6, 0x12, 0, 0, 1], &[6, 0x11, 0, 0, 1]];
    // Nagranie: 93% za odbiornikiem.
    let level: &[u8] = &[6, 0x12, 0, 0, 0, 0, 1, 0, 0x5d];
    let charging: &[u8] = &[6, 0x11, 0, 0, 0, 0, 1, 0, 0];
    let mut port = Fake::new(true, questions, &[level, charging]);
    assert_eq!(ask(MouseBattery::Ten, &mut port), battery(93, Some(false)));
    // Samo powtórzone pytanie nie jest poziomem.
    let empty: &[u8] = &[6, 0x12, 0, 0, 1];
    let mut port = Fake::new(true, questions, &[empty, charging]);
    assert_eq!(ask(MouseBattery::Ten, &mut port), Err(Error::Asleep));
}

#[test]
fn a_zowie_receiver_is_asked_only_about_the_battery() {
    let asked = |reply: &[u8]| {
        let mut port = Fake::new(false, &[&[0, 0xa5, 3]], &[reply]);
        ask(MouseBattery::Zowie, &mut port)
    };
    // Nagranie: 4048 mV i 85%.
    assert_eq!(asked(&[0xd0, 0x0f, 0x55, 0xec]), battery(85, None));
    assert_eq!(asked(&[0, 0, 0, 0xec]), Err(Error::Asleep));
    assert_eq!(
        asked(&[0xd0, 0x0f, 0x65, 0xec]),
        Err(Error::UnexpectedReply)
    );
    // Raport bez EC albo z napięciem spoza ogniwa jest czymś innym.
    assert_eq!(asked(&[0xd0, 0x0f, 0x55, 0]), Err(Error::Asleep));
    assert_eq!(asked(&[0x10, 0, 0x55, 0xec]), Err(Error::Asleep));
}
