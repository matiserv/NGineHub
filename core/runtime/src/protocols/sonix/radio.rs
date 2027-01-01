//! Kolory na żywo przez odbiornik 2,4 GHz. Klatka nie niesie tu numerów diod,
//! tylko same kolory RGB565 w kolejności klawiszy. Podobnie jak przez kabel,
//! nie używamy zapisu efektu ani kolorów klawiszy w pamięci trwałej.

use std::time::{Duration, Instant};

use super::{
    Link,
    layout::Layout,
    link::{Info, Keyboard, Port},
    live::{REPEAT, USUAL_PAUSE},
    turn,
};
use crate::{config::Rgb, device::Error, lights::Output, live::Frame};

/// Klatek nie trzeba potwierdzać, więc po tylu bez odpowiedzi pytamy wprost,
/// czy klawiatura jeszcze słucha.
const QUIET_FRAMES: u32 = 20;

/// Klawiatura za odbiornikiem bywa uśpiona, dlatego otwieramy ją dopiero przy
/// pierwszej klatce. Studio ponawia próbę, aż się obudzi.
pub(super) struct Radio<P, F> {
    open: F,
    keyboard: Option<(Keyboard<P>, Info)>,
    /// Strefy klatki w kolejności klawiszy.
    order: Vec<usize>,
    colours: Vec<u8>,
    quiet: u32,
    shown: Option<Instant>,
}

impl<P: Port, F: FnMut() -> Result<(Keyboard<P>, Info), Error>> Radio<P, F> {
    pub fn new(open: F, layout: Layout) -> Self {
        Self {
            open,
            keyboard: None,
            order: layout.by_rows(),
            colours: Vec::new(),
            quiet: 0,
            shown: None,
        }
    }

    fn show(&mut self) -> Result<(), Error> {
        if self.keyboard.is_none() {
            // Odbiornik jest podłączony, więc milczy tylko klawiatura.
            self.keyboard = Some((self.open)().map_err(|_| Error::Asleep)?);
            self.quiet = 0;
        }
        let Some((keyboard, info)) = &mut self.keyboard else {
            return Err(Error::Asleep);
        };
        if keyboard.show_by_radio(*info, &self.colours)? {
            self.quiet = 0;
            return Ok(());
        }
        self.quiet += 1;
        if self.quiet >= QUIET_FRAMES {
            keyboard.identify_quickly().map_err(|_| Error::Asleep)?;
            self.quiet = 0;
        }
        Ok(())
    }
}

impl<P: Port, F: FnMut() -> Result<(Keyboard<P>, Info), Error>> Output for Radio<P, F> {
    fn send(&mut self, frame: &Frame) -> Result<(), Error> {
        self.colours.clear();
        for &zone in &self.order {
            let colour = frame.zones.get(zone).copied().unwrap_or_default();
            self.colours.extend(rgb565(colour));
        }
        let _turn = turn(Link::Receiver);
        let result = self.show();
        self.shown = result.is_ok().then(Instant::now);
        if result.is_err() {
            self.keyboard = None;
        }
        result
    }

    fn refresh_at(&self) -> Option<Instant> {
        self.shown.map(|at| at + REPEAT)
    }

    fn release(&mut self) -> Result<(), Error> {
        self.shown = None;
        Ok(())
    }

    /// Gęstsze klatki zajmowałyby łącze, którym idą też naciśnięcia klawiszy.
    fn pause(&self) -> Duration {
        USUAL_PAUSE
    }
}

/// Starszy bajt idzie pierwszy.
fn rgb565(Rgb(red, green, blue): Rgb) -> [u8; 2] {
    let (red, green, blue) = (u16::from(red), u16::from(green), u16::from(blue));
    ((red & 0xf8) << 8 | (green & 0xfc) << 3 | blue >> 3).to_be_bytes()
}

#[cfg(test)]
mod tests {
    use super::{super::link::tests::FakeKeyboard, *};

    const DEVICE_INFO: u8 = 0x10;

    fn frame(layout: Layout) -> Frame {
        Frame {
            zones: (0..layout.leds().count())
                .map(|zone| Rgb(0, 0, (zone as u8 % 32) << 3))
                .collect(),
            ..Frame::default()
        }
    }

    fn opened(fake: &mut FakeKeyboard) -> Result<(Keyboard<&mut FakeKeyboard>, Info), Error> {
        let mut keyboard = Keyboard::new(fake);
        let info = keyboard.identify()?;
        Ok((keyboard, info))
    }

    /// Wysyła jedną klatkę i oddaje pakiety z kolorami.
    fn sent(report: usize, version: u8, layout: Layout) -> Vec<Vec<u8>> {
        let mut fake = FakeKeyboard::new(report);
        fake.blocks.get_mut(&DEVICE_INFO).unwrap()[31] = version;
        let before = fake.blocks.clone();
        let mut once = Some(&mut fake);
        let mut radio = Radio::new(|| opened(once.take().unwrap()), layout);
        assert_eq!(radio.refresh_at(), None);
        radio.send(&frame(layout)).unwrap();
        assert!(radio.refresh_at().is_some());
        radio.release().unwrap();
        assert_eq!(radio.refresh_at(), None);
        drop(radio);
        assert_eq!(fake.blocks, before);
        let packets = fake.sent.into_iter().filter(|p| p[1] != DEVICE_INFO);
        packets.collect()
    }

