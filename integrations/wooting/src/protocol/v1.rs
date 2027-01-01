// SPDX-License-Identifier: MPL-2.0
// LED addresses and PWM values adapted from wooting-rgb-sdk.c.
// Copyright 2018 Wooting Technologies B.V.
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Wooting One i Two z firmware 1.x. Adresy i poziomy PWM z dokumentacji
//! wooting-rgb-sdk (zob. docs/keyboard-coverage.md). Jeden układ steruje
//! dwiema stronami pamięci po 24 diody. Klawiatura Two ma piątą stronę.

use super::{COLUMNS, Error, Port, RAW_COLOURS, ROWS, Rgb};

const X: u8 = u8::MAX;
#[rustfmt::skip]
const ADDRESSES:[[u8;COLUMNS];ROWS] = [
    [0,X,11,12,23,24,36,47,85,84,49,48,59,61,73,81,80,113,114,115,116],
    [2,1,14,13,26,25,35,38,37,87,86,95,51,63,75,72,74,96,97,98,99],
    [3,4,15,16,27,28,39,42,40,88,89,52,53,71,76,83,77,102,103,104,100],
    [5,6,17,18,29,30,41,46,44,90,93,54,57,65,X,X,X,105,106,107,X],
    [9,8,19,20,31,34,32,45,43,91,92,55,X,66,X,78,X,108,109,110,101],
    [10,22,21,X,X,X,33,X,X,X,94,58,67,68,70,79,82,X,111,112,X],
];

// Sześciobitowa skala dla zieleni. Czerwony i niebieski mają po pięć bitów.
const PWM: [u8; 64] = [
    0, 2, 2, 2, 2, 3, 3, 4, 5, 6, 7, 8, 10, 10, 11, 12, 13, 15, 17, 18, 20, 22, 23, 25, 27, 29, 32,
    35, 39, 42, 44, 46, 50, 52, 54, 56, 58, 60, 62, 66, 70, 74, 79, 85, 90, 96, 102, 109, 115, 122,
    129, 137, 144, 152, 160, 169, 177, 186, 196, 205, 215, 225, 236, 247,
];

pub(super) fn crc(bytes: &[u8]) -> u16 {
    bytes.iter().fold(0u16, |word, &byte| {
        let mut next = word ^ (u16::from(byte) << 8);
        for _ in 0..8 {
            let feedback = if next & 0x8000 != 0 { 0x1021 } else { 0 };
            next = (next << 1) ^ feedback;
        }
        next
    })
}

pub(super) fn send(
    port: &mut dyn Port,
    grid: &[Rgb; ROWS * COLUMNS],
    full: bool,
) -> Result<(), Error> {
    let mut reports = [[0u8; 129]; 5];
    let mut set = |address: u8, Rgb(red, green, blue): Rgb| {
        let index = usize::from(address);
        let report = &mut reports[index / 24];
        let offset = 6 + 48 * (index % 24 / 12) + 8 * (index % 12 / 6) + index % 6;
        report[offset] = PWM[usize::from(red >> 3) * 2];
        report[offset + 16] = PWM[usize::from(green >> 2)];
        report[offset + 32] = PWM[usize::from(blue >> 3) * 2];
    };
    for (&index, &colour) in ADDRESSES.iter().flatten().zip(grid) {
        if index == X || (!full && index >= 96) {
            continue;
        }
        set(index, colour);
        // Dodatkowe adresy lewego Shift i Enter w układzie ISO.
        match index {
            9 => set(7, colour),
            65 => set(62, colour),
            _ => (),
        }
    }
    let count = if full { 5 } else { 4 };
    for (page, report) in reports[..count].iter_mut().enumerate() {
        report[..6].copy_from_slice(&[
            0,
            0xd0,
            0xda,
            RAW_COLOURS,
            (page / 2) as u8,
            (page % 2 * 96) as u8,
        ]);
        let sum = crc(&report[..127]);
        report[127..].copy_from_slice(&sum.to_le_bytes());
        port.colours(report)?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::super::{Command, Wire, ask, profiles, send_colours, tests::fake};
    use super::*;
    #[test]
    fn one_and_two_use_independent_pwm_pages_and_restore_only() {
        assert_eq!(crc(b"123456789"), 0x31c3);
        for full in [false, true] {
            let mut keys = fake(Wire::Legacy { full });
            assert_eq!(profiles(&mut keys).unwrap(), Some((1, 4)));
            assert!(ask(&mut keys, Command::ActivateProfile, 4).is_err());
            assert!(ask(&mut keys, Command::ReloadProfile, 0).is_err());
            assert_eq!(keys.sent(), [5]);
            ask(&mut keys, Command::Begin, 0).unwrap();
            let mut grid = [Rgb::default(); ROWS * COLUMNS];
            grid[4 * COLUMNS] = Rgb(255, 0, 0);
            grid[3 * COLUMNS + 13] = Rgb(0, 255, 0);
            grid[COLUMNS + 17] = Rgb(0, 0, 255);
            send_colours(&mut keys, &grid).unwrap();
            ask(&mut keys, Command::ResetColours, 0).unwrap();
            assert_eq!(keys.sent(), [33, 32]);
            let state = keys.0.borrow();
            assert_eq!(state.colours.len(), if full { 5 } else { 4 });
            for (page, r) in state.colours.iter().enumerate() {
                assert_eq!(r.len(), 129);
                assert_eq!(
                    r[..6],
                    [0, 0xd0, 0xda, 11, page as u8 / 2, page as u8 % 2 * 96]
                );
                assert_eq!(r[127..], crc(&r[..127]).to_le_bytes());
                assert!(r[102..127].iter().all(|v| *v == 0));
            }
            assert_eq!(state.colours[0][17], 236);
            assert_eq!(state.colours[0][15], 236);
            assert_eq!(state.colours[2][75], 247);
            assert_eq!(state.colours[2][72], 247);
            if full {
                assert_eq!(state.colours[4][38], 236);
            }
        }
    }

    #[test]
    fn profile_selection_pauses_live_lighting_and_rechecks_index() {
        for full in [false, true] {
            let wire = Wire::Legacy { full };
            let mut keys = fake(wire);
            super::super::activate(&mut keys, 3, true).unwrap();
            assert_eq!(keys.sent(), [32, 23, 7, 33, 5]);
            assert_eq!(profiles(&mut keys).unwrap(), Some((3, 4)));
            super::super::activate(&mut keys, 0, false).unwrap();
            assert_eq!(keys.sent(), [5, 23, 7, 5]);
            let mut corrupt = [0; 128];
            corrupt[..4].copy_from_slice(&[0xd0, 0xda, 5, 0x88]);
            assert!(
                wire.payload(&corrupt, Command::V1Active as u8)
                    .unwrap()
                    .is_err()
            );
        }
    }
}
