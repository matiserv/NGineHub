//! Myszy, z których czytamy tylko baterię. Źródła numerów i formatów są
//! w docs/review-aim.md.

use super::{
    Link::{self, Cable, Receiver},
    Model,
    Protocol::{self, VaxeeBattery},
    mouse, named,
};
use crate::protocols::mice::MouseBattery::{self, *};

const MCHOSE: u16 = 0x3837;
/// Drugi numer MCHOSE, serie L7, M7, A7 i K7.
const MCHOSE_FIRST: u16 = 0x5253;
const MCHOSE_V3: &str = "MCHOSE A7 V3, A5 V3, K7 V2";
const ATK: u16 = 0x373b;
const VAXEE: u16 = 0x3057;
/// Numery producentów układów. Używa ich wiele marek.
const TELINK: u16 = 0x248a;
const NORDIC: u16 = 0x1915;
const PIXART: u16 = 0x093a;

const L7_RADIO: MouseBattery = Telink {
    mouse: 0xff4e,
    radio: true,
};
const L7_CABLE: MouseBattery = Telink {
    mouse: 0xff4e,
    radio: false,
};
const SORA_RADIO: MouseBattery = SoraV2 {
    radio: true,
    full: false,
};
const SORA_CABLE: MouseBattery = SoraV2 {
    radio: false,
    full: false,
};
const PM1_RADIO: MouseBattery = SoraV2 {
    radio: true,
    full: true,
};
const PM1_CABLE: MouseBattery = SoraV2 {
    radio: false,
    full: true,
};

const fn battery(pair: (u16, u16), name: &'static str, link: Link, kind: MouseBattery) -> Model {
    mouse(pair, name, link, Protocol::MouseBattery(kind))
}

const fn vaxee(pid: u16, name: &'static str, link: Link) -> Model {
    mouse((VAXEE, pid), name, link, VaxeeBattery)
}

/// Odbiornik odpowiada dopiero po pytaniu o listę sparowanych myszy, a my
/// wysyłamy tylko pytania o baterię.
const fn darmoshark_receiver(pid: u16, name: &'static str) -> Model {
    mouse((TELINK, pid), name, Receiver, Protocol::RecognisedOnly)
}

