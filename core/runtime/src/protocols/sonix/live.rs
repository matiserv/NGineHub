//! Kolory na żywo przez kabel. Klawiatura nakłada je na efekt ze swojej pamięci, a po
//! około sekundzie bez nowej klatki wraca do niego sama. Nie używamy tu zapisu
//! efektu ani kolorów klawiszy, bo oba trafiają do pamięci trwałej.

use std::time::{Duration, Instant};

use super::{
    Link,
    layout::Layout,
    link::{Keyboard, Port},
    turn,
};
use crate::{device::Error, lights::Output, live::Frame};

/// Nieruchomy obraz trzeba powtarzać, zanim klawiatura go porzuci.
pub(super) const REPEAT: Duration = Duration::from_millis(500);
/// W takim tempie wysyła klatki konfigurator producenta.
pub(super) const USUAL_PAUSE: Duration = Duration::from_millis(50);

pub(super) struct Live<P> {
    keyboard: Keyboard<P>,
    /// Miejsca diod w tabeli, w kolejności stref klatki.
    leds: Vec<u8>,
    colours: Vec<u8>,
    shown: Option<Instant>,
}

impl<P: Port> Live<P> {
    pub fn new(keyboard: Keyboard<P>, layout: Layout) -> Self {
        Self {
            keyboard,
            leds: layout.leds().collect(),
            colours: Vec::new(),
            shown: None,
        }
    }
}

impl<P: Port> Output for Live<P> {
    fn send(&mut self, frame: &Frame) -> Result<(), Error> {
        self.colours.clear();
        for (index, led) in self.leds.iter().enumerate() {
            let colour = frame.zones.get(index).copied().unwrap_or_default();
            self.colours.extend([*led, colour.0, colour.1, colour.2]);
        }
        self.shown = None;
        let _turn = turn(Link::Cable);
        self.keyboard.show(&self.colours)?;
        self.shown = Some(Instant::now());
        Ok(())
    }

    fn refresh_at(&self) -> Option<Instant> {
        self.shown.map(|at| at + REPEAT)
    }

    fn release(&mut self) -> Result<(), Error> {
        self.shown = None;
        Ok(())
    }

    fn usual_pause(&self) -> Duration {
        USUAL_PAUSE
    }
}

#[cfg(test)]
mod tests {
    use super::{super::link::tests::FakeKeyboard, *};
    use crate::config::Rgb;

    const HEADER: usize = 8;

    fn frame(layout: Layout) -> Frame {
        Frame {
            zones: (0..layout.leds().count())
                .map(|n| Rgb(n as u8, 1, 2))
                .collect(),
            ..Frame::default()
        }
    }

    #[test]
    fn a_frame_lights_every_key_and_never_touches_the_stored_memory() {
        for report in [32, 64] {
            let layout = Layout::FULL;
            let mut fake = FakeKeyboard::new(report);
            let before = fake.blocks.clone();
            let mut keyboard = Keyboard::new(&mut fake);
            keyboard.identify().unwrap();
            let mut live = Live::new(keyboard, layout);
            assert_eq!(live.refresh_at(), None);
            live.send(&frame(layout)).unwrap();
            assert!(live.refresh_at().is_some());
            live.release().unwrap();
            assert_eq!(live.refresh_at(), None);

            let sent: Vec<_> = fake.sent.iter().filter(|p| p[1] == 0x32).collect();
            let count = layout.leds().count();
            assert_eq!(sent.len(), (count * 4).div_ceil(report - HEADER));
            // Poza klatką poszło tylko pytanie o urządzenie.
            assert!(fake.sent.iter().all(|p| matches!(p[1], 0x10 | 0x32)));
            assert_eq!(fake.blocks, before);

            let mut entries = Vec::new();
            for (index, packet) in sent.iter().enumerate() {
                let offset = (index * (report - HEADER)) as u16;
                let [low, high] = offset.to_le_bytes();
                let last = u8::from(index + 1 == sent.len());
                let length = (packet.len() - HEADER) as u8;
                assert_eq!(
                    packet[..HEADER],
                    [0xaa, 0x32, length, low, high, 0, last, 0]
                );
                entries.extend_from_slice(&packet[HEADER..]);
            }
            for (index, (entry, led)) in entries.chunks(4).zip(layout.leds()).enumerate() {
                assert_eq!(entry, [led, index as u8, 1, 2]);
            }
        }
    }

    #[test]
    fn a_keyboard_without_this_command_reports_a_failure() {
        /// Odpowiada na wszystko oprócz kolorów na żywo.
        struct Older<'a>(&'a mut FakeKeyboard, usize);
        impl Port for Older<'_> {
            fn send(&mut self, packet: &[u8]) -> Result<(), Error> {
                if packet[1] == 0x32 {
                    self.1 += 1;
                    return Ok(());
                }
                self.0.send(packet)
            }
            fn receive(&mut self, wait_ms: i32) -> Result<Option<Vec<u8>>, Error> {
                self.0.receive(wait_ms)
            }
        }
        let mut fake = FakeKeyboard::new(64);
        let mut keyboard = Keyboard::new(Older(&mut fake, 0));
        keyboard.identify().unwrap();
        let mut live = Live::new(keyboard, Layout::TKL);
        assert_eq!(live.send(&frame(Layout::TKL)), Err(Error::Unavailable));
        assert_eq!(live.refresh_at(), None);
        // Pierwszy pakiet bez odpowiedzi kończy klatkę.
        assert_eq!(live.keyboard.port().1, 3);
    }
}
