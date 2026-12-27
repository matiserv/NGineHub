//! Delta S. Wyłącznie tryb Direct, bez polecenia utrwalania 55/AA.
//! Dwa kontrolery po osiem diod. Źródła w docs/coverage-extra.md.
use crate::protocols::link::{Address, Link};
use ngine_core::{
    adapters::HardwareSnapshot,
    config::Rgb,
    device::Error,
    layout::Element,
    lights::{Output, Shape},
    live::Frame,
    openrgb,
    protocols::reports::{Place, Port},
};
use ngine_ui::DirectLights;
use std::time::Duration;

pub(crate) const PID: u16 = 0x1943;
const ADDRESS: Address = Address {
    report: 0xcc,
    wireless: false,
};

pub(crate) fn shape() -> Shape {
    Shape::line(Element::Headset, 16)
}

fn busy() -> bool {
    #[cfg(windows)]
    {
        use std::{sync::Mutex, time::Instant};
        static LAST: Mutex<Option<(Instant, bool)>> = Mutex::new(None);
        let mut last = LAST.lock().unwrap_or_else(|e| e.into_inner());
        if last.is_none_or(|(time, _)| time.elapsed() >= Duration::from_secs(1)) {
            let busy = ngine_core::process::list()
                .map(|list| {
                    list.iter().any(|(_, name)| {
                        [
                            "ArmouryCrate.exe",
                            "ArmouryCrate.UserSessionHelper.exe",
                            "GHelper.exe",
                            "SignalRgb.exe",
                        ]
                        .iter()
                        .any(|other| name.eq_ignore_ascii_case(other))
                    })
                })
                .unwrap_or(true);
            *last = Some((Instant::now(), busy));
        }
        if last.is_some_and(|(_, busy)| busy) {
            return true;
        }
    }
    openrgb::external_active()
}

pub(crate) fn open(instance: &str) -> Option<DirectLights> {
    if instance.is_empty() || busy() {
        return None;
    }
    let snapshot = HardwareSnapshot::default();
    let usb = snapshot
        .usb()
        .iter()
        .find(|usb| (usb.vid, usb.pid) == (0x0b05, PID) && usb.id == instance)?;
    let place = Place {
        interface: None,
        usages: &[(0xff00, Some(1))],
    };
    Some(DirectLights {
        element: Element::Headset,
        shape: shape(),
        output: Box::new(Delta {
            port: place.open(usb).ok()?,
            active: false,
            busy,
        }),
    })
}

struct Delta<P: Port> {
    port: P,
    active: bool,
    busy: fn() -> bool,
}

impl<P: Port> Delta<P> {
    fn direct(&mut self, enable: bool) -> Result<(), Error> {
        let mut link = Link {
            port: &mut self.port,
            address: ADDRESS,
        };
        let paused = link.headset_echo(&[0x60, 0x10, 0, 0, 0]);
        if enable {
            paused?;
        }
        let result = (|| {
            for controller in [0xcc, 0xce] {
                for (register, value) in [(0, 0x20), (1, u8::from(enable)), (0, 0x2f), (1, 1)] {
                    let mut request = vec![0x80, 0, controller, 0, 1, register, 1, value];
                    if register == 0 {
                        request[6] = 2;
                        request.insert(7, 0x80);
                    }
                    link.headset_echo(&request)?;
                }
            }
            Ok(())
        })();
        if !enable {
            let resumed = link.headset_echo(&[0x60, 0x10, 0, 0, 1]);
            result?;
            resumed?;
        } else {
            result?;
        }
        Ok(())
    }
}

fn frame(colours: &[Rgb]) -> [u8; 64] {
    let mut packet = [0; 64];
    packet[..3].copy_from_slice(&[0xcc, 0x60, 0x20]);
    for (pos, &Rgb(r, g, b)) in packet[5..53].as_chunks_mut::<3>().0.iter_mut().zip(colours) {
        pos.copy_from_slice(&[r, b, g]);
    }
    packet
}

impl<P: Port> Output for Delta<P> {
    fn send(&mut self, data: &Frame) -> Result<(), Error> {
        if (self.busy)() {
            self.active = false;
            return Err(Error::Unavailable);
        }
        let start = if self.active {
            Ok(())
        } else {
            self.active = true;
            self.direct(true)
        };
        let result = start.and_then(|_| self.port.send_output(&frame(&data.zones)));
        if result.is_err() {
            let _ = self.release();
        }
        result
    }

    fn release(&mut self) -> Result<(), Error> {
        if self.active && !(self.busy)() {
            self.direct(false)?;
        }
        self.active = false;
        Ok(())
    }

    fn pause(&self) -> Duration {
        Duration::from_millis(50)
    }
}

impl<P: Port> Drop for Delta<P> {
    fn drop(&mut self) {
        let _ = self.release();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::protocols::fake::{Fake, Memory};

    struct Echo;
    impl Memory for Echo {
        fn answer(&mut self, command: &[u8]) -> Option<Vec<u8>> {
            assert!(matches!(command[..2], [0x60, 0x10 | 0x20] | [0x80, 0]));
            if command[0] == 0x80 {
                assert!(matches!(command[2], 0xcc | 0xce));
                assert!(!command.iter().any(|byte| matches!(byte, 0x55 | 0xaa)));
            }
            Some(vec![])
        }
    }

    #[test]
    fn direct_mode_is_held_across_frames_and_released_on_both_controllers() {
        let mut output = Delta {
            port: Fake::new(Echo),
            active: false,
            busy: || false,
        };
        output.send(&Frame::default()).unwrap();
        output.send(&Frame::default()).unwrap();
        assert_eq!(output.port.sent.len(), 11);
        assert_eq!(output.port.sent[9][..3], [0xcc, 0x60, 0x20]);
        output.release().unwrap();
        output.release().unwrap();
        let sent = &output.port.sent;
        assert_eq!(sent.len(), 21);
        assert_eq!(sent[13][1..9], [0x80, 0, 0xcc, 0, 1, 1, 1, 0]);
        assert_eq!(sent[17][1..9], [0x80, 0, 0xce, 0, 1, 1, 1, 0]);
        assert_eq!(sent[20][1..6], [0x60, 0x10, 0, 0, 1]);
    }

    #[test]
    fn yields_to_external_rgb_before_any_device_command() {
        let mut output = Delta {
            port: Fake::new(Echo),
            active: false,
            busy: || true,
        };
        assert_eq!(output.send(&Frame::default()), Err(Error::Unavailable));
        assert!(output.port.sent.is_empty());
    }

    #[test]
    fn both_cups_have_eight_rbg_pixels() {
        let mut colours = [Rgb(1, 2, 3); 16];
        colours[8] = Rgb(4, 5, 6);
        let report = frame(&colours);
        assert_eq!(report[..8], [0xcc, 0x60, 0x20, 0, 0, 1, 3, 2]);
        assert_eq!(report[29..32], [4, 6, 5]);
        assert_eq!(report[50..53], [1, 3, 2]);
        assert!(report[53..].iter().all(|&b| b == 0));
    }
}