#[rustfmt::skip]
pub static MODELS: &[Model] = &[
    battery((MCHOSE_FIRST, 0x1020), "MCHOSE L7, M7, A7, K7", Receiver, Mchose),
    battery((MCHOSE_FIRST, 0x0031), "MCHOSE M7 Ultra", Cable, Mchose),
    battery((MCHOSE, 0x1001), "MCHOSE K7 Ultra", Receiver, Mchose),
    battery((MCHOSE, 0x100a), "MCHOSE A7 V2, A5 V2", Receiver, Mchose),
    battery((MCHOSE, 0x100b), "MCHOSE A7 V2, A5 V2", Receiver, Mchose),
    battery((MCHOSE, 0x100c), "MCHOSE A7 V2, A5 V2", Receiver, Mchose),
    battery((MCHOSE, 0x4015), "MCHOSE L7 Pro+", Cable, Mchose),
    battery((MCHOSE, 0x4018), "MCHOSE A7 V2 Pro", Cable, Mchose),
    battery((MCHOSE, 0x4019), "MCHOSE A7 V2 Ultra", Cable, Mchose),
    battery((MCHOSE, 0x4021), "MCHOSE A7 V2 Ultra+", Cable, Mchose),
    battery((MCHOSE, 0x4023), "MCHOSE A7 V2 Pro+", Cable, Mchose),
    battery((MCHOSE, 0x1014), MCHOSE_V3, Receiver, MchoseInfo),
    battery((MCHOSE, 0x1016), MCHOSE_V3, Receiver, MchoseInfo),
    battery((MCHOSE, 0x1018), MCHOSE_V3, Receiver, MchoseInfo),
    battery((MCHOSE, 0x102c), MCHOSE_V3, Receiver, MchoseInfo),
    battery((MCHOSE, 0x102d), MCHOSE_V3, Receiver, MchoseInfo),
    battery((MCHOSE, 0x4026), MCHOSE_V3, Cable, MchoseInfo),
    battery((MCHOSE, 0x4027), MCHOSE_V3, Cable, MchoseInfo),
    battery((MCHOSE, 0x4028), MCHOSE_V3, Cable, MchoseInfo),
    battery((MCHOSE, 0x4029), MCHOSE_V3, Cable, MchoseInfo),
    battery((MCHOSE, 0x402a), MCHOSE_V3, Cable, MchoseInfo),
    battery((MCHOSE, 0x4030), MCHOSE_V3, Cable, MchoseInfo),
    battery((MCHOSE, 0x4031), MCHOSE_V3, Cable, MchoseInfo),
    battery((MCHOSE, 0x4032), MCHOSE_V3, Cable, MchoseInfo),
    battery((MCHOSE, 0x4033), MCHOSE_V3, Cable, MchoseInfo),
    battery((MCHOSE, 0x4034), MCHOSE_V3, Cable, MchoseInfo),
    battery((MCHOSE, 0x4035), MCHOSE_V3, Cable, MchoseInfo),
    battery((MCHOSE, 0x4036), MCHOSE_V3, Cable, MchoseInfo),
    battery((MCHOSE, 0x4037), MCHOSE_V3, Cable, MchoseInfo),
    battery((MCHOSE, 0x4038), MCHOSE_V3, Cable, MchoseInfo),

    vaxee(0x0005, "VAXEE Wireless", Receiver),
    vaxee(0x1001, "VAXEE Wireless", Receiver),
    vaxee(0x1002, "VAXEE Wireless", Receiver),
    vaxee(0x2002, "VAXEE Wireless", Receiver),
    vaxee(0x1003, "VAXEE XE Wireless", Cable),
    vaxee(0x1004, "ZYGEN NP-01S Wireless", Cable),
    vaxee(0x1005, "VAXEE AX Wireless", Cable),
    vaxee(0x1006, "ZYGEN NP-01 Wireless", Cable),
    vaxee(0x1007, "VAXEE XE-S Wireless", Cable),
    vaxee(0x1008, "VAXEE XE-S-L Wireless", Cable),
    vaxee(0x1009, "VAXEE x Ninjutso Sora Wireless", Cable),
    vaxee(0x1011, "ZYGEN NP-01S V2 Wireless", Cable),
    vaxee(0x1012, "VAXEE XE V2 Wireless", Cable),
    vaxee(0x1013, "ZYGEN NP-01S Ergo Wireless", Cable),
    vaxee(0x1014, "ZYGEN NP-01S V3 Wireless", Cable),
    vaxee(0x1015, "ZYGEN NP-01 Ergo Wireless", Cable),

    battery((0x249a, 0x5c2f), "AJAZZ AJ179 V2", Receiver, Aj179 { radio: true }),
    battery((TELINK, 0x5c2e), "AJAZZ AJ179 V2", Cable, Aj179 { radio: false }),
    battery((TELINK, 0x5d2e), "AJAZZ AJ179 V2", Cable, Aj179 { radio: false }),
    battery((TELINK, 0x5e2e), "AJAZZ AJ179 V2", Cable, Aj179 { radio: false }),
    battery((0x089d, 0x062f), "AULA SC580", Receiver, Sc580),
    battery((0x088d, 0x062e), "AULA SC580", Cable, Sc580),
    battery((ATK, 0x1216), "VXE R1 NK, ATK NearLink", Receiver, BitMouse { radio: true, zero: false }),
    battery((ATK, 0x1155), "ATK ZERO", Receiver, BitMouse { radio: true, zero: true }),
    battery((ATK, 0x124f), "ATK ZERO", Receiver, BitMouse { radio: true, zero: true }),
    battery((ATK, 0x1154), "ATK ZERO", Cable, BitMouse { radio: false, zero: true }),
    named((TELINK, 0xff4c), "Machenike L7", "l7 mix", Receiver, Protocol::MouseBattery(L7_RADIO)),
    named((TELINK, 0xff4e), "Machenike L7", "l7 mix", Cable, Protocol::MouseBattery(L7_CABLE)),
    battery((TELINK, 0xff12), "Darmoshark M3", Cable, Telink { mouse: 0xff12, radio: false }),
    battery((TELINK, 0xff18), "Darmoshark M3S", Cable, Telink { mouse: 0xff18, radio: false }),
    darmoshark_receiver(0xff30, "Darmoshark M3"),
    darmoshark_receiver(0xff31, "Darmoshark M3S"),
    battery((NORDIC, 0x0723), "Darmoshark N5, M3S Pro", Receiver, Nordic),
    battery((NORDIC, 0xae1c), "Ninjutso Sora V2", Receiver, SORA_RADIO),
    battery((NORDIC, 0xae11), "Ninjutso Sora V2", Cable, SORA_CABLE),
    battery((PIXART, 0xeb01), "Ninjutso Ten", Receiver, Ten),
    battery((PIXART, 0xe020), "Ninjutso Ten", Cable, Ten),
    battery((NORDIC, 0xac1c), "Sprime PM1", Receiver, PM1_RADIO),
    battery((NORDIC, 0xac11), "Sprime PM1", Cable, PM1_CABLE),
    battery((NORDIC, 0xac12), "Sprime PM1", Cable, PM1_CABLE),
    battery((NORDIC, 0xac13), "Sprime PM1", Cable, PM1_CABLE),
    battery((0x04a5, 0x8006), "ZOWIE EC-CW", Receiver, Zowie),
    battery((0x04a5, 0x8005), "ZOWIE EC-CW", Cable, Zowie),
];
