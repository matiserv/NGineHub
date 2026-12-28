//! RAM-only overlay on the static preset. No commands for profile or effect changes.
//! The live frame and address numbering are documented in docs/coverage-extra.md.
use ngine_core::{
    config::Rgb,
    device::Error,
    hid,
    keys::KEYS,
    layout::Element,
    lights::{Board, Output, Shape, Spot},
    live::Frame,
    openrgb,
};
use ngine_ui::DirectLights;
use std::time::{Duration, Instant};

// HID key at each populated matrix position, zero denotes a gap.
// The last four columns of the 21-column controller are unused on this TKL.
#[rustfmt::skip]
const ROWS: [[u8; 17]; 6] = [
    [ 41,   0, 58, 59, 60, 61, 62, 63, 64, 65, 66, 67, 68, 69, 70, 71, 72],
    [ 53,  30, 31, 32, 33, 34, 35, 36, 37, 38, 39, 45, 46, 42, 73, 74, 75],
    [ 43,  20, 26,  8, 21, 23, 28, 24, 12, 18, 19, 47, 48, 49, 76, 77, 78],
    [ 57,   4, 22,  7,  9, 10, 11, 13, 14, 15, 51, 52,  0, 40,  0,  0,  0],
    [225,  29, 27,  6, 25,  5, 17, 16, 54, 55, 56,  0,  0,229,  0, 82,  0],
    [224, 227,226,  0,  0, 44,  0,  0,230,240,101,  0,  0,228, 80, 81, 79],
];

fn keys() -> impl Iterator<Item = (u8, usize)> {
    ROWS.iter().enumerate().flat_map(|(row, keys)| {
        keys.iter()
            .enumerate()
            .filter_map(move |(col, &hid)| (hid != 0).then_some((hid, col * 6 + row)))
    })
}

pub(super) fn shape() -> Shape {
    let size = Board::TENKEYLESS;
    Shape::board(
        size,
        keys().map(|(hid, _)| {
            let (x, row) = match hid {
                70..=72 => (15.75 + f32::from(hid - 70), 0),
                240 => (11.875, 5), // Fn
                101 => (13.125, 5), // Menu
                _ => {
                    let key = KEYS.iter().find(|k| k.hid == hid).expect("known key");
                    (key.x, key.row)
                }
            };
            Spot::new(x / size.columns, f32::from(row) / 5.).under(hid)
        }),
    )
}

fn live_report(colours: &[Rgb]) -> [u8; 382] {
    let mut report = [0; 382];
    report[..4].copy_from_slice(&[8, 0x0a, 0x7a, 1]);
    for ((_, addr), &Rgb(r, g, b)) in keys().zip(colours) {
        let start = 4 + addr * 3;
        report[start..start + 3].copy_from_slice(&[r, g, b]);
    }
    report
}

fn available() -> bool {
    #[cfg(windows)]
    {
        use std::sync::Mutex;
        static LAST: Mutex<Option<(Instant, bool)>> = Mutex::new(None);
        let mut last = LAST.lock().unwrap_or_else(|e| e.into_inner());
        if last.is_none_or(|(time, _)| time.elapsed() >= Duration::from_secs(1)) {
            let available = ngine_core::process::list().is_ok_and(|items| {
                !items.iter().any(|(_, name)| {
                    ["OemDrv.exe", "SignalRgb.exe"]
                        .iter()
                        .any(|process| name.eq_ignore_ascii_case(process))
                })
            });
            *last = Some((Instant::now(), available));
        }
        if !last.is_some_and(|(_, available)| available) {
            return false;
        }
    }
    !openrgb::external_active()
}

fn matches(i: &hid::Interface, instance: &str) -> bool {
    !instance.is_empty()
        && i.instance.as_deref() == Some(instance)
        && (i.vid, i.pid, i.number, i.usage_page, i.usage) == (0x331a, 0x5020, 1, 0xff00, 1)
        && i.shape.feature == 382
        && i.shape.reports.contains(&('f', 8))
}

pub(super) fn open(instance: &str) -> Option<DirectLights> {
    if !available() {
        return None;
    }
    let mut devices = hid::survey().into_iter().filter(|i| matches(i, instance));
    let path = devices.next()?.path;
    if devices.next().is_some() {
        return None;
    }
    let device = hid::open_instance_path(&path, instance).ok()?;
    Some(DirectLights {
        element: Element::Keyboard,
        shape: shape(),
        output: Box::new(Thor {
            device,
            refresh: None,
        }),
    })
}

struct Thor {
    device: hid::HidDevice,
    refresh: Option<Instant>,
}

