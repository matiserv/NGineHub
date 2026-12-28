//! Public USB observations and reproduction steps in docs/usb-razer-genesis.md.
use super::*;

// Each example describes one complete captured row. Keep the observed length,
// last address and checksum independent of the production encoder.
fn check(pid: u16, row: u8, header: [u8; 3], columns: &[usize], rgb: [u8; 3]) {
    let [length, last, xor] = header;
    let layout = Layout::for_pid(pid).unwrap();
    let mut colours = vec![Rgb(0, 0, 0); usize::from(layout.width)];
    let mut expected = [0; 90];
    expected[..13].copy_from_slice(&[0, 0x1f, 0, 0, 0, length, 15, 3, 0, 0, row, 0, last]);
    expected[88] = xor;
    for &col in columns {
        colours[col] = Rgb(rgb[0], rgb[1], rgb[2]);
        expected[13 + 3 * col..16 + 3 * col].copy_from_slice(&rgb);
    }
    assert_eq!(
        layout.row(row, &colours).unwrap(),
        expected,
        "PID {pid:04x}"
    );
}

#[test]
fn blackwidow_elite_escape_and_space() {
    check(0x0228, 0, [71, 21, 0xa1], &[1], [255, 0, 0]);
    check(0x0228, 5, [71, 21, 0xa4], &[6], [255, 0, 0]);
}

#[test]
fn ornata_v2_isolated_keys() {
    check(0x025d, 0, [71, 21, 0x14], &[15], [8, 22, 84]);
    check(0x025d, 4, [71, 21, 0xb7], &[6], [112, 147, 14]);
    check(0x025d, 5, [71, 21, 0xd6], &[11], [183, 58, 0]);
}

#[test]
fn cynosa_v2_spectrum() {
    check(
        0x025e,
        5,
        [71, 21, 0xaa],
        &[1, 2, 3, 7, 11, 12, 13, 14, 15, 16, 17, 19, 20],
        [255, 16, 30],
    );
}

#[test]
fn huntsman_mini_ripple() {
    check(0x0257, 0, [50, 14, 0xcf], &[14], [0, 255, 0]);
    check(0x0257, 4, [50, 14, 0xcb], &[7], [0, 255, 0]);
}

#[test]
fn huntsman_v2_analog_padding_is_not_editable() {
    let layout = Layout::for_pid(0x0266).unwrap();
    assert_eq!((layout.width, layout.height), (22, 8));
    assert_eq!(layout.row(0, &[Rgb(1, 2, 3); 23]), Err(Fault::Refused));
    check(
        0x0266,
        4,
        [74, 22, 0x56],
        &[1, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12, 14, 16, 18, 19, 20, 21],
        [0, 0, 2],
    );
    check(
        0x0266,
        7,
        [74, 22, 0x57],
        &[
            0, 1, 2, 3, 4, 5, 6, 7, 8, 10, 11, 12, 13, 14, 15, 17, 18, 19,
        ],
        [0, 0, 2],
    );
}

#[test]
#[ignore = "feed extracted USB rows on stdin as described in docs/usb-razer-genesis.md"]
fn replay_public_rows() {
    use std::io::Read;
    let mut input = std::io::stdin().lock();
    for (pid, count) in [
        (0x0228, 12006),
        (0x025d, 9658),
        (0x025e, 5112),
        (0x0257, 15495),
        (0x0266, 27000),
    ] {
        let layout = Layout::for_pid(pid).unwrap();
        let end = 13 + 3 * usize::from(layout.width);
        for index in 0..count {
            let mut captured = [0; 90];
            input.read_exact(&mut captured).unwrap();
            let colours = captured[13..end]
                .as_chunks::<3>()
                .0
                .iter()
                .map(|c| Rgb(c[0], c[1], c[2]))
                .collect::<Vec<_>>();
            let encoded = layout.row(captured[10], &colours).unwrap();
            assert_eq!(encoded, captured, "PID {pid:04x}, report {index}");
        }
    }
    assert_eq!(input.read(&mut [0]).unwrap(), 0, "extra reports");
}
