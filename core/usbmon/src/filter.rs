//! Filtr prywatności i zapis zdarzeń w formacie pcap. Reguły opisuje tabela
//! w `lib.rs`.
//!
//! Z odpowiedzi zostaje tylko to, o czym wiadomo z opisu HID, że należy do
//! producenta. To warunek konieczny, a nie wystarczający: drugi filtr
//! w NGineHub sprawdza jeszcze, czy dane wyglądają na odpowiedź.

use std::collections::HashMap;
use std::time::{SystemTime, UNIX_EPOCH};

use crate::abi::{PACKET, Packet, TO_COMPUTER, transfer};
use crate::device::{Device, Interface};
use crate::reports::Inputs;

/// 64 bajty nagłówka jądra przed danymi, `LINKTYPE_USB_LINUX_MMAPPED`.
const LINK: u32 = 220;
const LONGEST: u32 = 256 << 10;
const RECORD_HEADER: usize = 16;
/// Najwięcej żądań czekających na zakończenie. Zwykłe urządzenie ma ich
/// kilkanaście.
const PENDING: usize = 4096;

/// Początek pliku. Oznacza zarazem, że nagrywanie się zaczęło.
pub fn file_header() -> [u8; 24] {
    let mut header = [0; 24];
    header[..4].copy_from_slice(&0xa1b2_c3d4u32.to_ne_bytes());
    header[4..6].copy_from_slice(&2u16.to_ne_bytes());
    header[6..8].copy_from_slice(&4u16.to_ne_bytes());
    header[16..20].copy_from_slice(&LONGEST.to_ne_bytes());
    header[20..].copy_from_slice(&LINK.to_ne_bytes());
    header
}

/// Czego wolno się spodziewać w odpowiedzi na żądanie sterujące.
#[derive(Clone, Debug, PartialEq, Eq)]
enum Reply {
    LengthOnly,
    Whole,
    /// Raport wejściowy odczytany na żądanie: jego interfejs i numer.
    Input(u8, u8),
}

struct Pending {
    id: u64,
    endpoint: u8,
    reply: Reply,
}

struct Rule {
    address: u8,
    transfer: u8,
    interface: u8,
}

pub struct Filter {
    bus: u16,
    address: u8,
    interfaces: Vec<(Rules, Vec<Rule>)>,
    pending: HashMap<u64, Pending>,
    last: u64,
    device_commands: bool,
}

/// To, co z opisu interfejsu jest potrzebne w czasie nagrywania.
struct Rules {
    number: u8,
    inputs: Inputs,
    commands: bool,
    features: Vec<u8>,
}

impl Rules {
    fn new(interface: &Interface) -> Self {
        let reports = interface.reports.as_ref();
        let own = |id: &u8| reports.is_some_and(|reports| reports.is_vendor_feature(*id));
        Self {
            number: interface.number,
            inputs: interface.inputs(),
            commands: interface.takes_commands(),
            features: (0..=u8::MAX).filter(own).collect(),
        }
    }
}

impl Filter {
    pub fn new(device: &Device) -> Self {
        let interfaces = device.interfaces.iter().map(|interface| {
            let ends = interface.endpoints.iter().map(|end| Rule {
                address: end.address,
                // Numeracja usbmon różni się od tej w opisie endpointu.
                transfer: match end.transfer {
                    0 => transfer::CONTROL,
                    1 => transfer::ISOCHRONOUS,
                    2 => transfer::BULK,
                    _ => transfer::INTERRUPT,
                },
                interface: interface.number,
            });
            (Rules::new(interface), ends.collect())
        });
        Self {
            bus: device.bus,
            address: device.address,
            interfaces: interfaces.collect(),
            pending: HashMap::new(),
            last: 0,
            device_commands: !device.interfaces.is_empty()
                && device
                    .interfaces
                    .iter()
                    .all(|i| i.class != 3 || i.takes_commands()),
        }
    }

    /// Pierwsze pytanie o każde zdarzenie. Odrzuconych nigdzie nie kopiujemy.
    pub fn is_own(&self, packet: &Packet) -> bool {
        (packet.bus, packet.address) == (self.bus, self.address)
            && matches!(packet.kind, b'S' | b'C' | b'E')
            && matches!(
                packet.transfer,
                transfer::INTERRUPT | transfer::CONTROL | transfer::BULK
            )
            && (0..1_000_000).contains(&packet.micros)
    }

