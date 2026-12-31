//! Odbiornik Keychron sam mówi, z czym go sparowano. Układ odpowiedzi pochodzi
//! z Keychron Launchera i zgadza się z odbiornikiem Ultra-Link 8K.

use ngine_core::{
    device::Error,
    protocols::qmk::{Port, Report},
};

const SLOTS: u8 = 0xb2;

/// Urządzenie sparowane z odbiornikiem.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Slot {
    /// Te same numery USB, które urządzenie ma na kablu.
    pub usb: (u16, u16),
    pub is_connected: bool,
}

/// Sparowane urządzenia, także wyłączone.
pub fn paired(port: &mut dyn Port) -> Result<Vec<Slot>, Error> {
    let mut request = Report::default();
    request[0] = SLOTS;
    let reply = port.exchange(request)?;
    let slots = reply[2..17].chunks(5).map(|slot| {
        let number = |at| u16::from_le_bytes([slot[at], slot[at + 1]]);
        Slot {
            usb: (number(0), number(2)),
            is_connected: slot[4] == 1,
        }
    });
    Ok(slots.filter(|slot| slot.usb != (0, 0)).collect())
}

/// Urządzenie, z którym odbiornik teraz rozmawia.
pub fn active(port: &mut dyn Port) -> Option<(u16, u16)> {
    let slots = paired(port).ok()?;
    let mut connected = slots.iter().filter(|slot| slot.is_connected);
    match (connected.next(), connected.next()) {
        (Some(slot), None) => Some(slot.usb),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    struct Fake(&'static [u8]);

    impl Port for Fake {
        fn exchange(&mut self, request: Report) -> Result<Report, Error> {
            assert_eq!(request[0], SLOTS);
            let mut reply = Report::default();
            reply[..self.0.len()].copy_from_slice(self.0);
            Ok(reply)
        }
    }

    #[test]
    fn a_receiver_names_its_keyboard_even_when_it_is_off() {
        const Q6: (u16, u16) = (0x3434, 0x1260);
        let slot = |usb, is_connected| Slot { usb, is_connected };
        let mut idle = Fake(&[SLOTS, 1, 0x34, 0x34, 0x60, 0x12, 0]);
        assert_eq!(paired(&mut idle), Ok(vec![slot(Q6, false)]));
        assert_eq!(active(&mut idle), None);
        let mut busy = Fake(&[SLOTS, 1, 0x34, 0x34, 0x60, 0x12, 1]);
        assert_eq!(paired(&mut busy), Ok(vec![slot(Q6, true)]));
        assert_eq!(active(&mut busy), Some(Q6));
        // Mysz w drugim gnieździe też działa, więc nie zgadujemy.
        let mut both = Fake(&[
            SLOTS, 2, 0x34, 0x34, 0x60, 0x12, 1, 0x34, 0x34, 0x48, 0xd0, 1,
        ]);
        assert_eq!(active(&mut both), None);
        assert_eq!(paired(&mut Fake(&[SLOTS])), Ok(Vec::new()));
    }
}
