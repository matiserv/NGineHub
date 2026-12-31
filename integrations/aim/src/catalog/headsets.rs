//! Słuchawki, z których czytamy tylko baterię. Źródła numerów i formatów są
//! w docs/review-aim.md.

use ngine_ui::DeviceKind;

use super::{
    Link::{self, Cable, Receiver},
    Model, Protocol,
};
use crate::protocols::headsets::Media as Reply;
use crate::protocols::headsets::{
    Address::{Base, BehindDongle, OnUsb},
    Epos,
    Headset::{self, *},
    Stored::{Desktop, Vendor},
    Usage::{Any, Fifth, First},
};

const AUDEZE: u16 = 0x3329;
const HARMAN: u16 = 0x0ecb;
const SKULLCANDY: u16 = 0x34f0;
const DELL: u16 = 0x413c;
const MCHOSE: u16 = 0x3837;
const ATK: u16 = 0x373b;
const AULA: u16 = 0x38a6;
const GN: u16 = 0x0b0e;
const EPOS: u16 = 0x1395;
const FRACTAL: u16 = 0x36bc;
const SONY: u16 = 0x054c;
const POLY: u16 = 0x047f;

const LINK_370: Headset = Jabra(BehindDongle, First);
const LINK_390: Headset = Jabra(BehindDongle, Fifth);
const EVOLVE_75: Headset = Jabra(OnUsb, Any);
const ENGAGE_75: Headset = Jabra(Base, First);

const fn headset(
    (vid, pid): (u16, u16),
    name: &'static str,
    link: Link,
    headset: Headset,
) -> Model {
    Model {
        vid,
        pid,
        name,
        kind: DeviceKind::Headset,
        link,
        protocol: Protocol::Headset(headset),
        only_if_named: None,
    }
}

const fn named(word: &'static str, model: Model) -> Model {
    Model {
        only_if_named: Some(word),
        ..model
    }
}

/// Adapter odpowiada dopiero po otwarciu sesji, a my wysyłamy tylko pytania
/// o baterię.
const fn poly(pid: u16, name: &'static str) -> Model {
    Model {
        protocol: Protocol::RecognisedOnly,
        ..headset((POLY, pid), name, Receiver, Race)
    }
}

