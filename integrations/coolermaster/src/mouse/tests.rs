use std::collections::VecDeque;

use ngine_core::device::Value;

use super::*;

/// Mysz w pamięci: na każdy wysłany raport odpowiada podana funkcja.
struct Fake<F> {
    size: usize,
    answer: F,
    replies: VecDeque<Vec<u8>>,
    sent: Vec<Vec<u8>>,
}

fn fake<F: FnMut(&[u8]) -> Vec<u8>>(size: usize, answer: F) -> Fake<F> {
    Fake {
        size,
        answer,
        replies: VecDeque::new(),
        sent: Vec::new(),
    }
}

impl<F: FnMut(&[u8]) -> Vec<u8>> Port for Fake<F> {
    fn send_output(&mut self, report: &[u8]) -> Result<(), Error> {
        assert_eq!((report[0], report.len()), (0, self.size + 1));
        self.sent.push(report[1..].to_vec());
        let mut reply = (self.answer)(&report[1..]);
        if !reply.is_empty() {
            reply.resize(self.size, 0);
            self.replies.push_back(reply);
        }
        Ok(())
    }

    fn input(&mut self, _: u8, _: Duration) -> Result<Option<Vec<u8>>, Error> {
        Ok(self.replies.pop_front())
    }

    fn send_feature(&mut self, _: &[u8]) -> Result<(), Error> {
        unreachable!()
    }

    fn feature(&mut self, _: u8, _: usize) -> Result<Vec<u8>, Error> {
        unreachable!()
    }

    fn pause(&mut self, _: Duration) {}
}

fn with_rate(before: &Settings, hertz: u32) -> Settings {
    let mut after = before.clone();
    assert!(after.set(Setting::PollingRate, Value::Number(hertz)));
    after
}

/// Pamięta odpytywanie, a pozostałe polecenia powtarza jak prawdziwa mysz.
fn wired_mouse(mut code: u8, is_stubborn: bool) -> impl FnMut(&[u8]) -> Vec<u8> {
    move |request| match request[..2] {
        [0x52, 0xf0] => vec![0x52, 0xf0, 0, 0, code],
        [0x51, 0xf0] => {
            if !is_stubborn {
                code = request[4];
            }
            request[..5].to_vec()
        }
        [0x41 | 0x50, _] => request[..2].to_vec(),
        _ => panic!("nieznane polecenie {:x?}", &request[..2]),
    }
}

#[test]
fn only_the_mm710_stores_its_rate() {
    for (model, storage, tail) in [
        (
            Model::Mm710,
            Storage::Device,
            &[[0x41, 0x01], [0x50, 0x55], [0x41, 0x00]][..],
        ),
        (Model::Mm711, Storage::UntilReconnected, &[][..]),
    ] {
        let mut mouse = fake(64, wired_mouse(1, false));
        let before = model.read(&mut mouse).unwrap();
        assert_eq!(before.storage, storage);
        assert_eq!(before.number(Setting::PollingRate), Some(1000));
        // Sam odczyt nie przejmuje sterowania myszą.
        assert_eq!(mouse.sent.len(), 1);
        mouse.sent.clear();
        let now = model
            .write(&mut mouse, &before, &with_rate(&before, 500))
            .unwrap();
        assert_eq!(now.number(Setting::PollingRate), Some(500));
        let sent: Vec<_> = mouse.sent.iter().map(|report| &report[..5]).collect();
        // Odczyt stanu, przejęcie, zapis z nagrania i odczyt kontrolny.
        assert_eq!(
            sent[..4],
            [
                [0x52, 0xf0, 0, 0, 0],
                [0x41, 0x80, 0, 0, 0],
                [0x51, 0xf0, 0, 0, 2],
                [0x52, 0xf0, 0, 0, 0],
            ]
        );
        let ends: Vec<_> = sent[4..sent.len() - 1]
            .iter()
            .map(|report| [report[0], report[1]])
            .collect();
        assert_eq!(ends, tail);
    }
}

#[test]
fn a_refused_rate_is_never_stored() {
    let mut mouse = fake(64, wired_mouse(1, true));
    let before = Model::Mm710.read(&mut mouse).unwrap();
    let refused = Model::Mm710.write(&mut mouse, &before, &with_rate(&before, 125));
    assert_eq!(refused.unwrap_err(), Error::NotConfirmed);
    assert!(mouse.sent.iter().all(|report| report[..2] != [0x50, 0x55]));
    assert_eq!(mouse.sent.last().unwrap()[..2], [0x41, 0x00]);
}

/// Pamięta blok ustawień tak jak MM712.
struct Paged {
    size: usize,
    page: usize,
    block: Vec<u8>,
    incoming: Vec<u8>,
    profile: u8,
    /// `50` to MM712, a `70` MM731.
    code: u8,
    /// Ta zmiana profilu dzieje się w trakcie zapisu.
    switches_to: Option<u8>,
}

impl Paged {
    fn new(radio: bool) -> Self {
        let mut block: Vec<u8> = (0..76).map(|byte| byte + 100).collect();
        (block[1], block[7]) = (2, 4);
        let (size, page) = if radio { (32, 19) } else { (64, 61) };
        Self {
            size,
            page,
            block,
            incoming: Vec::new(),
            profile: 1,
            code: 0x50,
            switches_to: None,
        }
    }

