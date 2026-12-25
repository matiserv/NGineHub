//! Każda lista PID opisuje konkretną cechę protokołu USB. Wersje
//! przewodowe i odbiorniki mają oddzielne wpisy. Źródła w docs/razer-settings.md.
use super::{Collection, Feature, Model, Polling};
use Collection::*;

impl Model {
    pub fn from_pid(pid: u16) -> Option<Self> {
        let mouse = |max_dpi, transaction| Self {
            feature: Feature::Mouse { max_dpi },
            transaction,
            polling: Polling::for_mouse(pid, transaction),
            collection: match pid {
                0x00e7 | 0x00e8 => NagaV3,
                0x0032 | 0x0034 | 0x0040 | 0x0048 | 0x004f | 0x0054 | 0x005b | 0x005e | 0x0062
                | 0x0077 | 0x0080 | 0x0083 | 0x0094 | 0x009a | 0x009c | 0x009e | 0x009f
                | 0x00a1 | 0x00a5 | 0x00a6 | 0x00b2 | 0x00b4 | 0x00b6 | 0x00b7 | 0x00b8
                | 0x00be | 0x00bf | 0x00c0 | 0x00c1 | 0x00c2 | 0x00c3 | 0x00c4 | 0x00c5
                | 0x00c7 | 0x00c8 | 0x00d0 | 0x00d1 | 0x00d3 | 0x00d4 => Interface(0),
                0x0096 => Interface(3),
                0x0099 | 0x00cb => Consumer,
                _ => Mouse,
            },
            wait_ms: match pid {
                0x00e7 | 0x00e8 => 35,
                0x006f | 0x0070 | 0x0072 | 0x0073 | 0x0077 | 0x0080 | 0x0083 | 0x0086 | 0x0088
                | 0x0090 | 0x009a | 0x009c | 0x00a5 | 0x00a6 | 0x00a7 | 0x00a8 | 0x00af
                | 0x00b0 | 0x00b4 | 0x00b6 | 0x00b7 | 0x00b9 | 0x00be | 0x00bf | 0x00c0
                | 0x00c2 | 0x00c3 | 0x00c4 | 0x00c5 | 0x00c7 | 0x00c8 | 0x00cc | 0x00cd
                | 0x00d0 | 0x00d1 | 0x00d3 | 0x00d4 | 0x00d6 | 0x00d7 => 31,
                0x007a | 0x007b | 0x007c | 0x007d | 0x009e | 0x009f | 0x00b8 | 0x00c1 => 60,
                0x0062 | 0x0094 => 400,
                _ => 1,
            },
        };
        let keyboard = |collection| {
            let temporary = matches!(pid, 0x026b | 0x026c);
            Self {
                feature: Feature::Game {
                    storage: u8::from(!temporary),
                },
                transaction: if temporary { 0x1f } else { 0xff },
                polling: Polling::None,
                wait_ms: match pid {
                    0x025c | 0x0271 | 0x0290 | 0x0296 | 0x02ba | 0x02d2 | 0x02d5 => 5,
                    _ => 1,
                },
                collection,
            }
        };
        Some(match pid {
            0x0024 | 0x0025 | 0x006e | 0x0071 | 0x0098 => mouse(6400, 0xff),
            0x0032 | 0x0034 | 0x003e | 0x0040 | 0x0048 => mouse(8200, 0xff),
            0x0043 => mouse(10000, 0xff),
            0x0044 | 0x0045 | 0x0046 | 0x004c | 0x0053 | 0x0067 | 0x0078 | 0x0083 => {
                mouse(16000, 0xff)
            }
            0x004f | 0x005e => mouse(2000, 0xff),
            0x0050 | 0x0059 | 0x005a | 0x005c | 0x0060 | 0x0064 | 0x006f | 0x0070 | 0x0072
            | 0x0073 => mouse(16000, 0x3f),
            0x0054 => mouse(3500, 0xff),
            0x005b => mouse(5000, 0xff),
            0x0062 => mouse(7200, 0x1f),
            0x0065 => mouse(6400, 0x3f),
            0x006a | 0x006b => mouse(7200, 0xff),
            0x006c | 0x0077 | 0x0080 => mouse(16000, 0x1f),
            0x007a | 0x007b | 0x0091 => mouse(20000, 0xff),
            0x007c | 0x007d | 0x0084 => mouse(20000, 0x3f),
            0x0085 | 0x0086 | 0x0088 | 0x008d | 0x008f | 0x0090 => mouse(20000, 0x1f),
            0x008a | 0x00a3 => mouse(8500, 0xff),
            0x008c => mouse(8500, 0x3f),
            0x0094 | 0x0096 | 0x00b9 | 0x00d3 | 0x00d4 => mouse(18000, 0x1f),
            0x0099 | 0x00c4 | 0x00c5 => mouse(26000, 0x1f),
            0x009a => mouse(12000, 0x1f),
            0x009c => mouse(14000, 0x1f),
            0x009e | 0x009f | 0x00a5 | 0x00a6 | 0x00a7 | 0x00a8 | 0x00af | 0x00b0 | 0x00b2
            | 0x00b4 | 0x00b6 | 0x00b7 | 0x00b8 | 0x00c2 | 0x00c3 | 0x00c7 | 0x00c8 | 0x00d0
            | 0x00d1 => mouse(30000, 0x1f),
            0x00a1 => mouse(8500, 0x1f),
            0x00be | 0x00bf => mouse(45000, 0x1f),
            0x00e7 | 0x00e8 => mouse(50000, 0x1f),
            0x00c0 | 0x00c1 | 0x00cb | 0x00cc | 0x00cd | 0x00d6 | 0x00d7 => mouse(35000, 0x1f),
            // W V3 Pro pierwszy argument polecenia DPI wybiera konkretny
            // profil. Zwykła ścieżka ustawień myszy zapisałaby zawsze nr 1.
            0x00aa | 0x00ab => Self {
                feature: Feature::Onboard,
                transaction: 0x1f,
                polling: Polling::None,
                collection: Mouse,
                wait_ms: 35,
            },
            0x010d | 0x010e | 0x0118 | 0x011a | 0x011b | 0x011c | 0x0202 | 0x0203 | 0x0204
            | 0x0209 | 0x0211 | 0x0214 | 0x0216 | 0x0217 | 0x021a | 0x021e | 0x021f | 0x0221
            | 0x0226 | 0x0227 | 0x0228 | 0x022a | 0x022b | 0x022c | 0x0235 | 0x0237 | 0x023f
            | 0x0241 | 0x025e | 0x0294 | 0x02a2 => keyboard(Interface(1)),
            0x010f | 0x025c | 0x0269 => keyboard(Interface(2)),
            0x0243 | 0x0257 | 0x025a | 0x025d | 0x028f | 0x0290 | 0x0293 | 0x0296 | 0x02a1
            | 0x02a3 | 0x02d2 | 0x02d5 | 0x0a24 => keyboard(Keyboard),
            0x024e | 0x0258 | 0x0266 | 0x026b | 0x026c | 0x0271 | 0x0282 | 0x0292 | 0x0295
            | 0x0298 | 0x02a6 | 0x02a7 | 0x02d4 | 0x02d7 => keyboard(Consumer),
            0x0287 | 0x028d => keyboard(BlackWidowV4),
            0x02a5 => keyboard(Desktop),
            0x02b0 | 0x02b9 | 0x02ba | 0x02cf => keyboard(Interface(3)),
            _ => return None,
        })
    }

