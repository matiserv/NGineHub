use std::collections::BTreeMap;

use ngine_core::{
    config::Rgb,
    device::{Error, Setting, Settings, Storage, Value},
};

use crate::{
    catalog,
    parts::VID,
    protocols::{
        Family,
        fake::{Fake, Memory},
        link::{Address, Link},
        write,
    },
};

/// Odpowiedzi na pytania i miejsca, w które trafiają zmiany.
struct Headset {
    replies: BTreeMap<[u8; 2], Vec<u8>>,
    /// Zmiana, pytanie z jej wynikiem i miejsce w odpowiedzi.
    targets: &'static [([u8; 2], [u8; 2], usize)],
}

impl Memory for Headset {
    fn answer(&mut self, command: &[u8]) -> Option<Vec<u8>> {
        let key = [command[0], command[1]];
        if let Some(reply) = self.replies.get(&key) {
            return Some(reply.clone());
        }
        let (_, question, at) = self.targets.iter().find(|(change, ..)| *change == key)?;
        let reply = self.replies.get_mut(question)?;
        let length = reply.len() - at;
        reply[*at..].copy_from_slice(&command[4..4 + length]);
        Some(vec![])
    }
}

fn pelta() -> Fake<Headset> {
    Fake::new(Headset {
        replies: BTreeMap::from([
            // Pierwszy bajt to także odpowiedź na pytanie o połączenie.
            ([0x12, 0x00], vec![1]),
            ([0x12, 0x07], vec![5, 80, 20, 1]),
            ([0x12, 0x13], vec![1]),
            ([0x12, 0x03], vec![1, 100, 255, 0, 0]),
            (
                [0x12, 0x21],
                vec![1, 12, 12, 12, 12, 12, 12, 12, 12, 12, 12],
            ),
            ([0x12, 0x24], vec![0]),
            ([0x12, 0x19], vec![10]),
            ([0x41, 0x20], vec![0]),
            ([0x12, 0x28], vec![1]),
        ]),
        targets: &[
            ([0x51, 0x10], [0x12, 0x13], 0),
            ([0x51, 0x28], [0x12, 0x03], 0),
            ([0x41, 0x04], [0x12, 0x21], 1),
            ([0x41, 0x11], [0x12, 0x24], 0),
            ([0x61, 0x11], [0x12, 0x19], 0),
            ([0x41, 0x02], [0x41, 0x20], 0),
        ],
    })
}

fn pelta_core() -> Fake<Headset> {
    Fake::new(Headset {
        replies: BTreeMap::from([
            ([0x12, 0x00], vec![1, 0, 0, 4, 2]),
            ([0x12, 0x22], vec![1]),
            ([0x12, 0x23], vec![13]),
            ([0x12, 0x30], vec![1]),
            ([0x12, 0x31], vec![2, 50, 0, 255, 0]),
        ]),
        targets: &[
            ([0x51, 0x22], [0x12, 0x22], 0),
            ([0x51, 0x23], [0x12, 0x23], 0),
            ([0x51, 0x30], [0x12, 0x30], 0),
        ],
    })
}

const HEADSET: Address = Address {
    report: 0xcc,
    wireless: true,
};
const PELTA: u16 = 0x1b84;
const PELTA_CORE: u16 = 0x1d62;

fn family(pid: u16) -> &'static dyn Family {
    catalog::find(VID, pid).unwrap().family().unwrap()
}

fn read(pid: u16, fake: &mut Fake<Headset>) -> Result<Settings, Error> {
    let mut link = Link {
        port: fake,
        address: HEADSET,
    };
    family(pid).read(&mut link, None)
}

fn save(pid: u16, fake: &mut Fake<Headset>, changes: &[(Setting, Value)]) -> Settings {
    let before = read(pid, fake).unwrap();
    let after = changes
        .iter()
        .fold(before.clone(), |mut draft, (setting, value)| {
            assert!(draft.set(*setting, *value), "{setting:?}");
            family(pid).reshape(*setting, draft)
        });
    fake.sent.clear();
    let mut link = Link {
        port: fake,
        address: HEADSET,
    };
    write(family(pid), &mut link, &before, &after).unwrap()
}

#[test]
fn headsets_never_promise_that_settings_stay() {
    let settings = read(PELTA, &mut pelta()).unwrap();
    assert_eq!(settings.storage, Storage::UntilReconnected);
    assert_eq!(settings.battery_percent, Some(80));
    // Wyłączony odsłuch to zero, choć słuchawki pamiętają poziom.
    assert_eq!(settings.number(Setting::Sidetone), Some(0));
    assert_eq!(settings.number(Setting::EqualiserBand(32)), Some(12));
}

#[test]
fn a_switched_off_headset_is_asleep() {
    let mut fake = pelta();
    fake.memory.replies.insert([0x12, 0x00], vec![0]);
    assert_eq!(read(PELTA, &mut fake), Err(Error::Asleep));
}

#[test]
fn first_generation_changes_are_sent_once_and_without_a_save() {
    let mut fake = pelta();
    let changes = [
        (Setting::Sidetone, Value::Number(5)),
        (Setting::EqualiserBand(1000), Value::Number(20)),
        (Setting::MicrophoneNoiseReduction, Value::Toggle(true)),
    ];
    let saved = save(PELTA, &mut fake, &changes);
    assert_eq!(saved.number(Setting::Sidetone), Some(5));
    let keys: Vec<_> = fake.changes().iter().map(|c| [c[0], c[1]]).collect();
    let expected = [[0x41, 0x04], [0x61, 0x11], [0x41, 0x11], [0x41, 0x02]];
    assert_eq!(keys, expected);
}

#[test]
fn turning_the_light_off_keeps_the_effect_in_the_headset() {
    let mut fake = pelta();
    save(PELTA, &mut fake, &[(Setting::Effect, Value::Number(0))]);
    assert_eq!(fake.changes().len(), 1);
    assert_eq!(fake.memory.replies[&[0x12, 0x03]], [1, 100, 255, 0, 0]);
}

#[test]
fn the_second_generation_uses_its_own_commands() {
    let mut fake = pelta_core();
    let settings = read(PELTA_CORE, &mut fake).unwrap();
    assert_eq!(settings.number(Setting::Effect), Some(2));
    assert_eq!(settings.colour(Setting::Colour(1)), Some(Rgb(0, 255, 0)));
    assert_eq!(settings.number(Setting::Sidetone), Some(13));
    assert_eq!(settings.battery_percent, None);

    save(
        PELTA_CORE,
        &mut fake,
        &[(Setting::Sidetone, Value::Number(0))],
    );
    let sent = fake.changes();
    assert_eq!(sent.len(), 1);
    assert_eq!(sent[0][..5], [0x51, 0x22, 0, 0, 0]);
}