    fn answer(&mut self, request: &[u8]) -> Vec<u8> {
        let count = self.block.len().div_ceil(self.page) as u8;
        match request[..3] {
            [0x46, 0x81, 0] => {
                let mut reply = vec![0x47, 0x81, self.code];
                reply.resize(10, 0);
                reply.extend([83, 0, 1, self.profile]);
                reply
            }
            [0x4a, 0x81, 1] => {
                let page = request[3];
                let header = if page == 0 { 0x80 | count } else { page };
                let start = usize::from(page) * self.page;
                let end = (start + self.page).min(self.block.len());
                [&[0x4b, header, 1], &self.block[start..end]].concat()
            }
            [0x4a, header, 2] => {
                if header & 0x80 != 0 {
                    assert_eq!(header, 0x80 | count);
                    self.incoming.clear();
                }
                self.incoming.extend(&request[3..3 + self.page]);
                if self.incoming.len() >= self.block.len() {
                    self.block = self.incoming[..self.block.len()].to_vec();
                    self.profile = self.switches_to.unwrap_or(self.profile);
                }
                [&[0x4b], &request[1..self.size]].concat()
            }
            _ => panic!("nieznane polecenie {:x?}", &request[..3]),
        }
    }
}

#[test]
fn the_mm712_changes_one_byte_on_both_links() {
    for (radio, pages) in [(true, 4), (false, 2)] {
        let mut memory = Paged::new(radio);
        let original = memory.block.clone();
        let size = memory.size;
        let mut mouse = fake(size, |request| memory.answer(request));
        let model = Model::Paged { radio };
        let before = model.read(&mut mouse).unwrap();
        assert_eq!(before.number(Setting::PollingRate), Some(1000));
        assert_eq!(before.battery_percent, Some(83));
        mouse.sent.clear();
        model
            .write(&mut mouse, &before, &with_rate(&before, 250))
            .unwrap();
        let writes = mouse.sent.iter().filter(|report| report[2] == 2).count();
        assert_eq!(writes, pages);
        let mut wanted = original;
        wanted[7] = 2;
        assert_eq!(memory.block, wanted);
    }
}

#[test]
fn a_profile_switched_midway_is_not_reported_as_saved() {
    let mut memory = Paged::new(true);
    memory.switches_to = Some(3);
    let mut mouse = fake(32, |request| memory.answer(request));
    let model = Model::Paged { radio: true };
    let before = model.read(&mut mouse).unwrap();
    let refused = model.write(&mut mouse, &before, &with_rate(&before, 250));
    assert_eq!(refused.unwrap_err(), Error::NotConfirmed);
}

#[test]
fn an_unknown_block_is_left_alone() {
    for (byte, value) in [(1, 7), (7, 0), (7, 9)] {
        let mut memory = Paged::new(false);
        memory.block[byte] = value;
        let mut mouse = fake(64, |request| memory.answer(request));
        let link = paged::Link { radio: false };
        assert_eq!(link.set_rate(&mut mouse, 500), Err(Error::UnexpectedReply));
        assert!(mouse.sent.iter().all(|report| report[2] != 2));
    }
}

#[test]
fn status_reports_sent_by_the_mouse_do_not_break_an_exchange() {
    let mut memory = Paged::new(true);
    let mut mouse = fake(32, |request| memory.answer(request));
    for _ in 0..3 {
        let mut stray = vec![0x47, 0x81];
        stray.resize(32, 0);
        mouse.replies.push_back(stray);
    }
    let block = paged::Link { radio: true }.block(&mut mouse).unwrap();
    assert_eq!(paged::rate(&block), Ok(1000));
}

#[test]
fn the_shared_receiver_never_writes_to_another_mouse() {
    let mut memory = Paged::new(true);
    memory.code = 0x70;
    let original = memory.block.clone();
    let mut mouse = fake(32, |request| memory.answer(request));
    let model = Model::Paged { radio: true };
    let shown = model.read(&mut mouse).unwrap();
    assert_eq!(shown.own_name, Some("Cooler Master MM731"));
    assert_eq!(shown.battery_percent, Some(83));
    assert_eq!(shown.number(Setting::PollingRate), None);
    let refused = paged::Link { radio: true }.set_rate(&mut mouse, 500);
    assert_eq!(refused, Err(Error::OtherModel));
    // Panel otwarto przy MM712, a potem przez ten odbiornik połączyła się MM731.
    let mut before = shown.clone();
    before.own_name = Some("Cooler Master MM712");
    let before = before.with(Setting::PollingRate, mouse::polling_rate(1000, 1000));
    let refused = model.write(&mut mouse, &before, &with_rate(&before, 500));
    assert_eq!(refused.unwrap_err(), Error::ChangedMeanwhile);
    assert_eq!(memory.block, original);
}

#[test]
fn captured_status_reports_name_the_mouse() {
    let mm712 = [
        0x47, 0x81, 0x50, 3, 0, 0, 0xf2, 0x9b, 0x1e, 0, 0x2a, 1, 0, 0, 2, 0xff,
    ];
    let mm731 = [
        0x47, 0x81, 0x70, 2, 0, 0, 0x0f, 0x98, 0x1e, 0, 0x27, 0, 1, 0, 2, 0xff,
    ];
    for (report, size, name, percent, charging) in [
        (mm712, 64, "Cooler Master MM712", 42, true),
        (mm731, 32, "Cooler Master MM731", 39, false),
    ] {
        let mut mouse = fake(size, |_| report.to_vec());
        let radio = size == 32;
        let status = paged::Link { radio }.status(&mut mouse).unwrap();
        assert_eq!(status.mouse.name(), name);
        let battery = Battery {
            percent,
            charging: Some(charging),
        };
        assert_eq!(status.battery, Some(battery));
    }
}
