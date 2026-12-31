//! Kalibracja gałek Switcha. Pad wysyła surowe położenia, a środek i zasięg
//! trzyma w pamięci. Konsola i komputer biorą je stamtąd po połączeniu.

use std::time::Duration;

use ngine_core::{
    device::{Error, Exclusive},
    gamepad::{Reach, Session, State, Step, Tilt, Tuning},
    protocols::reports::Port,
};

use super::{Kind, Nintendo, Talk, Watch, power, turn};

/// Znacznik i trzy pary po 12 bitów.
pub const BLOCK: usize = 11;
const MAGIC: [u8; 2] = [0xb2, 0xa1];
const SAMPLES: u8 = 4;
/// Największa wartość osi.
const TOP: u16 = 0x0fff;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Stick {
    Left,
    Right,
}

impl Stick {
    /// Kalibracja użytkownika. Tylko te dwa miejsca wolno zapisać.
    pub fn address(self) -> u32 {
        match self {
            Self::Left => 0x8010,
            Self::Right => 0x801b,
        }
    }

    fn factory(self) -> u32 {
        match self {
            Self::Left => 0x603d,
            Self::Right => 0x6046,
        }
    }

    /// Miejsce w raporcie stanu.
    pub fn offset(self) -> usize {
        match self {
            Self::Left => 6,
            Self::Right => 9,
        }
    }
}

/// Środek i odległości do krawędzi, po dwie osie.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Limits {
    pub centre: [u16; 2],
    /// W dół skali, od środka.
    pub below: [u16; 2],
    pub above: [u16; 2],
}

pub type All = [Option<Limits>; 2];

pub fn unpack(bytes: &[u8]) -> [u16; 2] {
    let [a, b, c] = [0, 1, 2].map(|place| u16::from(bytes[place]));
    [a | (b & 0x0f) << 8, b >> 4 | c << 4]
}

pub fn pack([x, y]: [u16; 2]) -> [u8; 3] {
    [
        x as u8,
        (x >> 8 & 0x0f) as u8 | (y << 4) as u8,
        (y >> 4) as u8,
    ]
}

impl Limits {
    /// Kolejność par w pamięci jest inna dla każdej gałki.
    fn parse(stick: Stick, bytes: &[u8]) -> Option<Self> {
        let pair = |place: usize| Some(unpack(bytes.get(3 * place..3 * place + 3)?));
        let (first, second, third) = (pair(0)?, pair(1)?, pair(2)?);
        let limits = match stick {
            Stick::Left => Self {
                above: first,
                centre: second,
                below: third,
            },
            Stick::Right => Self {
                centre: first,
                below: second,
                above: third,
            },
        };
        limits.is_sane().then_some(limits)
    }

    fn block(&self, stick: Stick) -> [u8; BLOCK] {
        let pairs = match stick {
            Stick::Left => [self.above, self.centre, self.below],
            Stick::Right => [self.centre, self.below, self.above],
        };
        let mut block = [0; BLOCK];
        block[..2].copy_from_slice(&MAGIC);
        for (place, pair) in pairs.into_iter().enumerate() {
            block[2 + 3 * place..][..3].copy_from_slice(&pack(pair));
        }
        block
    }

    fn is_sane(&self) -> bool {
        (0..2).all(|axis| {
            let centre = self.centre[axis];
            let (below, above) = (self.below[axis], self.above[axis]);
            below > 0 && above > 0 && below <= centre && centre + above <= TOP
        })
    }

    /// Konsola ignoruje kalibrację Pro Controllera z mniejszym zasięgiem.
    /// Dla Joy-Conów próg jest nieznany, więc odrzucamy tylko wyraźne błędy.
    fn is_wide(&self, kind: Kind) -> bool {
        let (narrowest, right) = match kind {
            Kind::Pro => (0x542, 0x4d5),
            Kind::Left | Kind::Right => (0x300, 0x300),
        };
        let others = [self.above[1], self.below[0], self.below[1]];
        self.above[0] >= right && others.into_iter().all(|length| length >= narrowest)
    }

    /// Góra w padzie rośnie, a na ekranie maleje.
    pub fn tilt(&self, raw: [u16; 2]) -> Tilt {
        let axis = |axis: usize| {
            let from_centre = f32::from(raw[axis]) - f32::from(self.centre[axis]);
            let full = match from_centre < 0. {
                true => self.below[axis],
                false => self.above[axis],
            };
            (from_centre / f32::from(full.max(1))).clamp(-1., 1.)
        };
        Tilt {
            x: axis(0),
            y: -axis(1),
        }
    }

