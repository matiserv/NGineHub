//! Odpowiedzi z dokumentacji i testów projektów wymienionych
//! w docs/review-aim.md. Pytanie musi się zgadzać co do bajtu.

use std::collections::VecDeque;

use super::*;

/// Klawiatura w pamięci. Pyta się ją po kolei: raport i to, co po nim przychodzi.
struct Fake {
    by_feature: bool,
    expected: VecDeque<(Vec<u8>, Vec<Vec<u8>>)>,
    waiting: VecDeque<Vec<u8>>,
}

impl Fake {
    fn new(by_feature: bool, talk: &[(&[u8], &[&[u8]])]) -> Self {
        let owned = |&(question, replies): &(&[u8], &[&[u8]])| {
            let replies = replies.iter().map(|reply| reply.to_vec()).collect();
            (question.to_vec(), replies)
        };
        Self {
            by_feature,
            expected: talk.iter().map(owned).collect(),
            waiting: VecDeque::new(),
        }
    }

    fn sent(&mut self, report: &[u8]) -> Result<(), Error> {
        let (question, replies) = self.expected.pop_front().expect("nadmiarowe pytanie");
        let (start, padding) = report.split_at(question.len());
        assert_eq!(start, question);
        assert!(padding.iter().all(|byte| *byte == 0));
        self.waiting.extend(replies);
        Ok(())
    }
}

impl Port for Fake {
    fn send_feature(&mut self, report: &[u8]) -> Result<(), Error> {
        assert!(self.by_feature);
        self.sent(report)
    }
    fn feature(&mut self, _: u8, _: usize) -> Result<Vec<u8>, Error> {
        unreachable!()
    }
    fn send_output(&mut self, report: &[u8]) -> Result<(), Error> {
        assert!(!self.by_feature);
        self.sent(report)
    }
    fn input(&mut self, _: u8, _: Duration) -> Result<Option<Vec<u8>>, Error> {
        Ok(self.waiting.pop_front())
    }
    fn pause(&mut self, _: Duration) {}
}

type Read = Result<(Option<u8>, Option<bool>), Error>;

fn ask(keyboard: Keyboard, mut port: Fake) -> Read {
    let read = keyboard.read(&mut port);
    assert!(port.expected.is_empty(), "zabrakło pytania");
    read.map(|settings| (settings.battery_percent, settings.charging))
}

fn battery(percent: u8, charging: Option<bool>) -> Read {
    Ok((Some(percent), charging))
}

#[test]
fn cherry_is_asked_twice_before_it_counts_as_asleep() {
    let request: &[u8] = &[4, 0x72, 0, 0x1a, 3, 0, 0, 0x55];
    let reply = |percent, power| [4, 0x9b, 0, 0x1a, 3, 0, 0, 0, percent, power];
    let asked = |talk: &[(&[u8], &[&[u8]])]| ask(Keyboard::Cherry, Fake::new(false, talk));
    let on_battery = reply(87, 0);
    assert_eq!(
        asked(&[(request, &[&on_battery])]),
        battery(87, Some(false))
    );
    assert_eq!(
        asked(&[(request, &[]), (request, &[&reply(87, 1)])]),
        battery(87, Some(true))
    );
    // Naciśnięty klawisz ma inne polecenie.
    let key: &[u8] = &[4, 0x9b, 0, 5, 3, 0, 0, 0, 87, 1];
    assert_eq!(
        asked(&[(request, &[key, &on_battery])]),
        battery(87, Some(false))
    );
    assert_eq!(asked(&[(request, &[]), (request, &[])]), Err(Error::Asleep));
    assert_eq!(
        asked(&[(request, &[&reply(200, 0)])]),
        Err(Error::UnexpectedReply)
    );
}

#[test]
fn an_mx_2_0s_repeats_the_request() {
    let request: &[u8] = &[4, 0x20, 0, 0x1a, 6];
    let asked = |reply: &[u8]| {
        let talk: &[(&[u8], &[&[u8]])] = &[(request, &[reply])];
        ask(Keyboard::CherryMx2(false), Fake::new(false, talk))
    };
    let reply = [4, 0x20, 0, 0x1a, 6, 0, 0, 0, 55, 0];
    assert_eq!(asked(&reply), battery(55, Some(false)));
    let charging = [4, 0x20, 0, 0x1a, 6, 0, 0, 0, 58, 1];
    assert_eq!(asked(&charging), battery(58, Some(true)));
    let other = [4, 0x72, 0, 0x1a, 3, 0, 0, 0, 55, 0];
    assert_eq!(asked(&other), Err(Error::Asleep));
}