    /// Opisy, które jądro ma od podłączenia urządzenia, zapisane jak zwykłe
    /// odczyty na początku nagrania. Bez nich nikt, kto czyta sam strumień, nie
    /// wie, czyj to adres i co znaczą raporty. Urządzenia o nic nie pytamy,
    /// a tekstów, w tym numeru seryjnego, tu nie ma.
    ///
    /// `since` nie może być późniejsze od żadnego zdarzenia.
    pub fn introduce(&mut self, device: &Device, since: SystemTime, out: &mut Vec<u8>) {
        let mut all = vec![([0x80, 6, 0, 1, 0, 0], &device.identity[..])];
        all.push(([0x80, 6, 0, 2, 0, 0], &device.configuration));
        if device.identity.get(17).is_some_and(|count| *count > 1)
            && let Some(active) = device.configuration.get(5..6)
        {
            all.push(([0x80, 8, 0, 0, 0, 0], active));
        }
        for interface in &device.interfaces {
            // Opisu poprawionego przez sterownik nie podajemy jako własnego.
            if interface.reports.is_some() {
                all.push((
                    [0x81, 6, 0, 0x22, interface.number, 0],
                    &interface.descriptor,
                ));
            }
        }
        let since = since.duration_since(UNIX_EPOCH).unwrap_or_default();
        for ([kind, request, low, high, index, zero], data) in all {
            let Ok(length) = u16::try_from(data.len()) else {
                continue;
            };
            if data.is_empty() {
                continue;
            }
            let [short, long] = length.to_le_bytes();
            let asked = Packet {
                id: u64::MAX,
                kind: b'S',
                transfer: transfer::CONTROL,
                endpoint: TO_COMPUTER,
                address: self.address,
                bus: self.bus,
                data_flag: b'<',
                seconds: since.as_secs() as i64,
                micros: since.subsec_micros() as i32,
                length: length.into(),
                setup: [kind, request, low, high, index, zero, short, long],
                ..Packet::default()
            };
            self.write(&asked, &[], true, out);
            let answered = Packet {
                kind: b'C',
                setup_flag: b'-',
                data_flag: 0,
                captured: length.into(),
                setup: [0; 8],
                ..asked
            };
            self.write(&answered, data, true, out);
        }
    }

    /// Jądro mogło zgubić również zmianę konfiguracji. Do następnego otwarcia
    /// nie mamy wiarygodnej mapy interfejsów, niezależnie od wielkości porcji.
    pub fn gap(&mut self) {
        self.pending.clear();
        self.interfaces.clear();
        self.device_commands = false;
    }

    /// Lokalnie nie zmieściła się cała ramka. Wciąż znamy jej nagłówek.
    pub fn skipped(&mut self, packet: &Packet) {
        self.pending.clear();
        if packet.kind == b'S' && packet.transfer == transfer::CONTROL {
            if packet.setup_flag == 0 {
                self.follow_changes(&packet.setup);
            } else {
                self.gap();
            }
        }
    }

    /// Dopisuje zdarzenie do strumienia. `sure` to brak zgubionych zdarzeń
    /// w okolicy, więc odpowiedź na pewno należy do zapamiętanego żądania.
    pub fn write(&mut self, packet: &Packet, data: &[u8], sure: bool, out: &mut Vec<u8>) {
        if !sure {
            self.pending.clear();
        }
        let (id, keep) = match packet.kind {
            b'S' => self.submitted(packet, sure),
            _ => self.completed(packet, data),
        };
        let kept = if keep { data } else { &[] };
        let header = Packet {
            id,
            captured: kept.len() as u32,
            ..*packet
        };
        let sizes = [
            packet.seconds as u32,
            packet.micros as u32,
            (PACKET + kept.len()) as u32,
            (PACKET as u32).saturating_add(packet.captured.max(kept.len() as u32)),
        ];
        out.reserve(RECORD_HEADER + PACKET + kept.len());
        for value in sizes {
            out.extend(value.to_ne_bytes());
        }
        out.extend(header.to_bytes());
        out.extend(kept);
    }