    pub fn stages(pid: u16) -> Option<Self> {
        let model = Self::from_pid(pid)?;
        let Feature::Mouse { max_dpi } = model.feature else {
            return None;
        };
        // Identyfikator transakcji dla tabeli może się różnić od DPI XY.
        let transaction = match pid {
            0x00e7 | 0x00e8 => 0x1f,
            0x0059 | 0x005a | 0x0060 | 0x0062 | 0x0065 | 0x006f | 0x0070 | 0x0078 | 0x007a
            | 0x007b | 0x007c | 0x007d | 0x0083 | 0x008a | 0x008c | 0x0091 | 0x0096 | 0x0099
            | 0x00a1 | 0x00a3 => 0xff,
            0x0077 | 0x0080 | 0x008f | 0x0090 | 0x0094 | 0x009a | 0x009c | 0x009e | 0x009f
            | 0x00a5 | 0x00a6 | 0x00a7 | 0x00a8 | 0x00af | 0x00b0 | 0x00b2 | 0x00b4 | 0x00b6
            | 0x00b7 | 0x00b8 | 0x00b9 | 0x00be | 0x00bf | 0x00c0 | 0x00c1 | 0x00c2 | 0x00c3
            | 0x00c4 | 0x00c5 | 0x00c7 | 0x00c8 | 0x00cb | 0x00cc | 0x00cd | 0x00d0 | 0x00d1
            | 0x00d3 | 0x00d4 | 0x00d6 | 0x00d7 => 0x1f,
            _ => return None,
        };
        Some(Self {
            feature: Feature::Stages { max_dpi },
            transaction,
            polling: Polling::None,
            ..model
        })
    }

    pub fn buttons(pid: u16) -> Option<Self> {
        use super::buttons::Layout;
        let layout = match pid {
            0x00aa | 0x00ab => Layout::BasiliskPro,
            0x00b9 => Layout::BasiliskX,
            0x00cb => Layout::Basilisk35K,
            0x00a8 => Layout::NagaV2,
            0x00e8 => Layout::NagaV3,
            _ => return None,
        };
        Some(Self {
            feature: Feature::Button {
                layout,
                slot: layout.slots()[0],
            },
            polling: Polling::None,
            transaction: 0x1f,
            ..Self::from_pid(pid)?
        })
    }
}

impl Polling {
    fn for_mouse(pid: u16, transaction: u8) -> Self {
        match pid {
            0x0046 | 0x004c => Self::None,
            0x0044 | 0x0045 => Self::Standard {
                read: 0xff,
                write: 0x3f,
            },
            0x006c => Self::Standard {
                read: 0xff,
                write: 0xff,
            },
            0x0086 | 0x0088 => Self::Standard {
                read: 0xff,
                write: 0x1f,
            },
            0x0091 | 0x00c3 => Self::Extended {
                save: 0xff,
                max: 8000,
            },
            0x009e => Self::Extended {
                save: 0x1f,
                max: 1000,
            },
            0x009f | 0x00b2 | 0x00be | 0x00bf | 0x00c1 => Self::Extended {
                save: 0x1f,
                max: 8000,
            },
            _ => Self::Standard {
                read: transaction,
                write: transaction,
            },
        }
    }

    pub fn supports_8k(self) -> bool {
        matches!(self, Self::Extended { max: 8000, .. })
    }

    pub(super) fn valid(self, hz: Option<u16>) -> bool {
        match hz {
            Some(125 | 500 | 1000) => self != Self::None,
            Some(2000 | 4000 | 8000) => self.supports_8k(),
            None => self == Self::None,
            _ => false,
        }
    }
}