    /// Nowy środek przy tych samych krawędziach.
    fn moved(&self, centre: [u16; 2]) -> Option<Self> {
        let mut moved = *self;
        for axis in 0..2 {
            let low = self.centre[axis] - self.below[axis];
            let high = self.centre[axis] + self.above[axis];
            moved.below[axis] = centre[axis].checked_sub(low)?;
            moved.above[axis] = high.checked_sub(centre[axis])?;
        }
        moved.centre = centre;
        moved.is_sane().then_some(moved)
    }
}

/// Własna kalibracja, a bez niej fabryczna. Każda gałka osobno.
pub fn read<P: Port>(kind: Kind, talk: &mut Talk<P>) -> Result<All, Error> {
    let mut all = [None; 2];
    for &stick in kind.sticks() {
        let own = talk.read_flash(stick.address(), BLOCK as u8)?;
        let mut limits = None;
        if own[..2] == MAGIC {
            limits = Limits::parse(stick, &own[2..]);
        }
        if limits.is_none() {
            limits = Limits::parse(stick, &talk.read_flash(stick.factory(), 9)?);
        }
        all[stick as usize] = Some(limits.ok_or(Error::UnexpectedReply)?);
    }
    Ok(all)
}

/// Kasuje własną kalibrację, więc znów obowiązuje fabryczna.
pub fn forget<P: Port>(kind: Kind, talk: &mut Talk<P>) -> Result<(), Error> {
    talk.greet()?;
    is_safe(kind, talk)?;
    let all: Vec<_> = kind
        .sticks()
        .iter()
        .map(|&stick| (stick, [0xff; BLOCK]))
        .collect();
    replace(talk, &all)
}

fn is_safe<P: Port>(kind: Kind, talk: &mut Talk<P>) -> Result<(), Error> {
    talk.is_known(kind)?;
    let info = talk.command(super::command::INFO, &[])?;
    match power(&info) {
        Some(power) if power.is_enough() => Ok(()),
        Some(_) => Err(Error::LowBattery),
        None => Err(Error::UnexpectedReply),
    }
}

/// Zapisuje bloki po kolei. Gdy któryś się nie zgadza, wracają poprzednie.
fn replace<P: Port>(talk: &mut Talk<P>, all: &[(Stick, [u8; BLOCK])]) -> Result<(), Error> {
    let mut old = Vec::new();
    for (stick, _) in all {
        let block = talk.read_flash(stick.address(), BLOCK as u8)?;
        let block: [u8; BLOCK] = block.try_into().map_err(|_| Error::UnexpectedReply)?;
        old.push((*stick, block));
    }
    for (place, (stick, block)) in all.iter().enumerate() {
        if old[place].1 == *block {
            continue;
        }
        if let Err(error) = talk.write_flash(*stick, block) {
            for (stick, block) in &old[..=place] {
                let _ = talk.write_flash(*stick, block);
            }
            return Err(error);
        }
    }
    Ok(())
}

/// Zebrane skrajne położenia jednej gałki.
#[derive(Clone, Copy, Debug)]
struct Edges {
    low: [u16; 2],
    high: [u16; 2],
}

impl Default for Edges {
    fn default() -> Self {
        Self {
            low: [TOP; 2],
            high: [0; 2],
        }
    }
}

impl Edges {
    fn add(&mut self, raw: [u16; 2]) {
        for (axis, value) in raw.into_iter().enumerate() {
            self.low[axis] = self.low[axis].min(value);
            self.high[axis] = self.high[axis].max(value);
        }
    }

    fn limits(&self, centre: [u16; 2]) -> Option<Limits> {
        let mut limits = Limits {
            centre,
            below: [0; 2],
            above: [0; 2],
        };
        for (axis, middle) in centre.into_iter().enumerate() {
            limits.below[axis] = middle.checked_sub(self.low[axis])?;
            limits.above[axis] = self.high[axis].checked_sub(middle)?;
        }
        limits.is_sane().then_some(limits)
    }
}

/// Do `keep` nic nie trafia do pamięci, więc przerwanie niczego nie zmienia.
pub struct Running<P: Port> {
    watch: Watch<P>,
    tuning: Tuning,
    step: Step,
    /// Ostatnie surowe położenia.
    raw: [Option<[u16; 2]>; 2],
    rest: Vec<[Option<[u16; 2]>; 2]>,
    edges: [Edges; 2],
    rotated: [Reach; 2],
    _guard: Option<Exclusive>,
}