    /// Najwięcej miejsca, jakie zajmie zdarzenie.
    pub fn size(data: usize) -> usize {
        RECORD_HEADER + PACKET + data
    }

    fn next(&mut self) -> u64 {
        self.last += 1;
        self.last
    }

    /// Numer nadajemy sami. Prawdziwy jest adresem w pamięci jądra, a do tego
    /// jądro używa go wielokrotnie.
    fn submitted(&mut self, packet: &Packet, sure: bool) -> (u64, bool) {
        let id = self.next();
        let control = packet.transfer == transfer::CONTROL;
        let known = control && packet.setup_flag == 0;
        let incoming = packet.endpoint & TO_COMPUTER != 0;
        let mut reply = Reply::LengthOnly;
        let mut keep = false;
        if known {
            self.follow_changes(&packet.setup);
            match incoming {
                true => reply = self.reply(&packet.setup),
                false => keep = self.is_command(&packet.setup),
            }
        } else if !control && !incoming {
            keep = self.rule(packet).is_some_and(|rules| rules.commands);
        }
        // Po przepełnieniu nie wiadomo, które zakończenie do którego żądania
        // należy.
        if sure {
            if self.pending.len() >= PENDING {
                let old = id.saturating_sub(PENDING as u64 / 2);
                self.pending.retain(|_, pending| pending.id > old);
            }
            let pending = Pending {
                id,
                endpoint: packet.endpoint,
                reply,
            };
            self.pending.insert(packet.id, pending);
        }
        (id, keep)
    }

    fn completed(&mut self, packet: &Packet, data: &[u8]) -> (u64, bool) {
        let pending = self
            .pending
            .remove(&packet.id)
            .filter(|pending| pending.endpoint == packet.endpoint);
        let id = match &pending {
            Some(pending) => pending.id,
            None => self.next(),
        };
        let answered = packet.kind == b'C' && packet.status == 0;
        if !answered || packet.endpoint & TO_COMPUTER == 0 {
            return (id, false);
        }
        let length = packet.length as usize;
        let keep = if packet.transfer == transfer::CONTROL {
            match pending.map(|pending| pending.reply) {
                Some(Reply::Whole) => true,
                Some(Reply::Input(interface, asked)) => {
                    self.rules(interface).is_some_and(|rules| {
                        let own = match rules.inputs {
                            Inputs::Numbered(_) => data.first() == Some(&asked),
                            _ => asked == 0,
                        };
                        own && rules.inputs.allow(data, length)
                    })
                }
                Some(Reply::LengthOnly) | None => false,
            }
        } else {
            self.rule(packet)
                .is_some_and(|rules| rules.inputs.allow(data, length))
        };
        (id, keep)
    }

    fn rules(&self, number: u8) -> Option<&Rules> {
        let mut rules = self.interfaces.iter().map(|(rules, _)| rules);
        rules.find(|rules| rules.number == number)
    }

    /// Nieznany endpoint nie ma reguł, więc nic z niego nie zostaje.
    fn rule(&self, packet: &Packet) -> Option<&Rules> {
        let mut ends = self.interfaces.iter().flat_map(|(_, ends)| ends);
        let end =
            ends.find(|end| (end.address, end.transfer) == (packet.endpoint, packet.transfer))?;
        self.rules(end.interface)
    }

    fn reply(&self, setup: &[u8; 8]) -> Reply {
        const DEVICE: u8 = 1;
        const CONFIGURATION: u8 = 2;
        const HID: u8 = 0x21;
        const REPORT: u8 = 0x22;
        let &[kind, request, low, high, interface, 0, _, _] = setup else {
            // Starszy bajt indeksu ma sens tylko przy językach tekstów.
            return Reply::LengthOnly;
        };
        match (kind, request, high) {
            // `GET_DESCRIPTOR`
            (0x80 | 0x81, 6, DEVICE | CONFIGURATION | HID | REPORT) => Reply::Whole,
            (0x80, 8, 0) if *setup == [0x80, 8, 0, 0, 0, 0, 1, 0] => Reply::Whole,
            // `GET_REPORT(Input)`
            (0xa1, 1, 1) => Reply::Input(interface, low),
            // `GET_REPORT(Feature)`
            (0xa1, 1, 3)
                if self
                    .rules(interface)
                    .is_some_and(|rules| rules.features.contains(&low)) =>
            {
                Reply::Whole
            }
            _ => Reply::LengthOnly,
        }
    }

