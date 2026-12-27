//! Pakiety z pliku pcap albo pcapng. Czytamy je po kolei z dowolnego `Read`:
//! bez cofania, bez znanej długości i zawsze do tego samego bufora.
//! Uszkodzony albo ucięty plik kończy odczyt, a wcześniejsze pakiety zostają.

use std::io::{self, Read};

use crate::trace::Moment;

/// Tyle bajtów pakietu wystarcza na nagłówek i najdłuższy opis USB. Dalszy
/// ciąg to dźwięk, obraz albo pliki, więc go pomijamy.
const KEPT: usize = 66 << 10;
const MAX_FRAMES: u64 = 50_000_000;

const SECTION: u32 = 0x0a0d_0d0a;
const INTERFACE: u32 = 1;
const OLD_PACKET: u32 = 2;
const SIMPLE_PACKET: u32 = 3;
const PACKET: u32 = 6;
/// Mikrosekundy, gdy plik nie podaje inaczej.
const USUAL: u8 = 6;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Order {
    Little,
    Big,
}

impl Order {
    pub fn u16(self, data: &[u8], at: usize) -> Option<u16> {
        let bytes = part(data, at)?;
        Some(match self {
            Self::Little => u16::from_le_bytes(bytes),
            Self::Big => u16::from_be_bytes(bytes),
        })
    }

    pub fn u32(self, data: &[u8], at: usize) -> Option<u32> {
        let bytes = part(data, at)?;
        Some(match self {
            Self::Little => u32::from_le_bytes(bytes),
            Self::Big => u32::from_be_bytes(bytes),
        })
    }

    pub fn u64(self, data: &[u8], at: usize) -> Option<u64> {
        let bytes = part(data, at)?;
        Some(match self {
            Self::Little => u64::from_le_bytes(bytes),
            Self::Big => u64::from_be_bytes(bytes),
        })
    }
}

pub(super) fn part<const N: usize>(data: &[u8], at: usize) -> Option<[u8; N]> {
    data.get(at..)?.first_chunk().copied()
}

/// Czym zrobiono nagranie, czyli jaki nagłówek stoi przed danymi.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Tool {
    UsbPcap,
    /// usbmon z nagłówkiem tej długości.
    Usbmon(usize),
}

impl Tool {
    fn of(link: u32) -> Option<Self> {
        match link {
            249 => Some(Self::UsbPcap),
            189 => Some(Self::Usbmon(48)),
            220 => Some(Self::Usbmon(64)),
            _ => None,
        }
    }

    pub fn name(self) -> &'static str {
        match self {
            Self::UsbPcap => "usbpcap",
            Self::Usbmon(_) => "usbmon",
        }
    }
}

#[derive(Clone, Copy, Debug)]
pub(super) struct Frame<'a> {
    pub source: u64,
    pub at: Moment,
    pub tool: Tool,
    pub order: Order,
    pub data: &'a [u8],
}

/// Źródło jednego rodzaju pakietów. pcapng może mieć ich kilka.
#[derive(Clone, Copy, Debug)]
struct Channel {
    /// Numer bloku IDB w całym pliku. Numery interfejsów powtarzają się w sekcjach.
    source: u64,
    /// `None` dla sieci i innych nagrań, które nie są z USB.
    tool: Option<Tool>,
    /// Ułamek sekundy: 6 to 10^-6, a z najwyższym bitem 2^-n.
    unit: u8,
}

impl Channel {
    fn moment(self, ticks: u64) -> Moment {
        let ticks = u128::from(ticks) * 1_000_000;
        let power = u32::from(self.unit & 0x7f);
        let time = if self.unit & 0x80 != 0 {
            ticks >> power
        } else {
            10u128.checked_pow(power).map_or(0, |unit| ticks / unit)
        };
        Moment::try_from(time).unwrap_or(Moment::MAX)
    }
}

enum Format {
    /// Zwykły pcap ma jeden rodzaj pakietów w całym pliku.
    Plain(Channel),
    Blocks(Vec<Channel>),
}

pub(super) struct Frames<R> {
    source: R,
    order: Order,
    format: Format,
    buffer: Vec<u8>,
    count: u64,
    /// Plik urwał się w środku pakietu albo dalej nie da się go odczytać.
    pub cut: bool,
}