impl<P: Port> Running<P> {
    pub(super) fn start(
        pad: Nintendo,
        mut talk: Talk<P>,
        tuning: Tuning,
        guard: Option<Exclusive>,
    ) -> Result<Self, Error> {
        talk.greet()?;
        is_safe(pad.kind, &mut talk)?;
        let step = match tuning {
            Tuning::Centre => Step::Release {
                sample: 1,
                of: SAMPLES,
            },
            Tuning::Range => Step::Rotate,
        };
        Ok(Self {
            watch: Watch::start(pad, talk)?,
            tuning,
            step,
            raw: [None; 2],
            rest: Vec::new(),
            edges: Default::default(),
            rotated: Default::default(),
            _guard: guard,
        })
    }

    fn kind(&self) -> Kind {
        self.watch.pad.kind
    }

    fn listen(&mut self) -> Result<Option<State>, Error> {
        let Some(report) = self.watch.raw()? else {
            return Ok(None);
        };
        let Some(state) = self.watch.pad.state(&self.watch.limits, &report) else {
            return Ok(None);
        };
        for &stick in self.kind().sticks() {
            let place = stick as usize;
            let raw = unpack(&report[stick.offset()..][..3]);
            self.raw[place] = Some(raw);
            if self.step == Step::Rotate {
                self.edges[place].add(raw);
                if let Some(tilt) = state.sticks[place] {
                    self.rotated[place].add(tilt);
                }
            }
        }
        Ok(Some(state))
    }

    /// Pojedyncza przerwa w łączności nie może przerwać kalibracji.
    fn settle(&mut self) -> Result<(), Error> {
        for _ in 0..10 {
            if self.listen()?.is_some() {
                return Ok(());
            }
        }
        Err(Error::Asleep)
    }

    /// Średnia z puszczonych gałek. Każda próbka ma inny kierunek powrotu.
    fn centred(&self) -> Option<All> {
        let mut all = self.watch.limits;
        for &stick in self.kind().sticks() {
            let place = stick as usize;
            let mut centre = [0; 2];
            for (axis, value) in centre.iter_mut().enumerate() {
                let mut sum = 0;
                for sample in &self.rest {
                    sum += u32::from(sample[place]?[axis]);
                }
                *value = u16::try_from(sum / self.rest.len() as u32).ok()?;
            }
            all[place] = Some(all[place]?.moved(centre)?);
        }
        Some(all)
    }

    fn ranged(&self) -> Option<All> {
        let mut all = self.watch.limits;
        for &stick in self.kind().sticks() {
            let place = stick as usize;
            all[place] = Some(self.edges[place].limits(all[place]?.centre)?);
        }
        Some(all)
    }

    /// Od teraz podgląd pokazuje nowe wartości. Pad jeszcze o nich nie wie.
    fn finish(&mut self) -> Result<(), Error> {
        let all = match self.tuning {
            Tuning::Centre => self.centred(),
            Tuning::Range => self.ranged(),
        };
        let all = all.ok_or(Error::NotConfirmed)?;
        let kind = self.kind();
        let mut known = all.iter().flatten();
        if self.tuning == Tuning::Range && !known.all(|limits| limits.is_wide(kind)) {
            return Err(Error::NotConfirmed);
        }
        self.watch.limits = all;
        self.step = Step::Check;
        Ok(())
    }
}

impl<P: Port + Send> Session for Running<P> {
    fn step(&self) -> Step {
        self.step
    }

    fn state(&mut self) -> Result<Option<State>, Error> {
        self.listen()
    }

    fn advance(&mut self) -> Result<Step, Error> {
        match self.step {
            Step::Release { sample, of } => {
                self.watch.talk.port.pause(Duration::from_millis(150));
                self.settle()?;
                self.rest.push(self.raw);
                if sample < of {
                    self.step = Step::Release {
                        sample: sample + 1,
                        of,
                    };
                } else {
                    self.finish()?;
                }
            }
            Step::Rotate => {
                let places = self.kind().sticks().iter().map(|stick| *stick as usize);
                let mut covered = places.map(|place| self.rotated[place].covered());
                if covered.all(|covered| covered >= 1.) {
                    self.finish()?;
                }
            }
            Step::Check => {}
        }
        Ok(self.step)
    }

    fn keep(mut self: Box<Self>) -> Result<(), Error> {
        if self.step != Step::Check {
            return Err(Error::NotConfirmed);
        }
        let _turn = turn();
        let kind = self.kind();
        let mut all = Vec::new();
        for &stick in kind.sticks() {
            let limits = self.watch.limits[stick as usize].ok_or(Error::NotConfirmed)?;
            all.push((stick, limits.block(stick)));
        }
        // Od początku kalibracji bateria mogła opaść.
        is_safe(kind, &mut self.watch.talk)?;
        replace(&mut self.watch.talk, &all)
    }
}