    /// Dane wysyłane endpointem sterującym.
    fn is_command(&self, setup: &[u8; 8]) -> bool {
        match setup[0] {
            // Żądanie klasy do interfejsu, np. `SET_REPORT`.
            0x21 | 0x41 if setup[5] == 0 => {
                self.rules(setup[4]).is_some_and(|rules| rules.commands)
            }
            0x42 if setup[5] == 0 => self.interfaces.iter().any(|(rules, ends)| {
                rules.commands && ends.iter().any(|end| end.address == setup[4])
            }),
            0x40 => self.device_commands,
            _ => false,
        }
    }

    /// Po zmianie konfiguracji ten sam adres endpointu może należeć do czegoś
    /// innego, a opis sprzed zmiany przestaje obowiązywać.
    fn follow_changes(&mut self, setup: &[u8; 8]) {
        match *setup {
            // `SET_CONFIGURATION`
            [0x00, 9, ..] => self.gap(),
            // `SET_INTERFACE`, częste przy włączaniu dźwięku.
            [0x01, 11, _, _, number, ..] => {
                self.pending.clear();
                self.device_commands = false;
                self.interfaces.retain(|(rules, _)| rules.number != number);
            }
            _ => {}
        }
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use crate::device::tests::{COMPOSITE, plug};
    use crate::reports::tests::{BOOT_KEYBOARD, SINGLE, VENDOR_FEATURE_IN_MOUSE};

    pub fn event(kind: u8, transfer: u8, endpoint: u8, id: u64) -> Packet {
        Packet {
            id,
            kind,
            transfer,
            endpoint,
            address: 9,
            bus: 1,
            setup_flag: b'-',
            seconds: 1_700_000_000,
            micros: 250_000,
            ..Packet::default()
        }
    }

    pub fn setup(id: u64, setup: [u8; 8]) -> Packet {
        Packet {
            setup_flag: 0,
            setup,
            ..event(b'S', transfer::CONTROL, setup[0] & 0x80, id)
        }
    }

    /// Nagłówek z zapisu, dane i długość sprzed przycięcia.
    pub fn read(mut pcap: &[u8]) -> Vec<(Packet, Vec<u8>, usize)> {
        let mut found = Vec::new();
        while !pcap.is_empty() {
            let size =
                |at: usize| u32::from_ne_bytes(pcap[at..at + 4].try_into().unwrap()) as usize;
            let (kept, whole) = (size(8), size(12));
            let packet = Packet::from_bytes(pcap[16..16 + PACKET].try_into().unwrap());
            assert_eq!(size(0), packet.seconds as usize);
            assert_eq!(size(4), packet.micros as usize);
            assert_eq!(kept, PACKET + packet.captured as usize);
            let data = pcap[16 + PACKET..16 + kept].to_vec();
            found.push((packet, data, whole - PACKET));
            pcap = &pcap[16 + kept..];
        }
        found
    }

    struct Bench {
        filter: Filter,
        next: u64,
    }

    impl Bench {
        fn new() -> Self {
            let sys = tempfile::tempdir().unwrap();
            let mut parts = COMPOSITE.to_vec();
            parts.push((5, [3, 1, 2], VENDOR_FEATURE_IN_MOUSE, &[(0x88, 3)]));
            plug(sys.path(), "1-2", 9, (1, 2), &parts);
            let device = Device::open(sys.path(), "1-2").unwrap();
            Self {
                filter: Filter::new(&device),
                next: 0xffff_8881_0000_0000,
            }
        }

        fn push(&mut self, mut packet: Packet, data: &[u8]) -> (Packet, Vec<u8>, usize) {
            packet.length = data.len() as u32;
            packet.captured = data.len() as u32;
            assert!(self.filter.is_own(&packet));
            let mut out = Vec::new();
            self.filter.write(&packet, data, true, &mut out);
            read(&out).remove(0)
        }

        /// Zawartość zostaje w całości albo wcale. Długość zostaje zawsze.
        fn input(&mut self, endpoint: u8, data: &[u8]) -> bool {
            self.next += 64;
            let submitted = event(b'S', transfer::INTERRUPT, endpoint, self.next);
            let question = self.push(submitted, &[]).0;
            let completed = event(b'C', transfer::INTERRUPT, endpoint, self.next);
            let (answer, kept, whole) = self.push(completed, data);
            assert_eq!((answer.length as usize, whole), (data.len(), data.len()));
            assert_eq!((question.id, answer.data_flag), (answer.id, 0));
            assert!(answer.id < 1000);
            assert!(kept.is_empty() || kept == data);
            !kept.is_empty()
        }

        fn control(&mut self, request: [u8; 8], data: &[u8]) -> bool {
            self.next += 64;
            let incoming = request[0] & 0x80 != 0;
            let (out, back) = if incoming {
                (&[][..], data)
            } else {
                (data, &[][..])
            };
            let sent = self.push(setup(self.next, request), out);
            assert_eq!(sent.0.setup, request);
            let end = event(b'C', transfer::CONTROL, request[0] & 0x80, self.next);
            let answer = self.push(end, back);
            assert_eq!(sent.0.id, answer.0.id);
            sent.1.len() + answer.1.len() == data.len()
        }
    }

    #[test]
    fn typing_and_movement_never_keep_their_content() {
        let mut bench = Bench::new();
        assert!(!bench.input(0x81, &[0, 0, 4, 0, 0, 0, 0, 0]));
        for report in [
            &[1, 0, 0, 5, 0, 9, 0][..],
            &[2, 0, 4, 0, 0, 0, 0, 0],
            &[3, 0xe9, 0, 0, 0],
        ] {
            assert!(!bench.input(0x82, report));
        }
        // Dźwięk, pamięć masowa i endpoint spoza opisu.
        assert!(!bench.input(0x86, &[0x10; 7]) && !bench.input(0x8f, &[0x10; 7]));
        assert!(!bench.input(0x88, &[0; 7]));
    }

    #[test]
    fn a_key_between_a_request_and_its_reply_stays_hidden() {
        let mut bench = Bench::new();
        let command = [0x10, 0xff, 0, 0x1a, 0, 0, 0];
        let request = [0x21, 9, 0x10, 2, 1, 0, 7, 0];
        assert!(bench.control(request, &command));
        assert!(!bench.input(0x82, &[2, 0, 4, 0, 0, 0, 0, 0]));
        assert!(bench.input(0x82, &[0x10, 0xff, 0, 0x1a, 4, 5, 0]));
        assert!(bench.input(0x83, &[1; 32]));
        assert!(!bench.input(0x83, &[1; 31]));
    }

    #[test]
    fn a_report_that_failed_or_was_cut_by_the_kernel_keeps_only_its_length() {
        let mut bench = Bench::new();
        let mut packet = event(b'C', transfer::INTERRUPT, 0x83, 1);
        packet.status = -121;
        assert!(bench.push(packet, &[1; 32]).1.is_empty());
        packet.status = 0;
        (packet.length, packet.captured) = (32, 32);
        let mut out = Vec::new();
        bench.filter.write(&packet, &[1; 16], true, &mut out);
        let (_, kept, whole) = read(&out).remove(0);
        assert_eq!((kept.len(), whole), (0, 32));
        // Ten sam adres, ale inny rodzaj transferu, niż mówi opis.
        let bulk = event(b'C', transfer::BULK, 0x83, 2);
        assert!(bench.push(bulk, &[1; 32]).1.is_empty());
    }

    #[test]
    fn feature_replies_need_a_vendor_report_and_their_own_request() {
        let mut bench = Bench::new();
        let get = |kind, id, interface| [0xa1, 1, id, kind, interface, 0, 90, 0];
        assert!(bench.control(get(3, 0, 5), &[7; 90]));
        assert!(!bench.control(get(3, 1, 5), &[7; 90]));
        assert!(!bench.control(get(3, 0, 1), &[7; 90]));
        assert!(!bench.control(get(3, 0, 9), &[7; 90]));
        assert!(!bench.control(get(2, 0, 5), &[7; 90]));
        // Wejście czytane na żądanie nie omija zakazu dla myszy rozruchowej.
        assert!(!bench.control(get(1, 0, 5), &[7; 5]));
        assert!(!bench.control(get(1, 2, 1), &[2, 0, 4, 0, 0, 0, 0, 0]));
        assert!(bench.control(get(1, 0x10, 1), &[0x10; 7]));
        assert!(!bench.control(get(1, 0x11, 1), &[0x10; 7]));
        assert!(bench.control(get(1, 0, 2), &[1; 32]));
        // Zakończenie bez pytania, np. sprzed początku nagrania.
        let lonely = event(b'C', transfer::CONTROL, 0x80, 77);
        assert!(bench.push(lonely, &[7; 90]).1.is_empty());
    }

    #[test]
    fn only_descriptors_without_texts_are_kept() {
        let mut bench = Bench::new();
        for (kind, value, kept) in [
            (0x80, 1, true),
            (0x80, 2, true),
            (0x81, 0x22, true),
            (0x80, 3, false),
            (0x80, 15, false),
        ] {
            assert_eq!(
                bench.control([kind, 6, 0, value, 0, 0, 64, 0], &[5; 18]),
                kept
            );
        }
        assert!(!bench.control([0x80, 6, 3, 3, 9, 4, 64, 0], &[5; 18]));
        // Żądanie producenta: nie wiadomo, co odpowiada urządzenie.
        assert!(!bench.control([0xc0, 1, 0, 0, 0, 0, 64, 0], &[5; 18]));
        assert!(!bench.control([0xa1, 2, 0, 1, 1, 0, 64, 0], &[5; 18]));
    }

    #[test]
    fn commands_are_kept_but_files_are_not() {
        let mut bench = Bench::new();
        let mut output = |endpoint, transfer| {
            let packet = event(b'S', transfer, endpoint, 5);
            !bench.push(packet, &[9; 31]).1.is_empty()
        };
        assert!(output(0x04, transfer::INTERRUPT));
        assert!(!output(0x07, transfer::BULK) && !output(0x0f, transfer::BULK));
        assert!(bench.control([0x40, 3, 0, 0, 0, 0, 4, 0], &[1; 4]));
        assert!(bench.control([0x21, 9, 0, 2, 0, 0, 1, 0], &[1]));
        assert!(!bench.control([0x21, 9, 0, 2, 4, 0, 1, 0], &[1]));
        assert!(!bench.control([0x21, 1, 0, 2, 3, 0, 2, 0], &[1, 2]));
    }

    #[test]
    fn other_devices_and_sound_are_not_ours() {
        let bench = Bench::new();
        let own = event(b'C', transfer::INTERRUPT, 0x81, 1);
        assert!(bench.filter.is_own(&own));
        for other in [
            Packet { address: 8, ..own },
            Packet { bus: 2, ..own },
            Packet { address: 0, ..own },
            Packet {
                transfer: transfer::ISOCHRONOUS,
                ..own
            },
            Packet { transfer: 4, ..own },
            Packet { kind: b'@', ..own },
            Packet { kind: 0, ..own },
            Packet {
                micros: 1_000_000,
                ..own
            },
            Packet { micros: -1, ..own },
        ] {
            assert!(!bench.filter.is_own(&other));
        }
    }

    #[test]
    fn a_changed_configuration_withdraws_the_old_permissions() {
        let mut bench = Bench::new();
        // Włączenie dźwięku nie zmienia interfejsów HID.
        bench.control([0x01, 11, 1, 0, 3, 0, 0, 0], &[]);
        assert!(bench.input(0x83, &[1; 32]));
        bench.control([0x01, 11, 1, 0, 2, 0, 0, 0], &[]);
        assert!(!bench.input(0x83, &[1; 32]));
        assert!(bench.input(0x82, &[0x10; 7]));
        bench.control([0x00, 9, 1, 0, 0, 0, 0, 0], &[]);
        assert!(!bench.input(0x82, &[0x10; 7]));
        assert!(!bench.control([0xa1, 1, 0, 3, 5, 0, 90, 0], &[7; 90]));
    }

    #[test]
    fn after_lost_events_a_reply_is_not_matched_by_guesswork() {
        let mut bench = Bench::new();
        let (feature, text) = ([0xa1, 1, 0, 3, 5, 0, 90, 0], [0x80, 6, 3, 3, 9, 4, 64, 0]);
        let asked = bench.push(setup(500, feature), &[]).0.id;
        // Zginęło zakończenie i drugie pytanie z tym samym URB.
        let mut answer = event(b'C', transfer::CONTROL, 0x80, 500);
        (answer.length, answer.captured) = (6, 6);
        let mut out = Vec::new();
        bench.filter.write(&answer, b"serial", false, &mut out);
        let mut again = setup(501, feature);
        again.length = 90;
        bench.filter.write(&again, &[], false, &mut out);
        answer.id = 501;
        bench.filter.write(&answer, b"serial", true, &mut out);
        let found = read(&out);
        assert!(
            found
                .iter()
                .all(|(packet, data, _)| packet.id != asked && data.is_empty())
        );
        assert_ne!(found[1].0.id, found[2].0.id);
        assert!(!bench.control(text, &[1; 18]));
        assert!(bench.control(feature, &[1; 90]));
    }

    #[test]
    fn the_recording_introduces_the_device_without_asking_it() {
        let sys = tempfile::tempdir().unwrap();
        plug(sys.path(), "1-2", 9, (0x046d, 0xc08b), COMPOSITE);
        // Opis zmieniony przez sterownik.
        let changed = sys.path().join("1-2/1-2:1.1/0003:046D:C08B.0001");
        std::fs::write(changed.join("report_descriptor"), [0xc0]).unwrap();
        let device = Device::open(sys.path(), "1-2").unwrap();
        let mut filter = Filter::new(&device);
        let mut out = Vec::new();
        let since = UNIX_EPOCH + std::time::Duration::from_micros(5_000_007);
        filter.introduce(&device, since, &mut out);
        let found = read(&out);
        let raw = std::fs::read(sys.path().join("1-2/descriptors")).unwrap();
        let expected = [
            (1, 0, &raw[..18]),
            (2, 0, &raw[18..]),
            (0x22, 0, BOOT_KEYBOARD),
            (0x22, 2, SINGLE),
        ];
        assert_eq!(found.len(), 2 * expected.len());
        for (pair, (kind, interface, data)) in found.chunks(2).zip(expected) {
            let [(asked, none, _), (answered, given, _)] = pair else {
                panic!();
            };
            assert_eq!((asked.kind, answered.kind), (b'S', b'C'));
            assert_eq!((asked.id, none.len()), (answered.id, 0));
            assert_eq!((asked.setup[3], asked.setup[4]), (kind, interface));
            assert_eq!((answered.length as usize, &given[..]), (data.len(), data));
            assert_eq!((answered.bus, answered.address), (1, 9));
            assert_eq!((answered.seconds, answered.micros), (5, 7));
        }
        assert!(filter.pending.is_empty());
    }

    #[test]
    fn memory_for_unanswered_requests_is_bounded() {
        let mut bench = Bench::new();
        for id in 0..20_000 {
            bench.push(event(b'S', transfer::INTERRUPT, 0x81, id), &[]);
            assert!(bench.filter.pending.len() <= PENDING);
        }
        let last = event(b'C', transfer::INTERRUPT, 0x81, 19_999);
        assert_eq!(bench.push(last, &[1]).0.id, 20_000);
    }

    #[test]
    fn a_rejected_request_ends_with_the_same_number() {
        let mut bench = Bench::new();
        let sent = bench.push(event(b'S', transfer::INTERRUPT, 0x04, 5), &[9; 31]);
        let mut error = event(b'E', transfer::INTERRUPT, 0x04, 5);
        error.status = -19;
        let failed = bench.push(error, &[]);
        assert_eq!((failed.0.id, failed.0.status), (sent.0.id, -19));
        assert_eq!(failed.0.kind, b'E');
    }
}