/// `None` na końcu danych i przy każdym błędzie odczytu.
fn take<const N: usize>(source: &mut impl Read) -> Option<[u8; N]> {
    let mut bytes = [0; N];
    source.read_exact(&mut bytes).ok()?;
    Some(bytes)
}

fn skip(source: &mut impl Read, count: u64) -> Option<()> {
    let skipped = io::copy(&mut source.by_ref().take(count), &mut io::sink());
    (skipped.ok()? == count).then_some(())
}

impl<R: Read> Frames<R> {
    /// `None`, gdy to nie jest nagranie pcap ani pcapng.
    pub fn new(mut source: R) -> Option<Self> {
        let magic: [u8; 4] = take(&mut source)?;
        let (order, format) = match (u32::from_le_bytes(magic), u32::from_be_bytes(magic)) {
            (SECTION, _) => {
                let head: [u8; 8] = take(&mut source)?;
                let (order, rest) = section(&head)?;
                skip(&mut source, rest)?;
                (order, Format::Blocks(Vec::new()))
            }
            (little, big) => {
                let units = |magic| match magic {
                    0xa1b2_c3d4 => Some(USUAL),
                    0xa1b2_3c4d => Some(9),
                    _ => None,
                };
                let (order, unit) = match (units(little), units(big)) {
                    (Some(unit), _) => (Order::Little, unit),
                    (_, Some(unit)) => (Order::Big, unit),
                    _ => return None,
                };
                let head: [u8; 20] = take(&mut source)?;
                // Najwyższe bity opisują sumę kontrolną sieci.
                let tool = Tool::of(order.u32(&head, 16)? & 0x0fff_ffff);
                (
                    order,
                    Format::Plain(Channel {
                        source: 0,
                        tool,
                        unit,
                    }),
                )
            }
        };
        Some(Self {
            source,
            order,
            format,
            buffer: Vec::new(),
            count: 0,
            cut: false,
        })
    }