fn next_refresh(previous: Option<Instant>, now: Instant) -> Instant {
    match previous {
        None => now + Duration::from_millis(1700),
        Some(due) if now < due => due,
        Some(_) => now + Duration::from_secs(5),
    }
}

impl Output for Thor {
    fn send(&mut self, frame: &Frame) -> Result<(), Error> {
        if !available() {
            self.refresh = None;
            return Err(Error::Unavailable);
        }
        hid::send(&self.device, &live_report(&frame.zones), true)
            .map_err(|_| Error::Unavailable)?;
        self.refresh = Some(next_refresh(self.refresh, Instant::now()));
        Ok(())
    }

    fn refresh_at(&self) -> Option<Instant> {
        self.refresh
    }

    fn pause(&self) -> Duration {
        Duration::from_millis(110)
    }

    fn release(&mut self) -> Result<(), Error> {
        if self.refresh.is_some() && available() {
            hid::send(&self.device, &live_report(&[]), true).map_err(|_| Error::Unavailable)?;
        }
        self.refresh = None;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn static_frame_repeats_after_wake_then_at_a_lower_rate() {
        let start = Instant::now();
        let wake = next_refresh(None, start);
        assert_eq!(wake - start, Duration::from_millis(1700));
        assert_eq!(next_refresh(Some(wake), start), wake);
        assert_eq!(
            next_refresh(Some(wake), wake) - wake,
            Duration::from_secs(5)
        );
    }
    #[test]
    fn only_the_volatile_collection_of_the_selected_instance() {
        let mut i = hid::Interface {
            instance: Some("a".into()),
            vid: 0x331a,
            pid: 0x5020,
            number: 1,
            usage_page: 0xff00,
            usage: 1,
            shape: hid::Shape {
                feature: 382,
                reports: vec![('f', 8)],
                ..Default::default()
            },
            ..Default::default()
        };
        assert!(matches(&i, "a"));
        assert!(!matches(&i, "b"));
        i.pid = 0x501f; // Thor 230 Lite
        assert!(!matches(&i, "a"));
        i.pid = 0x5020;
        // The OEM configuration and flash blocks are separate collections.
        for (report, bytes) in [(5, 6), (6, 1032), (6, 382), (8, 1032)] {
            i.shape.reports = vec![('f', report)];
            i.shape.feature = bytes;
            assert!(!matches(&i, "a"));
        }
    }

    #[test]
    fn tkl_has_87_independent_addresses_and_black_padding() {
        let colours: Vec<_> = shape()
            .spots()
            .iter()
            .map(|spot| Rgb(spot.key.unwrap(), 1, 2))
            .collect();
        assert_eq!(colours.len(), 87);
        let report = live_report(&colours);
        assert_eq!(&report[..4], &[8, 10, 122, 1]);
        for (hid, addr) in [
            (41, 0),
            (26, 14),
            (4, 9),
            (22, 15),
            (7, 21),
            (44, 35),
            (79, 101),
        ] {
            assert_eq!(report[4 + addr * 3..7 + addr * 3], [hid, 1, 2]);
        }
        assert_eq!(
            report[4..]
                .as_chunks::<3>()
                .0
                .iter()
                .filter(|c| c[0] != 0)
                .count(),
            87
        );
        assert_eq!(&report[310..], &[0; 72]);
        assert!(live_report(&[])[4..].iter().all(|&b| b == 0));
    }

    #[test]
    fn thor230_controller_addresses_reach_the_live_report() {
        // Independent inputs from the published controller descriptor and
        // report 08 observations. See docs/usb-razer-genesis.md.
        let board = shape();
        let mut colours = vec![Rgb(0, 0, 0); board.spots().len()];
        let mut expected = [0; 382];
        expected[..4].copy_from_slice(&[0x08, 0x0a, 0x7a, 0x01]);
        for (hid, address) in [
            (58, 12),  // F1
            (63, 42),  // F6
            (72, 96),  // Pause
            (42, 79),  // Backspace
            (49, 80),  // ANSI backslash
            (40, 81),  // Enter
            (229, 82), // Right Shift
            (228, 83), // Right Ctrl
            (240, 59), // Fn
            (101, 65), // Menu
            (82, 94),  // Up
            (80, 89),  // Left
            (81, 95),  // Down
            (79, 101), // Right
        ] {
            let index = board
                .spots()
                .iter()
                .position(|s| s.key == Some(hid))
                .unwrap();
            colours[index] = Rgb(0x23, hid, 0xc7);
            let offset = 4 + 3 * address;
            expected[offset..offset + 3].copy_from_slice(&[0x23, hid, 0xc7]);
        }
        assert_eq!(live_report(&colours), expected);
    }
}
