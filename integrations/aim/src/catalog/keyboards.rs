//! Klawiatury, z których czytamy tylko baterię. Źródła numerów i formatów są
//! w docs/review-aim.md.

use ngine_ui::DeviceKind;

use super::{
    Link::{self, Cable, Receiver},
    Model, Protocol, mouse,
};
use crate::protocols::keyboards::Keyboard::{self, *};

const CHERRY: u16 = 0x046a;
const ATK: u16 = 0x373b;

const fn keyboard(pair: (u16, u16), name: &'static str, link: Link, family: Keyboard) -> Model {
    Model {
        kind: DeviceKind::Keyboard,
        ..mouse(pair, name, link, Protocol::Keyboard(family))
    }
}

#[rustfmt::skip]
pub static MODELS: &[Model] = &[
    keyboard((CHERRY, 0x00ea), "CHERRY MX 3.0S Wireless", Receiver, Cherry),
    keyboard((CHERRY, 0x00e3), "CHERRY MX 3.0S Wireless", Cable, Cherry),
    keyboard((CHERRY, 0x01e4), "CHERRY PIXIU 75", Receiver, Cherry),
    keyboard((CHERRY, 0x01ac), "CHERRY MX 2.0S Wireless", Receiver, CherryMx2(false)),
    keyboard((CHERRY, 0x01e0), "CHERRY MX 2.0S WL Pro", Receiver, CherryMx2(true)),
    keyboard((CHERRY, 0x01de), "CHERRY MX 2.0S WL Pro", Cable, CherryMx2(true)),
    keyboard((ATK, 0x1242), "ATK A87 Ultra", Receiver, AtkReceiver),
    keyboard((ATK, 0x1241), "ATK A87 Ultra", Cable, AtkCable),
    keyboard((ATK, 0x1231), "ATK A87 Ultra", Cable, AtkOldCable),
    keyboard((0x413c, 0x211d), "Alienware Pro Wireless Keyboard", Receiver, Alienware),
];