    /// Następny pakiet USB. Inne rodzaje są pominięte.
    pub fn next(&mut self) -> Option<Frame<'_>> {
        loop {
            if self.count == MAX_FRAMES {
                self.cut = true;
            }
            if self.cut {
                return None;
            }
            // Koniec między pakietami jest zwykłym końcem pliku.
            let mut first = [0];
            match self.source.read(&mut first) {
                Ok(0) => return None,
                Err(error) if error.kind() == io::ErrorKind::Interrupted => continue,
                Err(_) => {
                    self.cut = true;
                    return None;
                }
                Ok(_) => self.count += 1,
            }
            let found = match self.format {
                Format::Plain(channel) => self.plain(first[0], channel),
                Format::Blocks(_) => self.block(first[0]),
            };
            match found {
                Some(Some((at, tool, source))) => {
                    return Some(Frame {
                        source,
                        at,
                        tool,
                        order: self.order,
                        data: &self.buffer,
                    });
                }
                Some(None) => {}
                None => self.cut = true,
            }
        }
    }

    /// Wczytuje dane pakietu do bufora i przechodzi za `whole` bajtów.
    fn load(&mut self, length: u64, whole: u64) -> Option<()> {
        self.buffer.clear();
        let kept = length.min(KEPT as u64);
        let mut source = self.source.by_ref().take(kept);
        if (source.read_to_end(&mut self.buffer).ok()? as u64) < kept {
            return None;
        }
        skip(&mut self.source, whole.checked_sub(kept)?)
    }

    /// Zewnętrzne `None` oznacza uszkodzony plik, wewnętrzne pominięty pakiet.
    fn plain(&mut self, first: u8, channel: Channel) -> Option<Option<(Moment, Tool, u64)>> {
        let rest: [u8; 15] = take(&mut self.source)?;
        let mut head = [first; 16];
        head[1..].copy_from_slice(&rest);
        let [seconds, part, length] = [0, 4, 8].map(|at| self.order.u32(&head, at));
        let (seconds, length) = (u64::from(seconds?), u64::from(length?));
        let Some(tool) = channel.tool else {
            skip(&mut self.source, length)?;
            return Some(None);
        };
        self.load(length, length)?;
        let at = seconds * 1_000_000 + channel.moment(part?.into());
        Some(Some((at, tool, channel.source)))
    }

    fn block(&mut self, first: u8) -> Option<Option<(Moment, Tool, u64)>> {
        let rest: [u8; 7] = take(&mut self.source)?;
        let mut head = [first; 8];
        head[1..].copy_from_slice(&rest);
        let kind = self.order.u32(&head, 0)?;
        if kind == SECTION {
            // Nowa sekcja może mieć inną kolejność bajtów i własne źródła.
            let mark: [u8; 4] = take(&mut self.source)?;
            let mut start = [0; 8];
            start[..4].copy_from_slice(&head[4..]);
            start[4..].copy_from_slice(&mark);
            let (order, rest) = section(&start)?;
            self.order = order;
            self.format = Format::Blocks(Vec::new());
            skip(&mut self.source, rest)?;
            return Some(None);
        }
        let total = self.order.u32(&head, 4)?;
        if total < 12 || !total.is_multiple_of(4) {
            return None;
        }
        // Typ i dwie długości są poza treścią bloku.
        let body = u64::from(total) - 12;
        let found = match kind {
            INTERFACE => {
                self.load(body, body)?;
                self.channel()?;
                None
            }
            PACKET | OLD_PACKET => {
                let start: [u8; 20] = take(&mut self.source)?;
                let number = match kind {
                    PACKET => self.order.u32(&start, 0)?,
                    _ => self.order.u16(&start, 0)?.into(),
                };
                let [high, low, length] = [4, 8, 12].map(|at| self.order.u32(&start, at));
                let ticks = u64::from(high?) << 32 | u64::from(low?);
                self.packet(number, Some(ticks), length?.into(), body.checked_sub(20)?)?
            }
            SIMPLE_PACKET => {
                let start: [u8; 4] = take(&mut self.source)?;
                let rest = body.checked_sub(4)?;
                let length = u64::from(self.order.u32(&start, 0)?).min(rest);
                self.packet(0, None, length, rest)?
            }
            _ => {
                skip(&mut self.source, body)?;
                None
            }
        };
        let end: [u8; 4] = take(&mut self.source)?;
        (self.order.u32(&end, 0)? == total).then_some(found)
    }

    fn packet(
        &mut self,
        number: u32,
        ticks: Option<u64>,
        length: u64,
        rest: u64,
    ) -> Option<Option<(Moment, Tool, u64)>> {
        let Format::Blocks(channels) = &self.format else {
            return None;
        };
        let channel = *channels.get(number as usize)?;
        let Some(tool) = channel.tool else {
            skip(&mut self.source, rest)?;
            return Some(None);
        };
        self.load(length, rest)?;
        Some(Some((
            ticks.map_or(0, |ticks| channel.moment(ticks)),
            tool,
            channel.source,
        )))
    }

    /// Opis źródła z bufora: rodzaj pakietów i jednostka czasu.
    fn channel(&mut self) -> Option<()> {
        const RESOLUTION: u16 = 9;
        let link = self.order.u16(&self.buffer, 0)?;
        let mut channel = Channel {
            source: self.count,
            tool: Tool::of(link.into()),
            unit: USUAL,
        };
        let mut at = 8;
        while let (Some(code), Some(length)) = (
            self.order.u16(&self.buffer, at),
            self.order.u16(&self.buffer, at + 2),
        ) {
            if code == 0 {
                break;
            }
            if code == RESOLUTION && length == 1 {
                channel.unit = *self.buffer.get(at + 4)?;
            }
            at += 4 + usize::from(length).next_multiple_of(4);
        }
        let Format::Blocks(channels) = &mut self.format else {
            return None;
        };
        // Prawdziwe nagranie ma ich najwyżej kilkanaście.
        if channels.len() == 256 {
            return None;
        }
        channels.push(channel);
        Some(())
    }
}

/// Kolejność bajtów i reszta nagłówka sekcji. Długość stoi przed znacznikiem,
/// z którego dopiero wiadomo, jak ją czytać.
fn section(start: &[u8; 8]) -> Option<(Order, u64)> {
    const MARK: u32 = 0x1a2b_3c4d;
    let orders = [Order::Little, Order::Big];
    let order = orders
        .into_iter()
        .find(|order| order.u32(start, 4) == Some(MARK))?;
    let total = order.u32(start, 0)?;
    // Typ, długość i znacznik są już przeczytane.
    (total >= 28 && total.is_multiple_of(4)).then(|| (order, u64::from(total) - 12))
}