    fn expected(layout: Layout) -> Vec<u8> {
        let zones = layout.by_rows().into_iter();
        zones.flat_map(|zone| [0, zone as u8 % 32]).collect()
    }

    #[test]
    fn colours_match_the_vendor_encoding() {
        assert_eq!(rgb565(Rgb(255, 0, 0)), [0xf8, 0x00]);
        assert_eq!(rgb565(Rgb(0, 255, 0)), [0x07, 0xe0]);
        assert_eq!(rgb565(Rgb(0, 0, 255)), [0x00, 0x1f]);
        assert_eq!(rgb565(Rgb(255, 255, 255)), [0xff, 0xff]);
    }

    #[test]
    fn a_newer_keyboard_gets_addressed_packets() {
        let layout = Layout::FULL;
        let packets = sent(64, 1, layout);
        let mut colours = Vec::new();
        for (index, packet) in packets.iter().enumerate() {
            let [low, high] = (index as u16 * 56).to_le_bytes();
            let last = u8::from(index + 1 == packets.len());
            let length = (packet.len() - 8) as u8;
            assert_eq!(packet[..8], [0xaa, 0x3c, length, low, high, 0, last, 0]);
            colours.extend_from_slice(&packet[8..]);
        }
        assert_eq!(packets.len(), 4);
        assert_eq!(colours, expected(layout));
    }

    #[test]
    fn an_older_keyboard_gets_numbered_full_packets() {
        for (report, version) in [(32, 0), (32, 1), (64, 0)] {
            let layout = Layout::TKL;
            let packets = sent(report, version, layout);
            let mut colours = Vec::new();
            for (index, packet) in packets.iter().enumerate() {
                assert_eq!(packet.len(), report);
                assert_eq!(packet[..4], [0xaa, 0x35, index as u8, 0]);
                colours.extend_from_slice(&packet[4..]);
            }
            let expected = expected(layout);
            assert_eq!(packets.len(), expected.len().div_ceil(report - 4));
            let padding = colours.split_off(expected.len());
            assert_eq!(colours, expected);
            assert!(padding.iter().all(|&byte| byte == 0));
        }
    }

    /// Poznanie klawiatury to dwa pytania, a późniejsze sprawdzenie jedno.
    const OPENING: usize = 2;

    /// Nie potwierdza klatek, a na pytania odpowiada, dopóki nie zaśnie.
    struct Silent {
        fake: FakeKeyboard,
        answers: usize,
        notice: Option<Vec<u8>>,
    }

    impl Port for &mut Silent {
        fn send(&mut self, packet: &[u8]) -> Result<(), Error> {
            if packet[1] == DEVICE_INFO && self.answers > 0 {
                self.answers -= 1;
                return (&mut self.fake).send(packet);
            }
            Ok(())
        }
        fn receive(&mut self, wait_ms: i32) -> Result<Option<Vec<u8>>, Error> {
            if let Some(notice) = self.notice.take() {
                return Ok(Some(notice));
            }
            (&mut self.fake).receive(wait_ms)
        }
    }

    fn silent(answers: usize, notice: Option<Vec<u8>>) -> Silent {
        Silent {
            fake: FakeKeyboard::new(64),
            answers,
            notice,
        }
    }

    fn frames_until_asleep(mut port: Silent) -> u32 {
        let mut once = Some(&mut port);
        let open = || {
            let mut keyboard = Keyboard::new(once.take().ok_or(Error::Unavailable)?);
            let info = keyboard.identify_quickly()?;
            Ok((keyboard, info))
        };
        let mut radio = Radio::new(open, Layout::TKL);
        for frames in 0..100 {
            if let Err(error) = radio.send(&Frame::default()) {
                assert_eq!(error, Error::Asleep);
                assert_eq!(radio.refresh_at(), None);
                return frames;
            }
        }
        panic!("uśpiona klawiatura wciąż dostaje klatki")
    }

    #[test]
    fn unconfirmed_frames_are_fine_as_long_as_the_keyboard_is_awake() {
        let frames = |answers| frames_until_asleep(silent(answers, None));
        assert_eq!(frames(OPENING), QUIET_FRAMES - 1);
        assert_eq!(frames(OPENING + 1), 2 * QUIET_FRAMES - 1);
    }

    #[test]
    fn a_keyboard_asleep_from_the_start_is_not_a_failure() {
        assert_eq!(frames_until_asleep(silent(0, None)), 0);
    }

    #[test]
    fn a_notice_about_falling_asleep_stops_the_frames_at_once() {
        for reason in [4, 6] {
            let mut port = silent(OPENING, None);
            let info = Keyboard::new(&mut port).identify_quickly().unwrap();
            port.notice = Some(vec![0x55, 0xfc, reason, 0, 0, 0, 0, 0]);
            let mut keyboard = Keyboard::new(&mut port);
            assert_eq!(keyboard.show_by_radio(info, &[0; 8]), Err(Error::Asleep));
        }
    }
}