#[rustfmt::skip]
pub static MODELS: &[Model] = &[
    headset((AUDEZE, 0x4b19), "Audeze Maxwell", Receiver, Race),
    headset((AUDEZE, 0x4b18), "Audeze Maxwell", Receiver, Race),
    headset((AUDEZE, 0x4b1a), "Audeze Maxwell", Cable, Race),
    headset((AUDEZE, 0x4b1e), "Audeze Maxwell", Cable, Race),
    headset((AUDEZE, 0x4b29), "Audeze Maxwell 2", Receiver, Race),
    headset((AUDEZE, 0x4b28), "Audeze Maxwell 2", Receiver, Race),
    headset((AUDEZE, 0x4ba9), "Audeze Maxwell 2 ANC", Receiver, Race),
    headset((HARMAN, 0x20d9), "AKG N9 Hybrid", Receiver, Race),
    headset((SKULLCANDY, 0x3210), "Skullcandy PLYR", Receiver, Race),
    headset((SKULLCANDY, 0x5310), "Skullcandy Crusher PLYR 720", Receiver, Race),
    headset((DELL, 0xa529), "Alienware Pro Wireless Headset", Receiver, Race),
    headset((DELL, 0xa515), "Alienware AW920H", Receiver, Aw920h),

    headset((MCHOSE, 0x6045), "MCHOSE X9", Receiver, Media(Reply::Usual)),
    headset((MCHOSE, 0x600d), "MCHOSE V9 Turbo", Receiver, Media(Reply::Usual)),
    // Wspólny numer odbiorników C-Media, także innych marek.
    named("v9 pro", headset((0x291d, 0x385d), "MCHOSE V9 Pro", Receiver, Media(Reply::UnclearState))),
    headset((MCHOSE, 0x6011), "MCHOSE V9 Pro 2", Receiver, Mc),
    headset((MCHOSE, 0x6013), "MCHOSE R9", Receiver, Mc),
    headset((0x3142, 0x00c3), "FIFINE HT6", Receiver, Media(Reply::Usual)),
    headset((ATK, 0x1262), "ATK N9 V2 Ultimate", Receiver, Media(Reply::Usual)),
    headset((ATK, 0x12d4), "ATK N9 V2 Pro", Receiver, Media(Reply::Usual)),
    headset((ATK, 0x12d6), "ATK N9 V2 Ultra", Receiver, Media(Reply::Usual)),
    headset((AULA, 0x001f), "AULA A700", Receiver, Media(Reply::Usual)),
    named("a700", headset((AULA, 0x0001), "AULA A700", Receiver, Media(Reply::Usual))),
    headset((0x372e, 0x10bb), "VGN OMNISOUND", Receiver, Media(Reply::LevelOnly)),

    headset((HARMAN, 0x218d), "JBL Quantum 520 Wireless", Receiver, Quantum),
    headset((HARMAN, 0x218e), "JBL Quantum 520 Wireless", Cable, Quantum),
    headset((HARMAN, 0x21a7), "JBL Quantum 520X Wireless", Receiver, Quantum),
    headset((HARMAN, 0x21a9), "JBL Quantum 520X Wireless", Cable, Quantum),
    headset((HARMAN, 0x2125), "JBL Quantum 650 Wireless", Receiver, Quantum),
    headset((HARMAN, 0x2126), "JBL Quantum 650 Wireless", Cable, Quantum),
    headset((HARMAN, 0x213b), "JBL Quantum 650X Wireless", Receiver, Quantum),
    headset((HARMAN, 0x213d), "JBL Quantum 650X Wireless", Cable, Quantum),
    headset((HARMAN, 0x219a), "JBL Quantum 850 Wireless", Receiver, Quantum),
    headset((HARMAN, 0x219b), "JBL Quantum 850 Wireless", Cable, Quantum),
    headset((HARMAN, 0x2127), "JBL Quantum 950 Wireless", Receiver, Quantum),
    headset((HARMAN, 0x2128), "JBL Quantum 950 Wireless", Cable, Quantum),
    headset((HARMAN, 0x213e), "JBL Quantum 950X Wireless", Receiver, Quantum),
    headset((HARMAN, 0x2140), "JBL Quantum 950X Wireless", Cable, Quantum),
    headset((HARMAN, 0x206b), "JBL Quantum 350 Wireless", Receiver, QuantumStored(Desktop)),
    headset((HARMAN, 0x2115), "JBL Quantum 360 Wireless", Receiver, QuantumStored(Desktop)),
    headset((HARMAN, 0x205c), "JBL Quantum 610 Wireless", Receiver, QuantumStored(Vendor)),
    headset((HARMAN, 0x203e), "JBL Quantum 800", Receiver, QuantumStored(Vendor)),
    headset((HARMAN, 0x2069), "JBL Quantum 810 Wireless", Receiver, QuantumStored(Vendor)),
    headset((HARMAN, 0x2088), "JBL Quantum 910 Wireless", Receiver, QuantumStored(Vendor)),
    headset((HARMAN, 0x20a2), "JBL Quantum 910P Wireless", Receiver, QuantumStored(Vendor)),

    headset((GN, 0x245d), "Jabra Link 370", Receiver, LINK_370),
    headset((GN, 0x245e), "Jabra Link 370", Receiver, LINK_370),
    headset((GN, 0x24ae), "Jabra Link 370", Receiver, LINK_370),
    headset((GN, 0x24c7), "Jabra Link 380", Receiver, LINK_370),
    headset((GN, 0x24c8), "Jabra Link 380", Receiver, LINK_370),
    headset((GN, 0x24c9), "Jabra Link 380", Receiver, LINK_370),
    headset((GN, 0x24ca), "Jabra Link 380", Receiver, LINK_370),
    headset((GN, 0x2e50), "Jabra Link 390", Receiver, LINK_390),
    headset((GN, 0x2e51), "Jabra Link 390", Receiver, LINK_390),
    headset((GN, 0x2e56), "Jabra Link 390", Receiver, LINK_390),
    headset((GN, 0x2e57), "Jabra Link 390", Receiver, LINK_390),
    headset((GN, 0x2517), "Jabra Evolve2 65 Flex", Cable, Jabra(OnUsb, First)),
    headset((GN, 0x2518), "Jabra Evolve2 65 Flex", Cable, Jabra(OnUsb, First)),
    headset((GN, 0x2519), "Jabra Evolve2 65 Flex", Cable, Jabra(OnUsb, First)),
    headset((GN, 0x2546), "Jabra Evolve3 75", Cable, Jabra(OnUsb, Fifth)),
    headset((GN, 0x2547), "Jabra Evolve3 75", Cable, Jabra(OnUsb, Fifth)),
    headset((GN, 0x2548), "Jabra Evolve3 75", Cable, Jabra(OnUsb, Fifth)),
    headset((GN, 0x2465), "Jabra Evolve 75", Cable, EVOLVE_75),
    headset((GN, 0x2466), "Jabra Evolve 75", Cable, EVOLVE_75),
    headset((GN, 0x2467), "Jabra Evolve 75", Cable, EVOLVE_75),
    headset((GN, 0x246c), "Jabra Evolve 75", Cable, EVOLVE_75),
    headset((GN, 0x246d), "Jabra Evolve 75", Cable, EVOLVE_75),
    headset((GN, 0x246e), "Jabra Evolve 75", Cable, EVOLVE_75),
    headset((GN, 0x1110), "Jabra Engage 75", Receiver, ENGAGE_75),
    headset((GN, 0x1112), "Jabra Engage 75", Receiver, ENGAGE_75),
    headset((GN, 0x1113), "Jabra Engage 75", Receiver, ENGAGE_75),
    headset((GN, 0x111d), "Jabra Engage 75", Receiver, ENGAGE_75),
    headset((GN, 0x111e), "Jabra Engage 75", Receiver, ENGAGE_75),
    headset((GN, 0x111f), "Jabra Engage 75", Receiver, ENGAGE_75),
    headset((GN, 0x1120), "Jabra Engage 75", Receiver, ENGAGE_75),
    headset((GN, 0x1140), "Jabra Engage 75", Receiver, ENGAGE_75),
    headset((GN, 0x1141), "Jabra Engage 75", Receiver, ENGAGE_75),
    headset((GN, 0x1142), "Jabra Engage 75", Receiver, ENGAGE_75),
    headset((GN, 0x114a), "Jabra Engage 75", Receiver, ENGAGE_75),
    headset((GN, 0x114b), "Jabra Engage 75", Receiver, ENGAGE_75),
    headset((GN, 0x114c), "Jabra Engage 75", Receiver, ENGAGE_75),
    headset((GN, 0x114d), "Jabra Engage 75", Receiver, ENGAGE_75),

    headset((EPOS, 0x0303), "EPOS H3PRO Hybrid", Receiver, Headset::Epos(Epos::BehindDongle)),
    headset((EPOS, 0x0101), "EPOS H3PRO Hybrid", Cable, Headset::Epos(Epos::OnUsb)),
    headset((FRACTAL, 0x0001), "Fractal Design Scape", Receiver, Scape(true)),
    headset((FRACTAL, 0x2001), "Fractal Design Scape", Cable, Scape(false)),
    headset((0x35d8, 0x0133), "MOONDROP GM01 Pro", Receiver, Moondrop),
    headset((SONY, 0x0ebf), "Sony INZONE H5", Receiver, Inzone),
    headset((SONY, 0x0fa8), "Sony INZONE H9 II", Receiver, Inzone),
    headset((SONY, 0x0ec2), "Sony INZONE Buds", Receiver, InzoneBuds),
    headset((0x17ef, 0xa07d), "Lenovo Wireless VoIP Headset", Receiver, Voip),
    poly(0x02ee, "Poly BT600"),
    poly(0x02f7, "Poly BT600"),
    poly(0x02e6, "Poly BT700"),
];