#[test]
fn an_atk_cable_answers_in_one_report() {
    let request = atk_request();
    assert_eq!(request[63], 0x6e);
    let asked = |keyboard, request: &[u8], reply: &[u8]| {
        let talk: &[(&[u8], &[&[u8]])] = &[(request, &[reply])];
        ask(keyboard, Fake::new(false, talk))
    };
    let new = |percent, power| {
        let reply = [9, 0x87, 0, 0, 1, 0, 2, percent, power];
        asked(Keyboard::AtkCable, &request, &reply)
    };
    assert_eq!(new(57, 0), battery(57, None));
    assert_eq!(new(57, 0x10), battery(57, Some(true)));
    assert_eq!(new(0, 0), Err(Error::Asleep));
    assert_eq!(new(101, 0), Err(Error::UnexpectedReply));

    let old = |reply: &[u8]| asked(Keyboard::AtkOldCable, &[0, 2, 0x96, 0x24], reply);
    assert_eq!(old(&[2, 0x96, 0x24, 0x4d, 0]), battery(77, None));
    assert_eq!(old(&[2, 0x96, 0x24, 0x4d, 1]), battery(77, Some(true)));
    assert_eq!(old(&[2, 0x96, 0x24, 0, 0]), Err(Error::Asleep));
}

/// Pytanie w pięciu częściach, każda z potwierdzeniem.
fn atk_question() -> Vec<([u8; 20], [u8; 20])> {
    let request = atk_request();
    let parts = (1..).zip(request.chunks(PART_DATA));
    parts
        .map(|(index, data)| {
            let part = Part::new(5, index, data);
            (part.report(), part.receipt().report())
        })
        .collect()
}

#[test]
fn atk_parts_match_the_captured_ones() {
    let question = atk_question();
    assert_eq!(question.len(), 5);
    let mut first = [0; 20];
    first[..9].copy_from_slice(&[9, 0x66, 5, 1, 0x8e, 9, 0x87, 0, 0]);
    first[9] = 1;
    first[19] = 0x8b;
    assert_eq!(question[0].0, first);
    assert_eq!(question[1].0[..5], [9, 0x66, 5, 0x82, 0x0e]);
    assert_eq!(question[1].0[19], 0xfb);

    // Pierwsza część odpowiedzi, 74%, i jej potwierdzenie.
    let mut reply = [0; 20];
    reply[..5].copy_from_slice(&[9, 0x66, 5, 0x81, 0x8e]);
    reply[5..12].copy_from_slice(&[0x87, 0, 0, 1, 0, 2, 74]);
    reply[19] = sum(&reply[1..19]);
    let part = Part::parse(&reply).unwrap();
    assert_eq!(part.receipt().report()[..6], [9, 0x66, 5, 0x81, 0x80, 0x6c]);
    let mut damaged = reply;
    damaged[19] ^= 1;
    assert!(Part::parse(&damaged).is_none());
    for length in 0..reply.len() {
        assert!(Part::parse(&reply[..length]).is_none(), "{length}");
    }
}

#[test]
fn an_atk_receiver_gets_a_receipt_for_every_part() {
    let question = atk_question();
    let mut data = [0; 28];
    data[..8].copy_from_slice(&[0x87, 0, 0, 1, 0, 2, 74, 0x10]);
    let reply: Vec<_> = (1..)
        .zip(data.chunks(PART_DATA))
        .map(|(index, data)| Part::new(2, index, data))
        .collect();
    let reports: Vec<_> = reply.iter().map(Part::report).collect();
    let receipts: Vec<_> = reply.iter().map(|part| part.receipt().report()).collect();

    let mut port = Fake::new(false, &[]);
    // Pierwsza część zginęła i idzie jeszcze raz.
    port.expected.push_back((question[0].0.to_vec(), vec![]));
    for (part, receipt) in &question {
        port.expected
            .push_back((part.to_vec(), vec![receipt.to_vec()]));
    }
    let answer = reports.iter().map(|report| report.to_vec());
    port.expected.back_mut().unwrap().1.extend(answer);
    for receipt in &receipts {
        port.expected.push_back((receipt.to_vec(), vec![]));
    }
    assert_eq!(ask(Keyboard::AtkReceiver, port), battery(74, Some(true)));

    // Śpiąca klawiatura: odbiornik milczy.
    let first: &[u8] = &question[0].0;
    let silent: (&[u8], &[&[u8]]) = (first, &[]);
    let port = Fake::new(false, &[silent; 3]);
    assert_eq!(ask(Keyboard::AtkReceiver, port), Err(Error::Asleep));
}

#[test]
fn an_alienware_receiver_also_sends_other_reports() {
    let asked = |replies: &[&[u8]]| {
        let talk: &[(&[u8], &[&[u8]])] = &[(&[0, 0x0e, 0xa1], replies)];
        ask(Keyboard::Alienware, Fake::new(true, talk))
    };
    // Nagrania właściciela: 37 i 92% na baterii, 92% na kablu.
    assert_eq!(asked(&[&[0x0e, 0xa1, 37, 0]]), battery(37, Some(false)));
    assert_eq!(asked(&[&[0x0e, 0xa1, 92, 0]]), battery(92, Some(false)));
    assert_eq!(asked(&[&[0x0e, 0xa1, 92, 4]]), battery(92, Some(true)));
    let other: &[u8] = &[0x0e, 5, 37, 0];
    assert_eq!(
        asked(&[other, &[0x0e, 0xa1, 37, 0]]),
        battery(37, Some(false))
    );
    assert_eq!(asked(&[other]), Err(Error::Asleep));
    assert_eq!(asked(&[&[0x0e, 0xa1, 101, 0]]), Err(Error::UnexpectedReply));
}
